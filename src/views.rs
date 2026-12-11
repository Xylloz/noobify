//! Everything that paints: the tiles, the pages inside them and the small widgets.

use crate::Locked;
use crate::api::{Card, Track};
use crate::player::Repeat;
use crate::theme::{self, icons, pal};
use crate::keys::{self, Act as Hot};
use crate::pinned::{Pin, Shelf, Spot};
use crate::entity_menu::{EntityRef, Site, Surface};
use crate::songs::Place;
use crate::{App, ArtistRef, Edit, Kind, NameDialog, Nav, config, liked_card, nav_for};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Key, Label, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2,
};
use std::time::Duration;

const ROW_H: f32 = 46.0;
/// A song list's rows when it's shown compact.
const COMPACT_ROW_H: f32 = 30.0;
/// How many songs a search's All view shows beside its top result.
const SEARCH_TOP_SONGS: usize = 8;
/// How many of a search's songs, as shown, the songs beside its top result are picked from.
const SEARCH_TOP_FROM: usize = 60;
const CARD_MIN: f32 = 150.0;
/// A search's shelves' cards: smaller, so more of each shows in its one row.
const SHELF_CARD_MIN: f32 = 130.0;
/// The folded library's width, its frame included.
const RAIL_W: f32 = 80.0;
const CARD_GAP: f32 = 16.0;

/// Something the user did in a page that needs `&mut App` to carry out.
enum Act {
    /// Load this page again.
    Reload(Nav),
    /// Open the feedback form on a bug report about this error.
    Report(String),
    /// Take a playlist that is gone off the library list, and leave its page.
    Remove(Card),
    /// Not interested: (kind, key, label) as `dig::pass` takes them.
    Pass(Vec<(u8, String, String)>),
    /// Save a crate (by name), or take it out of those saved (see `dig::like_crate`).
    LikeCrate(String, bool),
    Play(usize),
    /// The pointer is on this song's row: after a moment, its sound starts arriving.
    Rest(usize),
    Shuffle,
    Enqueue(Track, bool),
    Open(Nav),
    /// Pause or resume the song that is playing.
    Toggle,
    /// Fetch every song on the page into the song bank.
    Download,
    /// Choose which upload a song plays from.
    Rematch(Track),
    /// Save a song as a file in the Music folder: 0 MP3, 1 WAV, 2 the original stream.
    Export(Track, u8),
    /// Play what a card stands for straight away, without opening its page.
    PlayCard(Kind, Card),
    /// Queue every song of what a card stands for: at the end, or (`true`) next.
    QueueCard(Kind, Card, bool),
    /// Queue these songs, the page's own, said by its name: at the end, or next.
    QueueSongs(Vec<Track>, bool, String),
    /// Play these songs from the one at this place (a row of songs' tile).
    PlaySongs(Vec<Track>, usize),
    /// Show Home's "On repeat" over another stretch.
    Repeat(crate::stats::Window),
    /// Show a search's things of this kind (its tab: 0 All, 1 Songs, ...).
    SearchKind(u8),
    /// Show a search's songs and things from this source (0 All, 1 records, 2 YouTube,
    /// 3 SoundCloud, 4 Local), from the next frame on, when its songs are kept to it.
    SearchSource(u8),
    /// Show a search's things of this kind from this source at once (a shelf's "Show all").
    SearchView(u8, u8),
    /// The pointer rests on a card whose page can be got ready (see `hover_card`).
    Warm(Nav),
    Like(Track, bool),
    /// Open "Save to" for this song, beside this control (see `saveto`).
    SaveTo(Track, Rect),
    /// Look up which album an upload is from, and go there.
    FindAlbum(Track),
    /// Copy the link that shares this song (see `share`).
    Share(Track),
    /// Share the page's list as a link kept this long (see `share::share_list`).
    ShareList(crate::share::Expiry),
    /// Delete the page's list's link (see `share::delete_list`).
    DeleteShare,
    /// Open the portable playlist folder export dialog for the current playlist.
    ExportFolder,
    /// Resume an unfinished portable playlist folder export directly without re-picking a folder.
    ContinueExport,
    Edit(Edit),
    Ask(NameDialog),
    /// Follow this artist, or stop.
    Follow(Card, bool),
    /// Save this album to the library, or take it out.
    SaveAlbum(Card, bool),
    /// "Not the same artist": this account (kin id) taken out of the page's artist
    /// (the page's accounts, kin ids), and what it is called.
    Split(String, Vec<String>, String),
    /// The same artist after all: the account (kin id) put back with the page's
    /// accounts, and what it is called.
    Unsplit(String, Vec<String>, String),
    /// Look up the next stretch of the releases in the open row.
    MoreReleases,
    /// Something done to a song from a file on this computer (see `local`).
    Local(Track, LocalDo),
    /// Show the page's list this way (sorted, kept to, tight: see `arrange`).
    Arrange(crate::arrange::View),
    /// The song at this row of the playlist open, dragged to that row.
    Move(usize, usize),
    /// Take queue entry `n`, the song with this uri, out of the queue.
    Unqueue(usize, String),
    /// Take a song out of Recent.
    Forget(Track),
    /// Ask the party's host for something done to its queue.
    Party(crate::along::Ask),
    /// Open a web page.
    Link(String),
    /// Copy an artist's own link (see `artists::link`), and say whose it is.
    CopyLink(String, String),
}

/// What can be done to a local song, from its right-click menu.
#[derive(Clone, Copy)]
pub enum LocalDo {
    /// Change its title, artist and album.
    Edit,
    /// Pick a picture as its cover.
    Cover,
    /// Go back to the file's own cover, or one found online.
    NoCover,
    /// Point it at the file by hand (it was moved somewhere not looked in).
    Locate,
    /// Show the file in Explorer.
    Reveal,
}

/// What the song table needs to know beyond the songs themselves.
struct RowInfo<'a> {
    liked: &'a dyn Fn(&str) -> bool,
    /// The playlist being shown, when songs can be removed from it.
    playlist_id: Option<&'a str>,
    /// How the list is shown: its headers say what it is sorted by.
    view: crate::arrange::View,
    /// A list songs are put in (a playlist, the liked songs): it has a Date added column.
    dated: bool,
    /// Songs picked for the listener (Dig, a radio, a crate): a quick Not interested on each row.
    picked: bool,
    /// The playlists a song can be added to from its menu.
    playlists: &'a [Card],
    /// The list is kept on this PC: each row says whether its song is here yet.
    kept: bool,
    /// The list's songs can be dragged to a new place in it (see `reorders`): the row
    /// being dragged, while one is.
    drag: Option<&'a std::cell::Cell<Option<usize>>>,
    /// An album's own page: no Album column (every row would name the page's album).
    one_album: bool,
    /// The page the rows are on (see `Surface::of_page`).
    surface: Surface,
    /// Rows without the columns' header over them: a later disc of an album, whose
    /// first disc has it (see `disc_groups`).
    headless: bool,
}

/// Whether a list's songs can be dragged into a new order: a playlist made here,
/// all of it in and shown in its own order (unsorted, unfiltered), where the rows
/// are the songs' places. Sorted or filtered, a row's place says nothing of the
/// song's place in the playlist.
fn reorders(playlist: Option<&str>, view: &crate::arrange::View, filter: &str, shown: usize, songs: usize, loading: bool) -> bool {
    playlist.is_some_and(crate::library::is_own) && view.sort == crate::arrange::Sort::Own && !view.only.any() && filter.trim().is_empty() && shown == songs && songs > 1 && !loading
}

/// Where a dragged song would land: the row the pointer (at `y`) is on, of the rows
/// on screen (each with where it is drawn), or the nearest one past either end.
fn drop_row(rows: &[(usize, Rect)], y: f32) -> Option<usize> {
    rows.iter().find(|(_, rect)| y < rect.bottom()).or(rows.last()).map(|(row, _)| *row)
}

/// A list's songs' uris with the one at row `from` moved to row `to`: it is taken
/// out, then put in at `to`, so the songs between shift one place towards where it
/// was. `None` when nothing would move.
fn moved_order(songs: &[Track], from: usize, to: usize) -> Option<Vec<String>> {
    if from == to || from >= songs.len() || to >= songs.len() {
        return None;
    }
    let mut order: Vec<String> = songs.iter().map(|t| t.uri.clone()).collect();
    let song = order.remove(from);
    order.insert(to, song);
    Some(order)
}

fn time(ms: u32) -> String {
    format!("{}:{:02}", ms / 60_000, ms / 1000 % 60)
}

/// `--offscreen --drag <x,y> <x,y> [<release s>]`: a test run presses at the first
/// point 8 s in, moves to the second over 2 s and holds there until it lets go (at 14 s
/// unless given), for a screenshot mid-drag. (Posted clicks don't reach a window off
/// the screen, and a drag can't be posted at all.)
fn test_drag(raw: &mut egui::RawInput) {
    use std::sync::OnceLock;
    use std::time::Instant;
    static PLAN: OnceLock<Option<(egui::Pos2, egui::Pos2, f32, Instant)>> = OnceLock::new();
    static STAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let plan = PLAN.get_or_init(|| {
        let mut args = crate::args::all().skip_while(|a| a != "--drag").skip(1);
        let point = |s: Option<String>| s.and_then(|s| s.split_once(',').and_then(|(x, y)| Some(pos2(x.parse().ok()?, y.parse().ok()?))));
        let (from, to) = (point(args.next())?, point(args.next())?);
        crate::offscreen().then(|| (from, to, args.next().and_then(|s| s.parse().ok()).unwrap_or(14.0), Instant::now()))
    });
    let Some((from, to, release, began)) = *plan else { return };
    let t = began.elapsed().as_secs_f32();
    let stage = STAGE.load(std::sync::atomic::Ordering::Relaxed);
    let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    if t >= 8.0 && stage == 0 {
        raw.events.push(egui::Event::PointerMoved(from));
        raw.events.push(button(from, true));
        STAGE.store(1, std::sync::atomic::Ordering::Relaxed);
    } else if stage == 1 && t < release {
        raw.events.push(egui::Event::PointerMoved(from.lerp(to, ((t - 8.0) / 2.0).clamp(0.0, 1.0))));
    } else if stage == 1 {
        raw.events.push(button(to, false));
        STAGE.store(2, std::sync::atomic::Ordering::Relaxed);
    }
    if stage < 2 {
        // (Frames keep coming while it plays out, though nothing else moves.)
        crate::remote::repaint();
    }
}

/// `--offscreen --point <x,y> [right]`: a test run rests the pointer there 8 s in (a
/// row's hover), and with `right` right-clicks it half a second later (its menu), for a
/// screenshot. (As above: nothing posted reaches a window off the screen.) In place of
/// `x,y`, `bar-title` is the middle of the player bar's song title, wherever the
/// window's size puts it.
fn test_point(raw: &mut egui::RawInput) {
    use std::sync::OnceLock;
    use std::time::Instant;
    static PLAN: OnceLock<Option<(Option<egui::Pos2>, bool, Instant)>> = OnceLock::new();
    static STAGE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    let plan = PLAN.get_or_init(|| {
        let mut args = crate::args::all().skip_while(|a| a != "--point").skip(1);
        let spot = args.next()?;
        let at = if spot == "bar-title" { None } else { Some(spot.split_once(',').and_then(|(x, y)| Some(pos2(x.parse().ok()?, y.parse().ok()?)))?) };
        crate::offscreen().then(|| (at, args.next().as_deref() == Some("right"), Instant::now()))
    });
    let Some((at, right, began)) = *plan else { return };
    let Some(at) = at.or_else(|| *BAR_TITLE.lock().unwrap()) else { return };
    let t = began.elapsed().as_secs_f32();
    let stage = STAGE.load(std::sync::atomic::Ordering::Relaxed);
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
    if t >= 8.0 && stage == 0 {
        raw.events.push(egui::Event::PointerMoved(at));
        STAGE.store(if right { 1 } else { 3 }, std::sync::atomic::Ordering::Relaxed);
    } else if t >= 8.5 && stage == 1 {
        raw.events.push(button(true));
        STAGE.store(2, std::sync::atomic::Ordering::Relaxed);
    } else if stage == 2 {
        raw.events.push(button(false));
        STAGE.store(3, std::sync::atomic::Ordering::Relaxed);
    }
    if stage < 3 {
        crate::remote::repaint();
    }
}

/// Where the player bar's song title was last drawn, for `--point bar-title`.
static BAR_TITLE: std::sync::Mutex<Option<egui::Pos2>> = std::sync::Mutex::new(None);

impl eframe::App for App {
    /// Nothing under the frame: the theme's own `base` colour is the first thing drawn
    /// (see `paint_theme_backdrop`), solid for every theme but Clear, whose glass shows
    /// through it.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// Wheel scrolling that covers ground: a single notch moves a little further than
    /// stock, and spinning the wheel quickly builds up speed (up to four times), so a
    /// long list can be crossed in a couple of flicks. egui then eases each step in.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        crate::remote::drew();
        keys::catch(raw, ctx.cumulative_frame_nr());
        test_drag(raw);
        test_point(raw);
        // The listener's hand on the window: browsing it, for the Discord status.
        if raw.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::MouseWheel { .. } | egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::Touch { .. })) {
            crate::discord::touched();
        }
        crate::record::keys(raw);
        static SPIN: std::sync::Mutex<Option<(std::time::Instant, f32)>> = std::sync::Mutex::new(None);
        let mut spin = SPIN.lock().unwrap();
        for event in &mut raw.events {
            let egui::Event::MouseWheel { delta, modifiers, .. } = event else { continue };
            if modifiers.ctrl || modifiers.command {
                continue; // zooming, not scrolling
            }
            let now = std::time::Instant::now();
            let speed = match *spin {
                // Notches in quick succession add momentum; a pause lets it go.
                Some((last, speed)) if now.duration_since(last).as_millis() < 110 => (speed + 0.3).min(3.0),
                Some((last, speed)) if now.duration_since(last).as_millis() < 220 => speed * 0.5,
                _ => 0.0,
            };
            *spin = Some((now, speed));
            *delta *= 1.3 + speed;
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let _timed = crate::record::FrameTimer::start();
        #[cfg(feature = "e2e")]
        let _timed_for_a_test = crate::e2e::FrameTime::start();
        let ctx = ui.ctx().clone();
        crate::record::frame(&ctx);
        crate::speed::begin(&ctx);
        self.poll(&ctx);
        if crate::speed::on() {
            crate::speed::check(&self.speed_seen());
        }
        // Once a song is on, its cover is the backdrop everywhere; the wallpaper is for
        // a fresh start with nothing played yet.
        let playing_now = self.player.as_ref().and_then(|p| p.state.locked().current().cloned());
        if let Some(t) = &playing_now {
            self.want_art(&ctx, t);
            self.want_record(&ctx, t);
            self.note_played(t);
        }
        self.lyrics_ahead(&ctx);
        let at = self.player.as_ref().map_or(0, |p| p.state.locked().position_ms());
        // (For You is looked for when the tab is open, not for every song played: it
        // costs a dozen requests to YouTube, and asking that much of it for a tab
        // that may never be opened got this computer refused. Found once, a song's
        // suggestions are kept for days, so it opens at once the next time.)
        // Home too, once the song has really been listened to. (Its rows that ask
        // YouTube may be made again only while it is showing, see `dig::home_shown`.)
        crate::dig::set_home_shown(matches!(self.nav, Some(Nav::Home)) && !self.mini && crate::in_view(&ctx));
        if let Some(t) = playing_now.as_ref().filter(|_| at >= 20_000) {
            self.want_home(&ctx, t);
        }
        self.note_listening(playing_now.as_ref().map(|t| (t, at)));
        if !self.panel_tried {
            self.panel_tried = true;
            self.panel = crate::panel::Panel::new(frame);
        }
        if let Some(panel) = &mut self.panel {
            let playing = self.player.as_ref().is_some_and(|p| p.state.locked().playing);
            panel.sync(playing_now.as_ref(), playing, at);
        }
        // No shortcut acts under a window open over the app, wherever it is read (the
        // bars, the theme's switch, `keys`): said here, before any of them.
        keys::hold(&ctx, shortcuts_held(self.overlay_flags(), &ctx));
        // (Before the sign-in page too: it is drawn at the size picked.)
        crate::scale::keep(&ctx, self.mini);
        // What the Discord status may say of browsing: only whether this is Dig or a
        // crate, never which page.
        let signed_in = self.api.is_some() || self.demo;
        crate::discord::on_page((signed_in && !self.mini).then(|| matches!(&self.nav, Some(Nav::YouTube(u)) if u.starts_with("crates:"))));
        self.follow_wallpaper(&ctx);
        self.paint_backdrop(ui);
        if self.api.is_none() && !self.demo {
            #[cfg(feature = "e2e")]
            crate::e2e::shown("screen", if self.welcome_folders() { "welcome-folders" } else { "welcome" });
            // (The first screen in the theme's own colours too, not the first frame's.)
            theme::tick(&ctx);
            return self.login_ui(ui);
        }
        #[cfg(feature = "e2e")]
        crate::e2e::shown("screen", "app");
        crate::art::trim(&ctx);
        crate::mem::report(&ctx);
        // The music folders brought songs in, took some out or read some again: shown.
        let folders = crate::folders::revision();
        if folders != self.folders_seen {
            self.folders_seen = folders;
            self.playlists = crate::library::playlists(&self.spotify_lists);
            if let Some(id) = self.page.playlist_id.clone().filter(|id| crate::folders::fills(id)) {
                self.page.tracks = crate::youtube::extras(&id);
            }
            for t in crate::folders::take_changed() {
                self.local_changed(&ctx, t);
            }
        }
        // The volume shortcuts that work anywhere set the player's volume: show and keep it.
        if crate::player::VOLUME_NUDGED.swap(false, std::sync::atomic::Ordering::Relaxed)
            && let Some(v) = self.player.as_ref().map(|p| p.volume())
        {
            self.volume = v;
            self.muted = None;
            config::update(|c| c.volume = v);
        }
        self.update_spectrum(&ctx);
        if self.mini || !matches!(self.nav, Some(Nav::NowPlaying)) {
            self.video = None; // the picture is only decoded while it can be seen
        }
        // (In the mini player too, before it is drawn.)
        self.gate_video(&ctx);
        theme::tick(&ctx);
        crate::pin::keep(&ctx, self.mini);
        // (Full screen is the music video's, on Now Playing only.)
        if self.video_full && (self.mini || !matches!(self.nav, Some(Nav::NowPlaying))) {
            self.set_video_full(&ctx, false);
        }
        if !self.mini {
            resize_edges(&ctx);
        }
        if std::mem::take(&mut self.mini_wanted) {
            self.set_mini(&ctx, true);
        }
        // Closing from the mini player still remembers where it was.
        if self.mini && ctx.input(|i| i.viewport().close_requested()) {
            if let Some(at) = ctx.input(|i| i.viewport().outer_rect).map(|r| crate::scale::to_screen(r.min.to_vec2()).to_pos2()) {
                crate::config::update(|c| c.mini_pos = Some([at.x, at.y]));
            }
        }
        if self.mini {
            return self.mini_ui(ui);
        }
        // Snapshot whether any egui::Popup was open as this frame begins so Esc closing a
        // popup inside a panel cannot also fall through to `keys()` on the same frame.
        self.popup_was_open = egui::Popup::is_any_open(&ctx);
        self.tour_keys(&ctx);
        // Hyprland-style layout: every panel is a floating tile with a gap around it.
        let half = theme::GAP as f32 / 2.0;
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect().shrink(half)));
        let ui = &mut ui;
        // The Now Playing view takes the whole window: library and queue step aside.
        let focus = matches!(self.nav, Some(Nav::NowPlaying));
        // Painted before every tile, so it lights the backdrop behind them and never
        // washes over their contents.
        // (It comes and goes with Now Playing, eased as the visualiser's way there is.)
        let near = self.now_near(&ctx);
        if near > 0.0 {
            self.paint_ambient(ui, near);
        }
        let window = ui.max_rect().expand(half);
        self.paint_wide_viz(ui, window, Depth::Behind, window);
        let active = self.player.as_ref().is_some_and(|p| p.state.locked().playing);
        // The bar's controls stand 34 points tall; with the usual margins they would
        // overflow its 62 and the panel would cut off the tile's bottom edge.
        let top = egui::Panel::top("top").exact_size(62.0).show_separator_line(false).frame(tile(false).inner_margin(egui::Margin::symmetric(12, 7))).show(ui, |ui| self.top_bar(ui));
        let bar = egui::Panel::bottom("player").exact_size(96.0).show_separator_line(false).frame(tile(false)).show(ui, |ui| self.player_bar(ui));
        lit_edge(ui, "bar", bar.response.rect.shrink(theme::GAP as f32 / 2.0), active);
        // (Reactions in a party float up over the page, between the two bars.)
        crate::reactions::paint(&ctx, Rect::from_x_y_ranges(window.x_range().shrink(theme::GAP as f32 / 2.0), top.response.rect.bottom()..=bar.response.rect.top()));
        let window_w = ui.max_rect().width();
        // Too narrow a window for the library open beside a page: it shows folded (the
        // choice itself kept for when there's room again).
        self.lib_narrow = window_w < 900.0;
        // The library stays: on Now Playing it folds to its rail (unless opened there),
        // and only Theater, full screen or the listener closing it puts it away.
        // (Asked for in Theater, by its icon at the top left, it stays.)
        let lib_away = self.lib_hidden || (focus && ((self.theater_lit && !self.lib_open_playing) || self.video_full));
        let folded = self.lib_rail || self.lib_narrow || (focus && !self.lib_open_playing);
        // Where the library's edge would fold it, dragged in, or open it, dragged out.
        const FOLD_AT: f32 = 200.0;
        let lib_id = ui.scope_id().with_salt(egui::IdSalt::new("library"));
        let lib_left = ui.max_rect().left();
        let lib_widest = (window_w * 0.3).max(240.0);
        // A drag begun on the rail's edge: the library opens once it is past where it
        // folds, and folds again if brought back in, until the button is let go.
        if self.lib_edge_drag {
            let (down, at) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos()));
            if !down || lib_away || self.lib_narrow {
                self.lib_edge_drag = false;
                let rail = self.lib_rail;
                config::update(|c| c.lib_rail = rail);
                // Let go folded: it opens again at its usual width, not where it was let go.
                if folded {
                    let usual = egui::containers::panel::PanelState { outer_rect: Rect::from_min_size(pos2(lib_left, 0.0), vec2(280.0, 1.0)) };
                    ui.ctx().data_mut(|d| d.insert_persisted(lib_id, usual));
                }
            } else if let Some(at) = at {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                let wide = at.x - lib_left;
                if folded && wide >= FOLD_AT {
                    self.lib_rail = false;
                    self.lib_open_playing |= focus;
                } else if !folded && wide < FOLD_AT {
                    if focus { self.lib_open_playing = false } else { self.lib_rail = true }
                }
                if !folded || wide >= FOLD_AT {
                    // The open library's edge follows the pointer.
                    let state = egui::containers::panel::PanelState { outer_rect: Rect::from_min_size(pos2(lib_left, 0.0), vec2(wide.clamp(150.0, lib_widest), 1.0)) };
                    ui.ctx().data_mut(|d| d.insert_persisted(lib_id, state));
                }
            }
        }
        let folded = self.lib_rail || self.lib_narrow || (focus && !self.lib_open_playing);
        if lib_away {
        } else if folded {
            // Folded: covers only, as wide as one, the room going to the page. Its edge
            // can be dragged out to open it, as the open library's can be dragged in.
            let shown = egui::Panel::left("library-rail").exact_size(RAIL_W).resizable(false).show_separator_line(false).frame(tile(false).inner_margin(egui::Margin::symmetric(8, 12))).show(ui, |ui| self.sidebar(ui));
            crate::tour::mark(ui, "library", shown.response.rect.shrink(half));
            if !self.lib_narrow && !self.lib_edge_drag {
                let rect = shown.response.rect;
                let edge = Rect::from_x_y_ranges((rect.right() - 3.0)..=(rect.right() + 4.0), rect.y_range());
                let grab = ui.interact(edge, ui.scope_id().with("library-edge"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if grab.drag_started() {
                    self.lib_edge_drag = true;
                }
            }
        } else {
            // Its edge can be dragged in past where the rows read (it follows, so the
            // line being dragged is never left behind it); there it folds, and opens
            // again at its usual width.
            let id = lib_id;
            let shown = egui::Panel::left("library").default_size(280.0).size_range(150.0..=lib_widest).show_separator_line(false).frame(tile(false)).show(ui, |ui| self.sidebar(ui));
            let rect = shown.response.rect;
            crate::tour::mark(ui, "library", rect.shrink(half));
            // Folded by where the edge is dragged to, not by how wide the panel came
            // out: contents that would not go narrower held it open, and the edge
            // went on past a panel that stayed (the gap showing black).
            let dragged = ui.ctx().read_response(id.with("__resize")).filter(|r| r.dragged()).and_then(|r| r.interact_pointer_pos()).map(|at| at.x - rect.left());
            if !self.lib_edge_drag && dragged.unwrap_or(rect.width()) < FOLD_AT {
                self.lib_rail = true;
                config::update(|c| c.lib_rail = true);
                let usual = egui::containers::panel::PanelState { outer_rect: Rect::from_min_size(rect.min, vec2(280.0, rect.height())) };
                ui.ctx().data_mut(|d| d.insert_persisted(id, usual));
            }
        }
        // On a narrow window the queue would squeeze the page, so it waits for more room.
        // Now Playing has no library beside it, so it can spare the room sooner.
        // There, it slides over the page from the right instead (see `queue_drawer_ui`),
        // and only once asked for: on its own it would cover half the page's header.
        self.queue_narrow = window_w < queue_side_from(focus);
        let queue_as = queue_as(self.show_queue, self.queue_drawer, window_w, focus);
        let queue_on = queue_as == QueueAs::Side;
        if !queue_on {
            ui.ctx().data_mut(|d| d.remove_temp::<f32>(egui::Id::unique("queue-left")));
        }
        if queue_on {
            // At its narrowest, and at first, the top bar's account corner sits over it.
            let fit: f32 = ui.ctx().data(|d| d.get_temp(egui::Id::unique("queue-min"))).unwrap_or(0.0);
            // Never past the widest it may be: a narrowest above that left no room to
            // drag in, and one frame's odd reading (the window just resized) held the
            // queue at half the window for good.
            let most = (window_w * 0.3).max(240.0);
            let low = fit.clamp(240.0, most);
            let shown = egui::Panel::right("queue").default_size(low).size_range(low..=most).show_separator_line(false).frame(tile(false)).show(ui, |ui| {
                // Drawn in a space of the panel's own size: a line wider than the panel
                // is cut off or wraps, and never widens the panel (which then stayed wide).
                let room = ui.available_rect_before_wrap();
                // Where its words start: the account mark in the top bar lines up with it.
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("queue-left"), room.left()));
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
                inner.set_clip_rect(room.expand(2.0).intersect(ui.clip_rect()));
                if self.side_party {
                    self.party_ui(&mut inner);
                } else {
                    self.queue_ui(&mut inner);
                }
                ui.allocate_rect(room, Sense::hover());
            });
            ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("queue-w"), shown.response.rect.width()));
        }
        let page = egui::CentralPanel::default().frame(tile(false)).show(ui, |ui| {
            update_banner_ui(ui);
            self.export_progress_ui(ui);
            match self.nav {
                Some(Nav::NowPlaying) => self.now_playing_ui(ui),
                Some(Nav::Settings) => self.settings_ui(ui),
                Some(Nav::Stats) => self.stats_ui(ui),
                _ => self.page_ui(ui),
            }
        });
        // The visualiser across the app on its way between the pages and Now Playing,
        // over the page, so it is seen the whole way (see `paint_wide_viz`): only over
        // the page's own tile, never the bars or the panels beside it.
        self.paint_wide_viz(ui, window, Depth::Front, page.response.rect.shrink(theme::GAP as f32 / 2.0));
        // Files dropped on the page of a list go into that list (see `file_drop`).
        if let Some(list) = self.open_list() {
            drop_target(ui, page.response.rect, &list);
        }
        // The queue (or the party) over the page on a narrow window: before the keys, so
        // the Escape that closes it doesn't also go back a page.
        let page_band = Rect::from_min_max(pos2(window.left(), page.response.rect.top()), pos2(window.right(), page.response.rect.bottom()));
        self.queue_drawer_ui(ui.ctx(), page_band, queue_as == QueueAs::Drawer);
        // Over every view, not only pages: the keys first, so the Escape that closes a
        // window does not also leave the view under it.
        let ctx = ui.ctx().clone();
        self.tour_ui(&ctx);
        self.keys(&ctx);
        self.save_to_ui(&ctx);
        self.dialog_ui(&ctx);
        self.end_party_ui(&ctx);
        self.recap_ui(&ctx);
        // (Where one's own card led: a page, a song of theirs played, their album opened.)
        match crate::member_stats::own_ui(&ctx) {
            Some(crate::stats_card::Did::Go(nav)) => self.open(&ctx, nav),
            Some(crate::stats_card::Did::Play(song)) => self.play_named(&ctx, song),
            Some(crate::stats_card::Did::Album(artist, album)) => self.open_album_named(&ctx, artist, album),
            _ => {}
        }
        // A card being shared as a link (see `web_card`): over the card it is of.
        if let Some(said) = crate::web_card::ui(&ctx) {
            self.toast = Some((std::time::Instant::now(), said));
        }
        self.file_drop(&ctx);
        self.local_edit_ui(&ctx);
        self.download_ask_ui(&ctx);
        self.export_ask_ui(&ctx);
        self.download_fails_ui(&ctx);
        // A card's picture asked for (the recap's, a stats card's), made off the screen.
        if let Some(said) = crate::poster::run(&ctx, self.tx.clone()) {
            self.toast = Some((std::time::Instant::now(), said));
        }
        if crate::bank::STOPPED.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.toast = Some((std::time::Instant::now(), format!("Downloads stopped: noobify leaves {} free on your drive. Free up space and they go on.", gb(crate::bank::reserve()))));
        }
        self.news_ui(&ctx);
        self.feedback_ui(&ctx);
        self.versions_ui(&ctx);
        self.shortcuts_ui(&ctx);
        self.toast_ui(&ctx, bar.response.rect);
        point_at_clickable(&ctx);
    }
}

/// Frame for one floating tile; the active one gets the accent border.
fn tile(active: bool) -> Frame {
    let p = pal();
    // Always the same width: a frame counts its border into its margins, so a thicker
    // one while playing pushed everything inside it in by half a point (and the bar's
    // buttons onto other pixels, stretching some of them). See `lit_edge`.
    let edge = if active { p.accent } else { p.border };
    Frame::new().fill(theme::tile_fill(&p)).corner_radius(theme::RADIUS).stroke(Stroke::new(1.0, edge)).inner_margin(12).outer_margin(theme::GAP / 2)
}

/// The accent border of a tile that is playing, fading in and out over its own,
/// painted on top so nothing inside moves. `rect`: the tile's outer edge.
///
/// On the tile's own layer, after what's in it: a layer of its own sat level with
/// popup windows (the shortcuts, "Wrong song?") and drew across them.
fn lit_edge(ui: &Ui, name: &str, rect: Rect, active: bool) {
    let lit = ui.ctx().animate_bool_with_time(egui::Id::unique(("lit-edge", name)), active, 0.25);
    if lit > 0.0 {
        let p = pal();
        let painter = ui.ctx().layer_painter(ui.layer_id());
        painter.rect_stroke(rect, theme::RADIUS, Stroke::new(1.5, p.accent.gamma_multiply(lit)), egui::StrokeKind::Inside);
    }
}

impl App {
    /// Paints the blurred wallpaper so it lines up with the real desktop behind the
    /// window, which makes the tiles read as frosted glass.
    fn paint_backdrop(&self, ui: &mut Ui) {
        let area = ui.max_rect();
        // The playing song's cover, faintly over the theme's own backdrop, on Now
        // Playing alone.
        let cover = |ui: &mut Ui, tint: Color32| {
            if let Some(tex) = &self.art_backdrop {
                // Fill the window without squashing the square cover: use its middle band.
                let part = (area.height() / area.width()).min(1.0);
                let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(1.0, part));
                ui.painter().image(tex.id(), area, uv, tint);
            }
        };
        self.paint_theme_backdrop(ui, area);
        let faint = self.cover_shown(ui.ctx());
        if faint > 0.0 {
            cover(ui, Color32::WHITE.gamma_multiply(faint));
        }
    }

    /// How strongly the song's cover is laid over the backdrop: faintly on Now
    /// Playing (not on Midnight, which stays black), not at all elsewhere, easing in
    /// and out between the two (see `now_near`).
    fn cover_shown(&self, ctx: &egui::Context) -> f32 {
        now_cover() * self.now_near(ctx)
    }

    /// How near the app is to Now Playing, 0 on the pages and 1 there: the one curve
    /// the visualiser across the app, the tiles over it, the cover behind and the glow
    /// all move on as Now Playing opens or closes (see `wide_viz_near`).
    fn now_near(&self, ctx: &egui::Context) -> f32 {
        wide_viz_near(self.viz_forward(ctx))
    }

    /// Keeps the moving wallpaper (see `wallpaper`) told where the window is and
    /// whether it could be seen, and takes its newest picture.
    fn follow_wallpaper(&mut self, ctx: &egui::Context) {
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            let c = r.center() * ctx.pixels_per_point();
            crate::wallpaper::note_window(c.x, c.y);
        }
        if self.backdrop_was.as_ref().is_some_and(|(_, since)| since.elapsed().as_secs_f32() > 1.0) {
            self.backdrop_was = None; // faded out
        }
        let seen = theme::wallpapered() && !self.mini && crate::in_view(ctx);
        crate::wallpaper::want(ctx, seen);
        if !seen || !crate::wallpaper::playing() {
            self.moving = None;
            return;
        }
        if let Some((n, img)) = crate::wallpaper::frame(self.moving.as_ref().map_or(0, |m| m.1)) {
            match &mut self.moving {
                Some((tex, at, _)) => {
                    tex.set(img, egui::TextureOptions::LINEAR);
                    *at = n;
                }
                None => self.moving = Some((ctx.load_texture("moving-wallpaper", img, egui::TextureOptions::LINEAR), n, std::time::Instant::now())),
            }
        }
    }

    /// The theme's own backdrop: the wallpaper lined up with the desktop, the theme's
    /// picture, or its plain background colour. A change fades from the old one, and a
    /// moving wallpaper fades in over its still picture.
    fn paint_theme_backdrop(&self, ui: &mut Ui, area: Rect) {
        const FADE: f32 = 0.6;
        // Themes without a wallpaper get their plain background colour (Clear, its
        // tint over the glass).
        ui.painter().rect_filled(area, 0.0, pal().base);
        let fading = |since: std::time::Instant| (since.elapsed().as_secs_f32() / FADE).min(1.0);
        if let Some((tex, since)) = &self.backdrop_was
            && fading(*since) < 1.0
        {
            self.paint_picture(ui, area, tex, Color32::WHITE);
        }
        let mut alpha = self.backdrop_was.as_ref().map_or(1.0, |(_, since)| fading(*since));
        if let Some(tex) = &self.backdrop {
            self.paint_picture(ui, area, tex, Color32::WHITE.gamma_multiply(alpha));
        }
        if let Some((tex, _, since)) = &self.moving {
            alpha = fading(*since);
            self.paint_picture(ui, area, tex, Color32::WHITE.gamma_multiply(alpha));
        }
        // With the music: the wallpaper once more, added on top, as much as the bass.
        if theme::wallpapered() && self.pulse > 0.01 && crate::wallpaper::BEAT.load(std::sync::atomic::Ordering::Relaxed) {
            let lift = (self.pulse * 0.16 * 255.0) as u8;
            let glow = Color32::from_rgba_premultiplied(lift, lift, lift, 0);
            if let Some(tex) = self.moving.as_ref().map(|m| &m.0).or(self.backdrop.as_ref()) {
                self.paint_picture(ui, area, tex, glow);
            }
        }
        if alpha < 1.0 {
            ui.ctx().request_repaint();
        }
    }

    /// One backdrop picture, in `tint` (white faded for a fade; with alpha 0 it adds
    /// light instead, for the bass): a wallpaper fills the monitor as Windows and
    /// Wallpaper Engine fill it (cut to the screen's shape, never squashed) and lines up
    /// with the desktop; a theme's own picture fills the window the same way.
    fn paint_picture(&self, ui: &mut Ui, area: Rect, tex: &egui::TextureHandle, tint: Color32) {
        let cover = |pic: egui::Vec2, into: egui::Vec2| {
            let (pa, wa) = (pic.x / pic.y.max(1.0), into.x / into.y.max(1.0));
            let (w, h) = if pa > wa { (wa / pa, 1.0) } else { (1.0, pa / wa) };
            Rect::from_center_size(pos2(0.5, 0.5), vec2(w, h))
        };
        let (window, monitor) = ui.input(|i| (i.viewport().inner_rect, i.viewport().monitor_size));
        let uv = match (window, monitor) {
            (Some(w), Some(m)) if m.x > 0.0 && m.y > 0.0 && theme::wallpapered() => {
                let screen = cover(tex.size_vec2(), m);
                let min = pos2((w.left() / m.x).rem_euclid(1.0), (w.top() / m.y).rem_euclid(1.0));
                Rect::from_min_size(screen.min + min.to_vec2() * screen.size(), vec2(w.width() / m.x, w.height() / m.y) * screen.size())
            }
            _ => cover(tex.size_vec2(), area.size()),
        };
        ui.painter().image(tex.id(), area, uv, tint);
    }

    /// Reads the sound once per frame for everything that draws a visualiser. Runs only
    /// while one is on screen, the window is in use and there is something to show.
    fn update_spectrum(&mut self, ctx: &egui::Context) {
        const BANDS: usize = 96;
        let playing = self.demo || self.player.as_ref().is_some_and(|p| p.state.locked().playing);
        let beat_wall = theme::wallpapered() && self.backdrop.is_some() && crate::wallpaper::BEAT.load(std::sync::atomic::Ordering::Relaxed);
        // (The settings' preview counts when it was drawn last frame.)
        let preview = std::mem::take(&mut self.viz_previewed);
        let look = self.viz_style != crate::scenes::OFF;
        let now_playing = matches!(self.nav, Some(Nav::NowPlaying));
        let shown = !self.mini && ((now_playing && look) || (self.viz_wide && look) || self.bar_viz < 3 || beat_wall || preview);
        let settling = self.spectrum.iter().any(|b| *b > 0.01) || self.scene.settling() || crate::vibe::fading();
        if !shown || !(playing || settling) || (self.api.is_none() && !self.demo) {
            self.spectrum.clear();
            self.pulse = 0.0;
            self.beat = 0.0;
            // Let go of after a while with nothing to show, made again when a visualiser is.
            if self.viz_idle.get_or_insert_with(std::time::Instant::now).elapsed() > Duration::from_secs(10) {
                self.viz = None;
            }
            return;
        }
        self.viz_idle = None;
        let viz = self.viz.get_or_insert_with(crate::viz::Viz::new);
        let (bars, peaks) = viz.bars(BANDS, ctx.input(|i| i.stable_dt).min(0.1), playing);
        let mut bars = bars.to_vec();
        let mut peaks = peaks;
        let mut kick = None;
        let still = crate::record::viz_still();
        if self.demo && (crate::showcase() || still.is_some()) {
            // Screenshots are silent: music made up.
            let k;
            (bars, k) = made_up_music(still.unwrap_or(ctx.input(|i| i.time) as f32), BANDS, 1.0);
            kick = Some(k);
            // Held still (`--viz-still`), with peaks from the moments just before it.
            if let Some(t) = still {
                peaks = bars.clone();
                for back in 1..12 {
                    for (peak, was) in peaks.iter_mut().zip(made_up_music(t - back as f32 * 0.05, BANDS, 1.0).0) {
                        *peak = peak.max(was - back as f32 * 0.01);
                    }
                }
            }
        }
        let bass = bars.iter().take(8).sum::<f32>() / 8.0;
        // The song's vibe hears it too, to breathe with it.
        if playing {
            crate::vibe::hear(&bars);
            if let Some(pl) = &self.player {
                let s = pl.state.locked();
                crate::vibe::clock(s.length_ms(), s.position_ms());
            }
        }
        (self.spectrum, self.spectrum_peaks) = (bars.to_vec(), peaks);
        // The glow swells with the bass and kicks on each beat.
        self.beat = kick.unwrap_or_else(|| viz.beat());
        self.pulse = (bass * 0.65 + self.beat * 0.35).min(1.0);
        // Animate while the window can be seen (focused or not, unless the visualisers
        // are set to rest in the background); minimized it costs nothing.
        if crate::lively(ctx, self.calm) {
            // The big visualiser moves at the screen's own rate; the faint wave behind
            // the player bar does not need that and keeps to 30 frames a second.
            let big = matches!(self.nav, Some(Nav::NowPlaying)) && self.viz_style != crate::scenes::OFF;
            if big { ctx.request_repaint() } else { ctx.request_repaint_after(Duration::from_millis(33)) }
        }
    }

    /// Now Playing mood lighting for the whole window: the cover's colours washed
    /// across the backdrop, and a glow from the bottom edge that swells with the bass.
    /// `near` Now Playing (see `now_near`) it is that much of itself.
    fn paint_ambient(&self, ui: &Ui, near: f32) {
        let area = ui.max_rect();
        let top = area.bottom() - area.height() * (0.3 + 0.25 * self.pulse);
        let ink = theme::VizInk::on(theme::viz_ground(self.cover_shown(ui.ctx()), false));
        let glow = ink.color(spectrum_color(0.0)).gamma_multiply((0.1 + 0.3 * self.pulse) * near);
        let mut mesh = egui::Mesh::default();
        for (at, color) in [(pos2(area.left(), area.bottom()), glow), (pos2(area.right(), area.bottom()), glow), (pos2(area.right(), top), Color32::TRANSPARENT), (pos2(area.left(), top), Color32::TRANSPARENT)] {
            mesh.colored_vertex(at, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(egui::Shape::mesh(mesh));
    }

    /// The visualiser across the app (`Config::viz_wide`): Now Playing's own, as it is
    /// drawn there, opened out across the whole window behind the pages
    /// (`theme::WIDE_STRENGTH` strong, the tiles over it as solid as their words need)
    /// while a song plays and the window can be seen.
    ///
    /// There is only this one, drawn from one scene, wherever it is. As Now Playing
    /// opens it closes in from the window onto Now Playing's own place, growing to
    /// Now Playing's strength, and Now Playing then draws it as its own; as Now
    /// Playing closes it opens back out. On the way it passes from behind the tiles
    /// (`Depth::Behind`, drawn before them) to over the page (`Depth::Front`, after
    /// it, as Now Playing draws its own over its page), on the same curve its place
    /// and strength move on (see `wide_viz_depths`). `clip` is where this depth may
    /// draw: the window behind the tiles, only the page's tile over it. With no place
    /// on Now Playing to go to (a video in Theater, no visualiser there) it stays
    /// behind the tiles and fades.
    fn paint_wide_viz(&mut self, ui: &mut Ui, area: Rect, depth: Depth, clip: Rect) {
        let ctx = ui.ctx().clone();
        let playing = self.demo || self.player.as_ref().is_some_and(|p| p.state.locked().playing);
        let on = self.viz_wide && self.viz_style != crate::scenes::OFF && playing && crate::in_view(&ctx);
        // How far it is in behind the pages: it fades as the song stops.
        let shown = ctx.animate_bool_with_time(egui::Id::unique("viz-across-the-app"), on, WIDE_EASE);
        // The tiles turn as solid as their words need over it as it comes in behind
        // them, and back to themselves on Now Playing, where it is not behind them:
        // as solid as the share of it that is behind them.
        if depth == Depth::Behind {
            theme::lit_tiles(shown * (1.0 - self.now_near(&ctx)));
        }
        if !self.viz_wide || self.viz_style == crate::scenes::OFF {
            return;
        }
        let now_playing = matches!(self.nav, Some(Nav::NowPlaying));
        let forward = self.viz_forward(&ctx);
        // In its place on Now Playing it is Now Playing's own (see `now_playing_ui`).
        if now_playing && forward >= 1.0 {
            return;
        }
        let (behind, front) = wide_viz_depths(forward, self.np_viz_at.is_some());
        let weight = if depth == Depth::Behind { behind } else { front };
        if weight <= 0.0 {
            return;
        }
        let (rect, strength) = self.wide_viz_at(area, shown, forward);
        if strength <= 0.0 {
            return;
        }
        let mut lit = ui.new_child(egui::UiBuilder::new().max_rect(area));
        lit.set_clip_rect(clip);
        lit.multiply_opacity(strength * weight);
        self.draw_now_viz(&lit, snap(ui, rect));
    }

    /// How far the visualiser across the app has come in onto Now Playing's place:
    /// 0 behind the pages, 1 Now Playing's own, eased over `WIDE_EASE` either way
    /// (and turning back from wherever it is, if Now Playing opens or closes again).
    fn viz_forward(&self, ctx: &egui::Context) -> f32 {
        ctx.animate_bool_with_time(egui::Id::unique("viz-across-the-app-forward"), matches!(self.nav, Some(Nav::NowPlaying)), WIDE_EASE)
    }

    /// Where the visualiser across the app is (`area`, the window, behind the pages)
    /// and how strongly it shows, `forward` of the way to Now Playing's own: its place
    /// and strength eased between the two. Behind the pages it is as strong as
    /// `shown` leaves it; on Now Playing as Now Playing draws it, which is not at all
    /// while a video takes the page.
    fn wide_viz_at(&self, area: Rect, shown: f32, forward: f32) -> (Rect, f32) {
        let k = wide_viz_near(forward);
        let (np, np_strength) = match self.np_viz_at {
            Some(at) => (at, 1.0),
            None => (area, 0.0),
        };
        let rect = Rect::from_min_max(area.min.lerp(np.min, k), area.max.lerp(np.max, k));
        let behind = theme::WIDE_STRENGTH * shown;
        (rect, behind + (np_strength - behind) * k)
    }

    /// Draws Now Playing's visualiser (the chosen look, in its colours) in `area`, as
    /// strong as `ui` is. The scene moves on once a frame: drawn again in the same
    /// frame (the one visualiser at two depths as it moves between them), it is drawn
    /// from where the scene was before this frame's first, so each draws the same.
    fn draw_now_viz(&mut self, ui: &Ui, area: Rect) {
        let frame = ui.ctx().cumulative_frame_nr();
        let ink = now_ink();
        if self.scene_frame != Some(frame) {
            self.scene_frame = Some(frame);
            self.scene_before = self.scene.clone();
            draw_look(&mut self.scene, ui, area, self.viz_style, &self.spectrum, &self.spectrum_peaks, self.beat, spectrum_color, &ink);
        } else {
            draw_look(&mut self.scene_before.clone(), ui, area, self.viz_style, &self.spectrum, &self.spectrum_peaks, self.beat, spectrum_color, &ink);
        }
    }
    /// The settings' preview of the visualiser's look: a strip as wide as the row,
    /// moving with the song playing or, with none, with made-up music that only stirs
    /// it. Off shows as a dim strip that says so. True when its "Open Now Playing" was
    /// clicked.
    pub(crate) fn viz_preview(&mut self, ui: &mut Ui) -> bool {
        const RADIUS: f32 = 8.0;
        let p = pal();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        let rect = snap(ui, rect);
        if !ui.is_rect_visible(rect) {
            return false;
        }
        let off = self.viz_style == crate::scenes::OFF;
        // On the theme's own background, as on Now Playing; Off is only a dim outline.
        if !off {
            ui.painter().rect_filled(rect, RADIUS, p.bg);
        }
        ui.painter().rect_stroke(rect, RADIUS, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        if off {
            let words = "Off: Now Playing shows the cover on its own";
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, words, FontId::proportional(12.0), p.dim.gamma_multiply(0.8));
        } else {
            self.viz_previewed = true;
            let (made, kick);
            let (bars, peaks, beat) = if self.spectrum.is_empty() {
                // Nothing heard: made-up music, slower and a little quieter than a song.
                (made, kick) = made_up_music(ui.input(|i| i.time) as f32 * 0.75, 96, 0.8);
                if crate::lively(ui.ctx(), self.calm) {
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                }
                (&made[..], &made[..], kick)
            } else {
                (&self.spectrum[..], &self.spectrum_peaks[..], self.beat)
            };
            // The look's square corners kept clear of the strip's rounded ones.
            let area = rect.shrink2(vec2(RADIUS, 1.0));
            draw_look(&mut self.scene_preview, ui, area, self.viz_style, bars, peaks, beat, spectrum_color, &theme::VizInk::on(p.bg));
        }
        // In the corner, on a little of the background so the look never runs through
        // it. (A child of its own: a scope would move the page's cursor back up to it.)
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 6.0))).layout(Layout::right_to_left(Align::Min)));
        let back = corner.painter().add(egui::Shape::Noop);
        let link = corner.link(RichText::new("Open Now Playing").size(11.5));
        if !off {
            corner.painter().set(back, egui::Shape::rect_filled(link.rect.expand2(vec2(6.0, 2.0)), 4.0, p.bg.gamma_multiply(0.85)));
        }
        link.clicked()
    }

    /// Enters or leaves full screen for the music video.
    pub(crate) fn set_video_full(&mut self, ctx: &egui::Context, on: bool) {
        if self.video_full != on {
            self.video_full = on;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
        }
    }

    /// Each frame, in the full window and the mini player alike: whether the music
    /// video is watched and whether its own sound may come in (see `video::gate`), a
    /// switch to its sound on its way let go when it may not, and a song switched to
    /// another version asked about afresh once its new audio plays.
    fn gate_video(&mut self, ctx: &egui::Context) {
        let on_now_playing = !self.mini && matches!(self.nav, Some(Nav::NowPlaying));
        let (window_visible, window_focused) = (crate::in_view(ctx), crate::bench() || ctx.input(|i| i.focused));
        let base = crate::video::GateInput { on_now_playing, video_on: self.video_on, window_visible, window_focused, video_focus_only: self.video_focus, ..Default::default() };
        let now = std::time::Instant::now();
        let (since, dwell_met) = crate::video::dwell(self.focus_since, crate::video::gate(base).showing, now);
        if let Some(since) = since.filter(|_| !dwell_met) {
            ctx.request_repaint_after(crate::video::DWELL.saturating_sub(now.saturating_duration_since(since)));
        }
        self.focus_since = since;
        let video_rendered = self.video.as_ref().is_some_and(|(_, video, shown)| shown.is_some() && !video.failed());
        // (A switch to the video's sound on its way: as if wanted and not made yet.)
        let in_flight = self.revoicing.as_ref().is_some_and(|(_, to_video)| *to_video);
        self.gate_in = crate::video::GateInput { dwell_met, video_rendered, want_mv_audio: in_flight, ..base };
        let gate = crate::video::gate(self.gate_in);
        crate::video::set_showing(on_now_playing && self.video_on);
        // A song started while the video is watched plays the sound that goes with it
        // (see `video::voice`); one started otherwise plays the record.
        crate::video::set_voicing(gate.showing);
        // And while it is on screen as songs start, each song's video is part of its
        // start, and the next song's is fetched near the end of this one.
        crate::video::set_watching(gate.visual_ok);
        let Some(player) = self.player.clone() else { return };
        if gate.revoice == crate::video::RevoiceAction::CancelInFlightVideoSwap
            && let Some((uri, _)) = self.revoicing.take()
        {
            player.revoice_cancel(&uri);
        }
        let (cur, playing, loading, pos, revoices, voiced_now) = {
            let s = player.state.locked();
            (s.current().map(|t| t.uri.clone()), s.playing, s.loading, s.position_ms(), s.revoices(), s.voiced().is_some())
        };
        // A switch asked and let go by the player (or a song started since): it may be
        // asked again.
        settle_revoicing(&mut self.revoicing, &mut self.revoice_seen, revoices);
        // A switch from Spotify's stream to the copy under the video on its way, as the
        // video stops being watched (a blur, a minimize, Now Playing left): let go, as a
        // switch to the video's own sound is (see `revoice`).
        if !gate.showing && !voiced_now && self.revoicing.as_ref().is_some_and(|(of, to_video)| !*to_video && cur.as_deref() == Some(of.as_str())) {
            if let Some((uri, _)) = self.revoicing.take() {
                player.revoice_cancel(&uri);
            }
        }
        // A song switched to another version: the player stops and loads it, and once
        // it plays its video and words are asked about again, for the new audio.
        if let Some(uri) = rematch_settled(&mut self.rematched, cur.as_deref(), loading, playing, pos) {
            self.video_kind.forget(&uri);
            crate::video::forget_choice(&uri);
            forget_words(&uri, &mut self.lyrics, &mut self.lyric_kept, &mut self.lyric_asked, &mut self.lyric_untimed, &mut self.lyric_video_none);
            if self.revoicing.as_ref().is_some_and(|(of, _)| *of == uri) {
                self.revoicing = None;
            }
        }
    }

    /// Switches the song playing to the sound that goes with its video, when that has
    /// changed: the video's own once it is known to be what goes with the picture (or
    /// the listener chose it), the record's again when the Video switch goes off or
    /// the listener chose that. It carries on from the same place in the song, on the
    /// other sound's clock. Asked once for each change, while the song plays.
    fn revoice(&mut self, player: &crate::player::PlayerHandle, t: &Track, picture: &crate::video::Picture, choice: crate::video::Choice, voiced: bool, pos: u32, playing: bool) {
        let want = self.video_on && !crate::youtube::refused() && crate::video::plays_own_sound(t, picture, choice);
        if want == voiced {
            // Taken back before it was made (the Video switch flipped back, say): it
            // isn't made after all.
            if self.revoicing.take().is_some() {
                player.revoice_cancel(&t.uri);
            }
            return;
        }
        // Only while the window is on the video, and has been a moment, with its
        // picture showing; and back to the record's only as the listener asks (see
        // `video::gate`).
        let rendered = self.video.as_ref().is_some_and(|(id, video, shown)| *id == picture.id && shown.is_some() && !video.failed());
        let explicit = crate::video::asks_for_song(self.video_on, t, picture, choice);
        let input = crate::video::GateInput { want_mv_audio: want, currently_voiced: voiced, explicit_song_intent: explicit, video_rendered: rendered, ..self.gate_in };
        match crate::video::gate(input).revoice {
            crate::video::RevoiceAction::SwapToVideo | crate::video::RevoiceAction::SwapToSong => {}
            crate::video::RevoiceAction::CancelInFlightVideoSwap => {
                if self.revoicing.as_ref().is_some_and(|(uri, to_video)| *uri == t.uri && *to_video) {
                    self.revoicing = None;
                    player.revoice_cancel(&t.uri);
                }
                return;
            }
            crate::video::RevoiceAction::None => return,
        }
        let asking = (t.uri.clone(), want);
        if !playing || self.revoicing.as_ref() == Some(&asking) {
            return;
        }
        let at = if want { crate::video::video_clock(picture, choice, pos) } else { crate::video::song_clock(picture, choice, pos) };
        self.revoicing = Some(asking);
        player.revoice(&t.uri, want, at);
    }

    /// The music video over everything, letterboxed on black. Moving the pointer shows
    /// the song and a button to leave; a click pauses, a double-click or Esc leaves.
    /// (The song: its title and artists at the bottom left, with Play/Pause, fading
    /// out once the pointer has been still a while: see `video_hud_shows`.)
    fn video_full_ui(&mut self, ctx: &egui::Context, player: &crate::player::PlayerHandle) {
        let screen = ctx.content_rect();
        let mut leave = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        egui::Area::new(egui::Id::NULL.with("video-full")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
            if let Some((_, video, Some(tex))) = &self.video {
                let size = tex.size_vec2();
                let fit = (rect.width() / size.x).min(rect.height() / size.y);
                let pic = Rect::from_center_size(rect.center(), size * fit);
                // Full screen wants a sharper copy: fetched and swapped in as it comes.
                video.want(pic.height() * ui.pixels_per_point());
                egui::Image::from_texture(tex).paint_at(ui, pic);
            }
            // The pointer moved lately: the controls show for a couple of seconds.
            let moved = egui::Id::NULL.with("video-full-moved");
            let time = ui.input(|i| i.time);
            if ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
                ui.ctx().data_mut(|d| d.insert_temp(moved, time));
            }
            let lately = ui.ctx().data(|d| d.get_temp::<f64>(moved)).is_some_and(|at| video_hud_shows(time - at));
            // The controls fade in and out rather than blink.
            let hud = ui.ctx().animate_bool_with_time(moved.with("fade"), lately, 0.25);
            if lately {
                ui.ctx().request_repaint_after(Duration::from_millis(250));
            }
            if hud > 0.0 {
                let exit = Rect::from_min_size(rect.right_top() + vec2(-56.0, 16.0), vec2(40.0, 40.0));
                ui.painter().circle_filled(exit.center(), 19.0, Color32::from_black_alpha((150.0 * hud) as u8));
                if ctl_at(ui, exit, "video-full-exit", "\u{f066}", 15.0, Color32::WHITE.gamma_multiply(hud), "Leave full screen (Esc)").clicked() {
                    leave = true;
                }
                // At the bottom left, what's playing and a button to pause it.
                let (song, playing) = {
                    let s = player.state.locked();
                    (s.current().map(|t| (t.name.clone(), t.artists.clone())), s.playing)
                };
                if let Some((name, artists)) = song {
                    let card = Rect::from_min_size(pos2(rect.left() + 24.0, rect.bottom() - 24.0 - 72.0), vec2((rect.width() * 0.5).clamp(220.0, 460.0), 72.0));
                    ui.painter().rect_filled(card, 14.0, Color32::from_black_alpha((160.0 * hud) as u8));
                    let button = Rect::from_center_size(pos2(card.left() + 14.0 + 22.0, card.center().y), vec2(44.0, 44.0));
                    let toggle = ui.interact(button, ui.scope_id().with("video-full-play"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    let lit = if toggle.hovered() { 1.0 } else { 0.85 };
                    ui.painter().circle_filled(button.center(), 22.0, Color32::WHITE.gamma_multiply(lit * hud));
                    icon_at(ui, button.center() + vec2(if playing { 0.0 } else { 1.5 }, 0.0), if playing { "\u{f04c}" } else { "\u{f04b}" }, 16.0, Color32::BLACK.gamma_multiply(hud));
                    if toggle.clicked() {
                        player.toggle();
                    }
                    let words = Rect::from_min_max(pos2(button.right() + 14.0, card.top() + 14.0), pos2(card.right() - 16.0, card.bottom() - 14.0));
                    let (top, low) = (Rect::from_min_max(words.min, pos2(words.right(), words.center().y)), Rect::from_min_max(pos2(words.left(), words.center().y), words.max));
                    font_in(ui, top, &name, FontId::new(16.0, theme::bold()), Color32::WHITE.gamma_multiply(hud));
                    text_in(ui, low, &artists, 13.0, Color32::from_white_alpha(190).gamma_multiply(hud));
                }
            }
            if !lately {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
            if resp.double_clicked() {
                leave = true;
            } else if resp.clicked() {
                player.toggle();
            }
        });
        if leave {
            self.set_video_full(ctx, false);
        }
    }

    /// The whole app as a small always-on-top strip: cover, title, controls, seek bar.
    fn mini_ui(&mut self, ui: &mut Ui) {
        let Some(player) = self.player.clone() else { return };
        let (p, ctx) = (pal(), ui.ctx().clone());
        let (cur, playing, loading, pos, length) = {
            let s = player.state.locked();
            (s.current().cloned(), s.playing, s.loading, s.position_ms(), s.length_ms())
        };
        if playing {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(ui.max_rect().shrink(theme::GAP as f32 / 2.0)));
        let mut restore = false;
        let lit = ui.max_rect();
        // No visualiser behind the mini player: its tile is the theme's own.
        theme::lit_tiles(0.0);
        tile(false).show(&mut ui, |ui| {
            let full = ui.available_rect_before_wrap();
            ui.allocate_rect(full, Sense::hover());
            // Dragging any empty part moves the window.
            if ui.interact(full, ui.scope_id().with("move"), Sense::drag()).drag_started() && !crate::pin::locked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let side = full.height();
            let art = snap(ui, Rect::from_min_size(full.min, vec2(side, side)));
            // Two tidy zones right of the cover, sharing one left edge: the song on top,
            // the controls and seek bar in one line along the bottom.
            let left = art.right() + 14.0;
            let expand = Rect::from_center_size(pos2(full.right() - 11.0, full.top() + 13.0), vec2(22.0, 22.0));
            restore = ctl_at(ui, expand, "expand", "\u{f065}", 12.0, p.dim, "Back to the full window").clicked();
            crate::pin::button(ui, expand.translate(vec2(-24.0, 0.0)), true);
            let Some(t) = cur else {
                cover(ui, art, None, 5.0, "", Kind::Album);
                text_in(ui, Rect::from_min_max(pos2(left, full.top() + 2.0), pos2(expand.left() - 30.0, full.top() + 24.0)), "Nothing playing", 13.0, p.dim);
                return;
            };
            cover(ui, art, t.art.as_deref(), 5.0, &t.album, Kind::Album);
            title_in(ui, Rect::from_min_max(pos2(left, full.top() + 2.0), pos2(expand.left() - 30.0, full.top() + 24.0)), &t.name, FontId::proportional(14.0), p.text);
            // Volume is just a speaker under the expand button until the pointer is on
            // it; then the slider opens out to its left and stays while it is in use.
            let line = full.top() + 34.0;
            let speaker = Rect::from_center_size(pos2(full.right() - 11.0, line), vec2(22.0, 22.0));
            let vol_bar = Rect::from_min_max(pos2(speaker.left() - 76.0, line - 7.0), pos2(speaker.left() - 4.0, line + 7.0));
            let key = egui::Id::NULL.with("mini-volume-open");
            let was_open = ctx.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
            let vol = ui.interact(if was_open { vol_bar } else { Rect::NOTHING }, ui.scope_id().with("volume"), Sense::click_and_drag());
            let open = vol.dragged() || ui.rect_contains_pointer(if was_open { vol_bar.union(speaker).expand(4.0) } else { speaker });
            if open != was_open {
                ctx.data_mut(|d| d.insert_temp(key, open));
                ctx.request_repaint();
            }
            let glyph = match self.volume {
                v if v <= 0.001 => icons().volume_off,
                v if v < 0.5 => icons().volume_low,
                _ => icons().volume,
            };
            if ctl_at(ui, speaker, "mute", glyph, 12.0, p.dim, "Volume (click to mute)").clicked() {
                self.toggle_mute(&player);
            }
            if was_open {
                if let Some(v) = paint_bar(ui, vol_bar, &vol, self.volume, p.accent2, &[]) {
                    self.volume = v;
                    self.muted = None;
                    player.set_volume(v);
                }
                if vol.drag_stopped() || vol.clicked() {
                    let v = self.volume;
                    config::update(|c| c.volume = v);
                }
            }
            let text_end = if was_open { vol_bar.left() } else { speaker.left() } - 6.0;
            text_in(ui, Rect::from_min_max(pos2(left, full.top() + 24.0), pos2(text_end, full.top() + 42.0)), &t.artists, 12.0, p.dim);

            let row = full.bottom() - 18.0;
            let at = |dx: f32, size: f32| Rect::from_center_size(pos2(left + dx, row), vec2(size, size));
            if ctl_at(ui, at(11.0, 26.0), "prev", icons().prev, 14.0, p.text, "Previous").clicked() {
                player.prev();
            }
            let play = ui.interact(at(46.0, 32.0), ui.scope_id().with("play"), Sense::click());
            paint_play(ui, at(46.0, 32.0), &play, if loading { PlayGlyph::Loading } else if playing { PlayGlyph::Pause } else { PlayGlyph::Play });
            if play.clicked() {
                player.toggle();
            }
            if ctl_at(ui, at(81.0, 26.0), "next", icons().next, 14.0, p.text, "Next").clicked() {
                player.next();
            }
            // Time left of the song, right-aligned under the expand button.
            let clock = Rect::from_min_max(pos2(full.right() - 38.0, row - 9.0), pos2(full.right(), row + 9.0));
            ui.painter().text(clock.right_center(), Align2::RIGHT_CENTER, time(pos.min(length)), FontId::monospace(12.0), p.dim);
            let bar = Rect::from_min_max(pos2(left + 106.0, row - 7.0), pos2(clock.left() - 4.0, row + 7.0));
            let seek = ui.interact(bar, ui.scope_id().with("seek"), Sense::click_and_drag());
            let dur = length;
            let frac = self.seeking.unwrap_or(if dur == 0 { 0.0 } else { pos as f32 / dur as f32 });
            let picked = paint_bar(ui, bar, &seek, frac, p.accent, &[]);
            if picked.is_some() && dur > 0 {
                // (In the song the drag began on: see `seek_in`.)
                if self.seeking.is_none() {
                    ui.data_mut(|d| d.insert_temp(seek.id, player.load_number()));
                }
                self.seeking = picked;
            }
            if seek.drag_stopped() || seek.clicked() {
                if let Some(f) = self.seeking.take() {
                    let load = ui.data(|d| d.get_temp(seek.id)).unwrap_or_else(|| player.load_number());
                    player.seek_in(load, (f * dur as f32) as u32);
                }
            }
        });
        lit_edge(&ui, "mini", lit, playing);
        if restore {
            self.set_mini(&ctx, false);
        }
    }

    /// Brand, back/forward, Home, search and the account menu.
    fn top_bar(&mut self, ui: &mut Ui) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let full = ui.max_rect();
        // Added first, so every control in the bar sits on top of it.
        title_drag(ui, full.expand(8.0));
        ui.horizontal_centered(|ui| {
            ui.add_space(2.0);
            // The logo and the name go Home, as in most apps.
            let (mark, logo) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
            paint_logo(ui, mark);
            ui.add_space(3.0);
            let name = ui.add(egui::Label::new(wordmark(18.0)).sense(Sense::click()).selectable(false));
            let brand = logo.union(name);
            if brand.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if brand.on_hover_text("Home").clicked() && !matches!(self.nav, Some(Nav::Home)) {
                self.open(&ctx, Nav::Home);
            }
            ui.add_space(18.0);
            // The library's own place: its icon here shows it and puts it away, always
            // in the same spot. (Put away for Theater, it shows it beside the video.)
            let theater_away = matches!(self.nav, Some(Nav::NowPlaying)) && self.theater_lit && !self.lib_open_playing;
            let away = self.lib_hidden || theater_away;
            let (at, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
            // A shelf of books: the library itself, shown or put away, set apart from
            // the panel icon in its heading that folds it.
            let hit = ui.interact(at, ui.scope_id().with("library-open"), Sense::click());
            // (What the tour lights for the library while it is put away.)
            crate::tour::mark(ui, "library-button", at);
            paint_ctl(ui, at, &hit, "", 16.0, p.dim);
            let lit = ui.ctx().animate_bool_with_time(hit.id.with("lit"), hit.hovered(), 0.12);
            icon_at(ui, at.center(), icons().library, 16.0 * (1.0 - 0.1 * pressed(ui, &hit)), if away { p.dim.lerp_to_gamma(p.text, lit) } else { p.text });
            if hover(hit.on_hover_cursor(egui::CursorIcon::PointingHand), if away { "Show your library" } else { "Hide your library" }).clicked() {
                if away {
                    self.lib_hidden = false;
                    config::update(|c| c.lib_hidden = false);
                    self.lib_open_playing |= theater_away;
                } else {
                    self.lib_hidden = true;
                    config::update(|c| c.lib_hidden = true);
                }
            }
            ui.add_space(8.0);

            // Back and forward, then the two places to start from.
            let digging = matches!(&self.nav, Some(Nav::YouTube(u)) if u.starts_with("crate"));
            // (Lit on every page of digging; it opens the Dig from all but the Dig itself.)
            let opens = crate::dig::dig_opens_from(match &self.nav {
                Some(Nav::YouTube(u)) => Some(u.as_str()),
                _ => None,
            });
            let at = if matches!(self.nav, Some(Nav::Home)) { Some(0) } else if digging { Some(3) } else { None };
            let (picked, to_dig) = nav_pill(ui, at, !self.back.is_empty(), !self.forward.is_empty(), full.width() >= 1000.0);
            if to_dig && opens {
                self.rest_on_dig(&ctx);
            }
            match picked {
                Some(0) if at != Some(0) => self.open(&ctx, Nav::Home),
                Some(1) => self.go_back(&ctx),
                Some(2) => self.go_forward(&ctx),
                Some(3) if opens => self.open(&ctx, Nav::YouTube("crates:dig".into())),
                _ => {}
            }

            // Search sits alone in the middle of the bar, whatever is either side of it.
            // Kept clear of the right end too (the account, theme and window buttons, as
            // wide as they were last drawn). Where centred it would run under them, it
            // takes the room between instead.
            let right_w: f32 = ctx.data(|d| d.get_temp(egui::Id::unique("bar-right"))).unwrap_or(300.0);
            let (left_edge, right_edge) = (ui.cursor().left() + 10.0, full.right() - right_w - 12.0);
            let centred = (full.width() * 0.4).clamp(180.0, 560.0).min(full.width() - 2.0 * (ui.cursor().left() - full.left() + 12.0)).min(2.0 * (right_edge - full.center().x) - 32.0);
            let (search_w, start) = if centred >= 160.0 { (centred, full.center().x - centred / 2.0 - 16.0) } else { ((right_edge - left_edge - 32.0).max(40.0), left_edge) };
            // The longest hint that fits beside the shortcut; the shortcut goes first when
            // there is no room for both.
            let fits = |text: &str, extra: f32| ui.painter().layout_no_wrap(text.to_owned(), egui::TextStyle::Body.resolve(ui.style()), p.dim).size().x + extra <= search_w;
            // The magnifying glass is drawn in the pill, not written into the hint, so the
            // typing starts after it rather than under it.
            const GLASS: f32 = 40.0;
            let hints = ["Search songs, or paste a Spotify, YouTube or SoundCloud link", "Search songs, or paste a link", "Search songs", "Search"];
            let (hint, shortcut) = hints
                .iter()
                .map(|h| (h.to_string(), true))
                .find(|(h, _)| fits(h, GLASS + 14.0 + keycaps_w(ui.painter(), keys::keys(Hot::Search)) + 16.0))
                .unwrap_or_else(|| ("Search".to_owned(), false));
            ui.add_space((start - ui.cursor().left()).max(10.0));
            let searched_before = self.search.len();
            let search = ui
                .scope(|ui| {
                    // A full pill: fully rounded ends, lit border while typing.
                    let v = ui.visuals_mut();
                    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(19);
                    }
                    v.selection.stroke = Stroke::new(1.0, p.accent);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text(hint)
                            .desired_width(search_w)
                            // The font's line has more room above the capitals than below the
                            // baseline, so even margins put the words a pixel above the
                            // middle, off the glass and the shortcut: one more above.
                            .margin(egui::Margin { left: GLASS as i8, right: 36, top: 11, bottom: 9 }),
                    )
                })
                .inner;
            icon_at(ui, pos2(search.rect.left() + 22.0, search.rect.center().y), icons().search, egui::TextStyle::Body.resolve(ui.style()).size, if search.has_focus() { p.text } else { p.dim });
            // Inside the pill's right end: a clear button, or the shortcut while it is empty.
            let end = Rect::from_center_size(pos2(search.rect.right() - 20.0, search.rect.center().y), vec2(24.0, 24.0));
            if !self.search.is_empty() {
                if ctl_at(ui, end, "clear-search", "\u{f00d}", 11.0, p.dim, "Clear").clicked() {
                    self.search.clear();
                    search.request_focus();
                }
            } else if !search.has_focus() && shortcut {
                keycaps(ui.painter(), pos2(search.rect.right() - 16.0, search.rect.center().y), keys::keys(Hot::Search), 0.7);
            }
            if keys::hit(ui.ctx(), Hot::Search) {
                search.request_focus();
                // What was searched for last is taken in whole, so typing replaces it.
                select_whole(ui.ctx(), search.id, &self.search);
            }
            if search.changed() {
                self.typed = Some((self.search.trim().to_owned(), std::time::Instant::now()));
            }
            self.search_ahead(&ctx);
            // A link opens its page: pasted, straight away; typed, on Enter.
            // (A party's invite link joins the party, as opening it does.)
            let pasted_now = search.changed() && self.search.len() >= searched_before + 12 && (crate::pasted(&self.search).is_some() || crate::along::party_link(&self.search).is_some());
            if pasted_now || (search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && !self.search.trim().is_empty()) {
                let q = self.search.trim().to_owned();
                if crate::along::join_link(&q) {
                    self.search.clear();
                } else {
                    // What was searched for is remembered, here only (see `search::remembered`).
                    if crate::pasted(&q).is_none() {
                        config::update(|c| c.recent_searches = crate::search::remembered(&c.recent_searches, &q));
                    }
                    self.open(&ctx, crate::pasted(&q).unwrap_or(Nav::Search(q)));
                }
            }
            // The empty box, while typed in, lists what was searched for last.
            if let Some(what) = recent_searches(ui, &search, self.search.is_empty()) {
                config::update(|c| c.recent_searches = crate::search::recent_after(&c.recent_searches, &what));
                if let crate::search::RecentDo::Search(q) = what {
                    self.search = q.clone();
                    self.open(&ctx, Nav::Search(q));
                }
            }

            let right = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                window_buttons(ui);
                ui.add_space(4.0);
                let switcher = ui.scope(|ui| self.theme_switcher(ui)).response.rect;
                crate::tour::mark(ui, "theme", switcher);
                ui.add_space(4.0);
                // The listener's own corner: their name with a round mark, and under it
                // their stats, Settings and the Spotify connection.
                let name = self.profile_name();
                // (What a listening party calls this listener.)
                crate::along::set_me(&name);
                // The corner keeps its place whatever the queue's width: it belongs to the
                // top bar, not the queue. The queue's narrowest (and first) width is the one
                // where the mark sits right over its left edge, where its words start.
                if let Some(left) = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("queue-left"))) {
                    let spare = ui.available_rect_before_wrap().right() - (left - CHIP_PAD + profile_chip_w(ui, &name));
                    let w: f32 = ctx.data(|d| d.get_temp(egui::Id::unique("queue-w"))).unwrap_or(290.0);
                    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("queue-min"), w - spare));
                }
                let mut to_settings = keys::hit(ui.ctx(), Hot::Settings);
                let mut to_stats = false;
                let mut to_profile = false;
                let chip = profile_chip(ui, &name);
                crate::tour::mark(ui, "account", chip.rect);
                let mut sign = false;
                right_popover(&chip).show(|ui| {
                    ui.set_width(236.0);
                    // The head: the mark changes the picture, the name beside it opens
                    // the profile in Settings. Either closes the menu first, so it is
                    // never left open behind the file dialog or over the page.
                    let head = account_head(ui, &name, crate::profile::picture().as_ref(), !self.no_spotify);
                    if head.avatar.clicked() {
                        ui.close();
                        self.pick_picture(ui.ctx(), true);
                    } else if head.profile.clicked() {
                        ui.close();
                        to_profile = true;
                    }
                    ui.separator();
                    let item = |ui: &mut Ui, icon: &str, text: &str, keys: &str| {
                        let words = format!("{icon}{}{text}", theme::gap());
                        let r = ui.add(egui::Button::new(RichText::new(&words)).min_size(vec2(ui.available_width(), 26.0)));
                        // The keys only where they fit beside the words; never over them.
                        let used = ui.painter().layout_no_wrap(words, egui::TextStyle::Button.resolve(ui.style()), p.text).size().x + ui.spacing().button_padding.x;
                        if !keys.is_empty() && used + 14.0 + keycaps_w(ui.painter(), keys) + 6.0 <= r.rect.width() {
                            keycaps(ui.painter(), r.rect.right_center() - vec2(6.0, 0.0), keys, 0.8);
                        }
                        r.clicked()
                    };
                    if item(ui, "\u{f080}", "Listening stats", "") {
                        to_stats = true;
                        ui.close();
                    }
                    if item(ui, "\u{f013}", "Settings", keys::keys(Hot::Settings)) {
                        to_settings = true;
                        ui.close();
                    }
                    if item(ui, "\u{f11c}", "Shortcuts", keys::keys(Hot::Shortcuts)) {
                        self.shortcuts = true;
                        ui.close();
                    }
                    if item(ui, "\u{f05a}", "Take the tour", "") {
                        self.open_tour();
                        ui.close();
                    }
                    ui.separator();
                    if item(ui, if self.no_spotify { "\u{f1bc}" } else { "\u{f08b}" }, if self.no_spotify { "Connect Spotify" } else { "Sign out of Spotify" }, "") {
                        sign = true;
                        ui.close();
                    }
                });
                if sign {
                    self.sign_out();
                }
                if to_profile {
                    self.open_settings_at(&ctx, crate::settings::Tab::Connections, crate::settings::Row::Name);
                } else if to_settings && !matches!(self.nav, Some(Nav::Settings)) {
                    self.open(&ctx, Nav::Settings);
                }
                if to_stats && !matches!(self.nav, Some(Nav::Stats)) {
                    self.open(&ctx, Nav::Stats);
                }
                if self.loading {
                    ui.spinner();
                }
                ui.add_space(4.0);
                match update_notice(ui) {
                    Some(true) => crate::update::restart(),
                    Some(false) if !matches!(self.nav, Some(Nav::Settings)) => self.open(&ctx, Nav::Settings),
                    _ => {}
                }
            });
            let used = right.response.rect.width();
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("bar-right"), used));
        });
    }

    /// "Your Library": Liked Songs, then playlists, albums and artists with artwork.
    fn sidebar(&mut self, ui: &mut Ui) {
        let p = pal();
        let ctx = ui.ctx().clone();
        // A fixed-height row with the button pinned to the right edge, so it cannot
        // stretch or push the panel wider while it is being resized.
        // The heading and the tabs start where the covers below do (the rows are inset
        // for their hover); the new playlist button sits over the rows' right edge.
        const INSET: f32 = 6.0;
        let playing_page = matches!(self.nav, Some(Nav::NowPlaying));
        let rail = self.lib_rail || self.lib_narrow || (playing_page && !self.lib_open_playing);
        // The library's icon folds it to a rail of covers and back. (On Now Playing,
        // where it shows folded, opening or folding it holds for that page alone.)
        let fold = |app: &mut Self, ui: &Ui, at: Rect| {
            let hit = ui.interact(at, ui.scope_id().with("library-fold"), Sense::click());
            if hit.hovered() {
                ui.painter().rect_filled(at, 8.0, p.hover);
            }
            icon_at(ui, at.center(), icons().playlist, 19.0, if hit.hovered() { p.text } else { p.dim });
            if hover(hit.on_hover_cursor(egui::CursorIcon::PointingHand), "Fold your library").clicked() {
                if playing_page {
                    app.lib_open_playing = false;
                } else {
                    app.lib_rail = true;
                    config::update(|c| c.lib_rail = true);
                }
            }
        };
        let new_playlist = |app: &mut Self, ui: &Ui, at: Rect| {
            if ctl_at(ui, at, "new-playlist", "+", 17.0, p.dim, "New playlist").clicked() {
                app.dialog = Some(NameDialog { heading: "New playlist", text: String::new(), rename: None, with: Vec::new(), mix: None, just_opened: true });
            }
        };
        if rail {
            // Folded, one column on the covers' centre line: the library's icon to open
            // it again, New playlist as a round button, a short rule, then the covers.
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            let square = Rect::from_center_size(row.center(), vec2(40.0, 40.0));
            let hit = ui.interact(square, ui.scope_id().with("library-fold"), Sense::click());
            if hit.hovered() {
                ui.painter().rect_filled(square, 8.0, p.hover);
            }
            icon_at(ui, square.center(), icons().playlist, 21.0, if hit.hovered() { p.text } else { p.dim });
            let hint = if self.lib_narrow { "Make the window wider to open your library" } else { "Open your library" };
            if hover(hit.on_hover_cursor(egui::CursorIcon::PointingHand), hint).clicked() && !self.lib_narrow {
                if playing_page && !self.lib_rail {
                    self.lib_open_playing = true;
                } else {
                    self.lib_rail = false;
                    config::update(|c| c.lib_rail = false);
                    self.lib_open_playing |= playing_page;
                }
            }
            // (The + sits just under it, the two one group.)
            ui.add_space(2.0);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            let round = Rect::from_center_size(row.center(), vec2(36.0, 36.0));
            let hit = ui.interact(round, ui.scope_id().with("new-playlist"), Sense::click());
            ui.painter().circle_filled(round.center(), 18.0, if hit.hovered() { p.hover.lerp_to_gamma(p.text, 0.08) } else { p.hover });
            icon_at(ui, round.center(), "+", 17.0, if hit.hovered() { p.text } else { p.dim });
            if hover(hit.on_hover_cursor(egui::CursorIcon::PointingHand), "New playlist").clicked() {
                self.dialog = Some(NameDialog { heading: "New playlist", text: String::new(), rename: None, with: Vec::new(), mix: None, just_opened: true });
            }
            ui.add_space(10.0);
            let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(Rect::from_center_size(rule.center(), vec2(28.0, 1.0)).x_range(), rule.center().y, Stroke::new(1.0, p.border));
            ui.add_space(10.0);
        } else {
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let icon = Rect::from_min_size(pos2(row.left() + INSET - 6.0, row.top()), vec2(32.0, 32.0));
            fold(self, ui, icon);
            // (Shown and put away by its icon at the top left, beside the logo.)
            text_in(ui, Rect::from_min_max(pos2(icon.right() + 4.0, row.top()), pos2(row.right() - 56.0, row.bottom())), "Your Library", 15.0, p.text);
            // (How it's sorted, an icon just before the new playlist button.)
            if let Some(sort) = library_sort_control(ui, Rect::from_center_size(pos2(row.right() - 40.0, row.center().y), vec2(24.0, 26.0)), self.lib_sort) {
                self.lib_sort = sort;
                config::update(|c| c.lib_sort = sort);
            }
            new_playlist(self, ui, Rect::from_center_size(pos2(row.right() - 13.0, row.center().y), vec2(26.0, 26.0)));
            ui.add_space(8.0);
        }
        // What the library shows, as tabs like the side panel's: All is a tab of its own,
        // so showing everything is a choice that can be seen, not a chip clicked off.
        // (Kept to the panel's width: where they don't all fit, they scroll sideways
        // rather than hold the panel wider than it is being dragged to.)
        let (tabs, _) = ui.allocate_exact_size(vec2(ui.available_width(), if rail { 0.0 } else { 22.0 }), Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(tabs.min + vec2(INSET, 0.0), tabs.max)).layout(Layout::left_to_right(Align::Center)), |ui| {
            if rail {
                return;
            }
            egui::ScrollArea::horizontal().id_salt("library-tabs").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let counts = [None, Some(self.playlists.len() + self.sc_cards.len() + 1), Some(self.albums.len()), Some(crate::kinship::rows(&self.artists).len())];
            for ((kind, label), n) in [(None, "All"), (Some(Kind::Playlist), "Playlists"), (Some(Kind::Album), "Albums"), (Some(Kind::Artist), "Artists")].into_iter().zip(counts) {
                let on = self.lib_filter == kind;
                let text = RichText::new(label).size(12.5).monospace().color(if on { p.accent } else { p.dim });
                let tab = ui.add(Label::new(text).selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                if on {
                    ui.painter().hline(tab.rect.x_range(), tabs.bottom() - 1.0, Stroke::new(2.0, p.accent));
                } else if tab.hovered() {
                    ui.painter().text(tab.rect.left_top(), Align2::LEFT_TOP, label, FontId::monospace(12.5), p.text);
                }
                let tab = match n {
                    Some(n) => tab.on_hover_text(tab_count(n, label)),
                    None => tab,
                };
                if tab.clicked() {
                    self.lib_filter = kind;
                }
            }
            });
        });
        ui.add_space(if rail { 0.0 } else { 8.0 });
        let mut open = None;
        let mut warm = None;
        let mut hide: Option<Card> = None;
        // A list queued whole from its row's menu.
        let mut queue: Option<(Kind, Card, bool)> = None;
        let mut again = false;
        // (The rail shows everything: its tabs are folded away with it.)
        let wanted = |kind: Kind| rail || self.lib_filter.is_none_or(|f| f == kind);
        // The library keeps its place while pages change beside it.
        // (Folded, no bar: it would push the covers off their centre line. The wheel
        // still scrolls.)
        let bar = if rail { egui::scroll_area::ScrollBarVisibility::AlwaysHidden } else { egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded };
        // The SoundCloud profile saved in Settings: its likes and playlists.
        if !self.sc_asked {
            self.sc_asked = true;
            let (tx, wake) = (self.tx.clone(), ctx.clone());
            crate::pool::spawn(move || {
                let _ = tx.send(crate::Msg::SoundCloud(crate::youtube::sound_account()));
                wake.request_repaint();
            });
        }
        // What the tab lists: Liked Songs first, always, then what is pinned, in the
        // pins' order, then the rest as it comes (see `pinned`).
        let mut listed: Vec<(Kind, Pin, &Card)> = self.sc_cards.iter().filter(|_| wanted(Kind::Playlist)).map(|c| (Kind::YtList, Pin::new(Shelf::Playlist, &c.id), c)).collect();
        // (An artist of several accounts followed is one row: see `kinship::rows`.)
        let artists = crate::kinship::rows(&self.artists);
        // (Which of them Spotify lists: the rest are followed here only.)
        let spotify_follows = &self.spotify_artists;
        for (kind, shelf, list) in [(Kind::Playlist, Shelf::Playlist, &self.playlists), (Kind::Album, Shelf::Album, &self.albums), (Kind::Artist, Shelf::Artist, &artists)] {
            if wanted(kind) {
                listed.extend(list.iter().map(|c| (kind, Pin::new(shelf, &c.id), c)));
            }
        }
        // (Not moved from under the pointer: see `HeldPlays`.)
        let pointer_over = ui.rect_contains_pointer(ui.max_rect());
        crate::arrange::library_order(&mut listed, self.lib_sort, |(_, _, c)| c, self.lib_played.get(pointer_over));
        let (listed, pins) = crate::pinned::ordered(&crate::pinned::all(), listed, |(_, key, _)| key.clone());
        let mut pin: Option<(Pin, bool)> = None;
        let mut rename = None;
        let mut recover = None;
        // The pinned rows, where they are, for one dragged among them.
        let mut pinned_rows: Vec<(Rect, Pin)> = Vec::new();
        let pointer = ctx.pointer_interact_pos();
        let mut drop_at = None;
        // (For which lists have a radio to offer: see `App::radio_bare`.)
        let (demo, no_spotify) = (self.demo, self.no_spotify);
        let area = egui::ScrollArea::vertical().id_salt("library").auto_shrink([false, false]).scroll_bar_visibility(bar).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if wanted(Kind::Playlist) {
                let liked = lib_row_at(ui, Kind::Liked, &liked_card(), matches!(self.nav, Some(Nav::Liked)), None);
                drop_target(ui, liked.rect, &liked_card());
                if liked.clicked() {
                    open = Some(Nav::Liked);
                }
                // (Its only line is its radio: nothing liked yet, no menu.)
                let menu = crate::cards::menu(Kind::Liked, &crate::cards::Place { bare: crate::radio_bare(Kind::Liked, &liked_card(), demo, no_spotify), ..Default::default() });
                if !menu.is_empty() {
                    crate::entity_menu::context(&liked, |ui| {
                        match crate::cards::pick(ui, &menu).and_then(|a| card_act(a, Kind::Liked, &liked_card())) {
                            Some(Act::Open(nav)) => open = Some(nav),
                            Some(Act::QueueCard(kind, c, next)) => queue = Some((kind, c, next)),
                            _ => {}
                        }
                    });
                }
            }
            for (i, (kind, key, c)) in listed.into_iter().enumerate() {
                let is_pinned = i < pins;
                let here = match (&self.nav, kind) {
                    (Some(Nav::Artist(ArtistRef::Channel(x))), Kind::Artist) => self.page.link == c.id || x.id == c.id || (self.page.label == "artist" && self.page.kin.iter().any(|m| m.page == c.id)),
                    (Some(Nav::Playlist(x)), Kind::Playlist) => x.id == c.id,
                    (Some(Nav::Artist(x)), Kind::Artist) => x.id == c.id,
                    (Some(Nav::Album(id)), Kind::Album) | (Some(Nav::YouTube(id)), Kind::YtList) => *id == c.id,
                    _ => false,
                };
                let row = lib_row_at(ui, kind, c, here, Some(is_pinned));
                if kind == Kind::Playlist {
                    drop_target(ui, row.rect, c);
                }
                if is_pinned {
                    pinned_rows.push((row.rect, key.clone()));
                }
                if row.drag_started() {
                    self.lib_drag = Some(key.clone());
                }
                if row.clicked() {
                    open = Some(nav_for(kind, c));
                }
                if row.hovered() && matches!(kind, Kind::Album | Kind::Artist) {
                    warm = Some(nav_for(kind, c));
                }
                crate::entity_menu::context(&row, |ui| {
                    // A playlist can be renamed and given a cover from here too (one of
                    // Spotify's as well: its name and cover here are noobify's own, as on
                    // its page); one made here is deleted, one of Spotify's only leaves
                    // this list.
                    use crate::cards::CardAction as Do;
                    let place = crate::cards::Place { own: kind == Kind::Playlist && crate::library::is_own(&c.id), pinned: Some(is_pinned), bare: crate::radio_bare(kind, c, demo, no_spotify), list: kind == Kind::Playlist };
                    // (An artist, channel or profile followed here and not on Spotify
                    // is no longer followed: its line says that, not what hiding does.
                    // By any of their accounts: see `followed_here_only`.)
                    let here_only = kind == Kind::Artist && followed_here_only(crate::library::follows(&c.id), &crate::kinship::pages_of(&c.id), spotify_follows);
                    if let Some(a) = crate::cards::pick(ui, &crate::cards::menu_here(kind, &place, here_only)) {
                        match a {
                            Do::Radio(_) => open = crate::list_radio(kind, c, None).map(Nav::Radio),
                            Do::AddToQueue | Do::PlayNext => queue = Some((kind, c.clone(), a == Do::PlayNext)),
                            Do::Rename => rename = Some(c.clone()),
                            Do::ChangeCover => recover = Some(c.id.clone()),
                            Do::Pin | Do::Unpin => pin = Some((key.clone(), !is_pinned)),
                            Do::Delete | Do::RemoveFromLibrary | Do::Unfollow => hide = Some(c.clone()),
                        }
                    }
                });
            }
            // A row dragged among the pins: where it would go, marked by a line.
            if let (Some(dragged), Some(at)) = (&self.lib_drag, pointer) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                if let Some((spot, y)) = drop_spot(&pinned_rows, dragged, at.y).filter(|_| ui.clip_rect().x_range().contains(at.x)) {
                    ui.painter().hline(pinned_rows[0].0.x_range(), y, Stroke::new(2.0, p.accent));
                    drop_at = Some(spot);
                }
            }
            if rail {
                // (No room for words: the rail's covers say it all.)
            } else if self.reconnecting.is_some() && !crate::net::up() {
                // Offline (see `net`): the player bar's chip says so; nothing spins.
            } else if let Some(why) = &self.reconnecting {
                // Offline (or Spotify unreachable) at start: what was kept is shown,
                // and the sign-in is renewed by itself once Spotify answers.
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Reconnecting to Spotify…").size(12.0).color(p.dim)).on_hover_text(format!("Showing what was kept from last time. It updates by itself once Spotify answers.\n\n{why}"));
                });
            } else if let Some(why) = &self.library_error {
                ui.add_space(8.0);
                ui.label(RichText::new("Your Spotify library could not be read.").size(12.0).color(p.dim)).on_hover_text(why);
                again = ui.link(RichText::new("Try again").size(12.0)).clicked();
            } else if !self.no_spotify && !self.library_read && self.spotify_lists.is_empty() && self.albums.is_empty() && self.artists.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new("Loading your library…").size(12.0).color(p.dim));
            }
            if let Some((done, total)) = *crate::shelf::FILLING.lock().unwrap() {
                // Hundreds of songs new to noobify (the first run, mostly) take a while:
                // said, so a playlist not yet whole is not a mystery.
                if total >= 200 {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("Getting your library ready · {} of {} songs", count(done), count(total))).size(12.0).color(p.dim))
                        .on_hover_text("Every song of your playlists and liked songs is looked up once, so each opens whole straight away. Only songs new to noobify are.");
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                }
            }
        });
        if let Some(dragged) = self.lib_drag.clone() {
            // Near the top or bottom edge, the list scrolls to follow the dragged row.
            if let Some(at) = pointer {
                let view = area.inner_rect;
                let step = if at.y < view.top() + 24.0 { 8.0 } else if at.y > view.bottom() - 24.0 { -8.0 } else { 0.0 };
                if step != 0.0 && view.x_range().contains(at.x) {
                    ui.scroll_with_delta(vec2(0.0, step));
                    ui.ctx().request_repaint();
                }
            }
            if !ui.input(|i| i.pointer.any_down()) {
                // Let go: among the pins it goes there (pinned, if it wasn't); anywhere
                // else, nothing changes.
                if let Some(spot) = drop_at {
                    crate::pinned::place(&dragged, &spot);
                }
                self.lib_drag = None;
            }
        }
        if let Some((key, on)) = pin {
            crate::pinned::set(&key, on);
        }
        if let Some((kind, c, next)) = queue {
            self.queue_card(&ctx, kind, c, next);
        }
        if let Some(c) = rename {
            self.dialog = Some(NameDialog { heading: "Rename playlist", text: c.name.clone(), rename: Some(c.id.clone()), with: Vec::new(), mix: None, just_opened: true });
        }
        if let Some(id) = recover {
            self.edit(&ctx, Edit::Cover(id, true));
        }
        if again {
            self.refresh_library(&ctx);
        }
        if let Some(c) = hide {
            if crate::library::is_own(&c.id) {
                self.edit(&ctx, Edit::Delete(c.id.clone()));
            } else if crate::library::follows(&c.id) {
                // Followed here (a channel among them): no longer followed, rather than
                // hidden, which kept it in the library's file and back at the next start.
                self.follow(&ctx, c, false);
            } else if crate::library::saves_album(&c.id) {
                // An album saved here, likewise: no longer saved.
                self.save_album(&ctx, c, false);
            } else {
                self.hide_from_library(&ctx, &c);
            }

        }
        if let Some(nav) = warm {
            self.hover_card(&ctx, nav);
        }
        if let Some(nav) = open {
            self.open(&ctx, nav);
        }
    }

    /// What the page's view is kept under, when it keeps one (see `arrange::key_for`).
    fn view_key(&self) -> Option<String> {
        let nav = self.nav.as_ref()?;
        crate::arrange::key_for(crate::page_key(nav), if let Nav::YouTube(url) = nav { Some(url) } else { None })
    }

    /// Shows the page's list as `view` says, and keeps that for the page.
    fn set_view(&mut self, view: crate::arrange::View) {
        self.view.1 = view;
        if let Some(key) = self.view_key() {
            crate::arrange::keep(&key, view);
        }
    }

    /// What the page is, as a pin, when it is in the library (Liked Songs never is).
    fn page_pin(&self) -> Option<Pin> {
        let has = |list: &[Card], id: &str| list.iter().any(|c| c.id == id);
        match self.nav.as_ref()? {
            Nav::Playlist(c) if has(&self.playlists, &c.id) => Some(Pin::new(Shelf::Playlist, &c.id)),
            Nav::YouTube(id) if has(&self.sc_cards, id) => Some(Pin::new(Shelf::Playlist, id)),
            // (An album by the id the library keeps it under, whichever link or song
            // its page was opened from.)
            Nav::Album(_) | Nav::YouTube(_) if self.page.album.as_ref().is_some_and(|a| has(&self.albums, &a.id)) => self.page.album.as_ref().map(|a| Pin::new(Shelf::Album, &a.id)),
            Nav::Album(id) if has(&self.albums, id) => Some(Pin::new(Shelf::Album, id)),
            Nav::Artist(c) if !c.channel() && has(&self.artists, &c.id) => Some(Pin::new(Shelf::Artist, &c.id)),
            Nav::Artist(ArtistRef::Channel(_)) if has(&self.artists, &self.page.link) => Some(Pin::new(Shelf::Artist, &self.page.link)),
            // (Followed as the artist it was put together with: see `followed_as`.)
            Nav::Artist(ArtistRef::Channel(_)) if self.page.label == "artist" => self.page.kin.iter().find(|m| has(&self.artists, &m.page)).map(|m| Pin::new(Shelf::Artist, &m.page)),
            _ => None,
        }
    }

    /// The open page's radio, when it is a list of songs (an album, a playlist, Liked
    /// Songs, a crate, a YouTube or SoundCloud playlist): the kind of list, and the
    /// radio's card (see `radio::list_card`).
    fn page_radio(&self) -> Option<(Kind, Card)> {
        // (None while none of its songs could start one: see `radio::bare`.)
        if !self.page.tracks.iter().any(crate::radio::usable) {
            return None;
        }
        let id = |id: &str| Card { id: id.to_owned(), ..Default::default() };
        let (kind, c) = match self.nav.as_ref()? {
            Nav::Album(a) => (Kind::Album, id(a)),
            Nav::Playlist(c) => (Kind::Playlist, c.clone()),
            Nav::Liked => (Kind::Liked, liked_card()),
            // (The catalogue's albums open by their link too.)
            Nav::YouTube(url) if self.page.label == "album" => (Kind::Album, id(url)),
            Nav::YouTube(url) if self.page.label == "crate" || (self.page.label == "youtube" && self.page.keepable) => (Kind::YtList, id(url)),
            _ => return None,
        };
        let c = Card { name: self.page.title.clone(), art: self.page.art.clone(), ..c };
        crate::list_radio(kind, &c, None).map(|r| (kind, r))
    }

    fn page_ui(&mut self, ui: &mut Ui) {
        let p = pal();
        let ctx = ui.ctx().clone();
        let mut warm = None;
        // The pointer on the way to the Dig (see `rest_on_dig`).
        let mut rest_dig = false;
        let mut want_rows: Vec<u8> = Vec::new();
        let mut want_covers: Vec<String> = Vec::new();
        // The first crates of the shelf in view on Your crates (see `want_prefill`).
        let storefront = matches!(&self.nav, Some(Nav::YouTube(u)) if u == "crates:");
        let mut shelf_in_view: Option<Vec<String>> = None;
        let mut act = None;
        let needle = self.filter.trim().to_lowercase();
        // (Made again when the list changes, by its `stamp`: by its length alone, a
        // song taken out and another put in left the words of the one that went.)
        if !needle.is_empty() {
            let stamp = crate::arrange::stamp(&self.page.tracks) as usize;
            if lowered_is_stale(&self.lowered, stamp, self.page.tracks.len(), self.visit) {
                let text = self.page.tracks.iter().map(|t| format!("{}\u{1}{}\u{1}{}", t.name, t.artists, t.album).to_lowercase()).collect();
                self.lowered = (stamp, self.visit, text);
            }
        }
        // Songs Spotify hasn't described (yet: they're asked for again) aren't shown.
        let shown: Vec<usize> = (0..self.page.tracks.len()).filter(|&i| !self.page.tracks[i].unloaded() && (needle.is_empty() || self.lowered.2[i].contains(&needle))).collect();
        // Sorted and kept to what the page was left showing (see `arrange`).
        if self.view.0 != self.visit {
            self.view = (self.visit, self.view_key().map(|key| crate::arrange::view(&key)).unwrap_or_default());
        }
        let view = self.view.1;
        let latest = self.history.first().map(|(at, _)| *at);
        let mut shown = self.arranged.of(&self.page.tracks, shown, &view, latest);
        // A search's songs by where they're from: All (every one, SoundCloud's after
        // YouTube's and the records' in the search's own order, so a search only
        // SoundCloud has an answer for doesn't show All as 0), or only YouTube's,
        // SoundCloud's, or the records'.
        // A search is shown by what kind of thing (All, Songs, Artists, Albums,
        // Playlists, Library) and from where (All, Spotify, YouTube, SoundCloud, Local):
        // both start on All for each new search.
        let searching = matches!(self.nav, Some(Nav::Search(_)));
        if !searching || self.search_tab.0 != self.visit {
            self.search_tab = (self.visit, 0, 0);
        }
        let source_tab = |t: &Track| match source_name(t) {
            "YouTube" => 1u8,
            "SoundCloud" => 2,
            _ => 3,
        };
        // How many songs each source filter keeps (All first).
        let mut by_source = [0usize; 5];
        if searching {
            use crate::arrange::Place;
            for &i in &shown {
                let place = Place::of(&self.page.tracks[i].uri);
                for (f, n) in by_source.iter_mut().enumerate().skip(1) {
                    *n += usize::from(crate::search::source_shows(f as u8, place));
                }
            }
            by_source[0] = shown.len();
            // (SoundCloud's after the rest, which arrive seconds sooner.)
            shown = search_tab_shows(shown, 0, view.sort == crate::arrange::Sort::Own, |i| source_tab(&self.page.tracks[i]));
            let src = self.search_tab.2;
            shown.retain(|&i| crate::search::source_shows(src, Place::of(&self.page.tracks[i].uri)));
        }
        // The records come from Spotify when it answers the search, else from the open
        // catalogue (named "Release" on each).
        let records_from = if self.page.tracks.iter().any(|t| source_name(t) == "Spotify") { "Spotify" } else { "Releases" };
        let (playing_uri, is_playing) = match &self.player {
            Some(pl) => {
                let s = pl.state.locked();
                (s.current().map(|t| t.uri.clone()), s.playing || self.demo)
            }
            None => (None, false),
        };
        let is_home = matches!(self.nav, Some(Nav::Home));
        let is_liked = matches!(self.nav, Some(Nav::Liked));
        let artist = match &self.nav {
            Some(Nav::Artist(c)) if !c.channel() => Some(c.id.clone()),
            // A channel put together with an artist's entry is that artist's page.
            Some(Nav::Artist(ArtistRef::Channel(_))) if self.page.label == "artist" => Some(self.page.link.clone()),
            _ => None,
        };
        // A channel's page is laid out as an artist's: it is the page of the artist of
        // the uploads it has.
        // (One put together with an artist's entry is headed and listed as that artist's.)
        let channel = matches!(self.nav, Some(Nav::Artist(ArtistRef::Channel(_)))) && self.page.label != "artist";
        let round = artist.is_some() || channel;
        // An artist's page lists the five best known songs until asked for all ten;
        // playing from it plays them all either way. A channel's lists all its uploads.
        // (One put together from this PC's own songs, known by name alone, lists them all:
        // see `artists::ArtistViewModel`.)
        let top_five = top_five(artist.as_deref(), self.page.here);
        let rows = if top_five && !self.popular_all { &shown[..shown.len().min(5)] } else { &shown[..] };
        // A playlist (or the liked songs) can be played as a mix (see `transitions`): its
        // header has a Mix chip, and while it's on, its seams show between its songs.
        let mix_now = match &self.nav {
            Some(Nav::Playlist(c)) => crate::transitions::list_id(Kind::Playlist, &c.id),
            Some(Nav::Liked) => crate::transitions::list_id(Kind::Liked, ""),
            _ => None,
        }
        .map(|list| {
            let m = crate::transitions::mix(&list);
            (list, m)
        });
        let mix_on = mix_now.clone().filter(|(_, m)| m.enabled);
        // Album pages share one cover, so per-row thumbnails would only repeat it.
        let thumbs = !matches!(self.nav, Some(Nav::Album(_)));

        // For looking further down a page than a window is tall: `--scroll 900`, or
        // `--scroll end` (kept to as the page grows).
        static SCROLL: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
        let down = *SCROLL.get_or_init(|| crate::args::all().skip_while(|a| a != "--scroll").nth(1).and_then(|n| if n == "end" { Some(f32::INFINITY) } else { n.parse().ok() }));
        let area = egui::ScrollArea::vertical().id_salt(("page", self.visit)).auto_shrink([false, false]);
        down.filter(|y| y.is_finite()).map_or(area.clone(), |y| area.vertical_scroll_offset(y)).show(ui, |ui| {
            // (Inside the header's row a layout has no right edge of its own.)
            let page_right = ui.max_rect().right();
            // A channel's banner across the top, as on its own page there: a strip
            // YouTube makes about six times as wide as it is tall (SoundCloud's, about
            // five), its middle shown when the page is wider than that.
            if let Some(banner) = self.page.banner.as_deref().filter(|_| channel) {
                let w = ui.available_width();
                let aspect = if banner.contains("sndcdn.com/") { 4.77 } else { 6.06 };
                let h = (w / aspect).clamp(56.0, 150.0);
                let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                let rect = snap(ui, rect);
                // The part of the picture that fills the strip without stretching it.
                let (across, down) = if aspect * h / w <= 1.0 { (1.0, aspect * h / w) } else { (w / (aspect * h), 1.0) };
                let image = art_image(ui, banner, rect).uv(Rect::from_center_size(pos2(0.5, 0.5), vec2(across, down)));
                image.corner_radius(10.0).paint_at(ui, rect);
                ui.add_space(16.0);
            }
            // Header: cover, caption, title and the play controls.
            ui.horizontal(|ui| {
                if !is_home && (self.page.art.is_some() || !self.page.label.is_empty() && !["search", "dig", "crates"].contains(&self.page.label)) {
                    // An artist is met by their picture: theirs is the largest on any page.
                    let side = if round { 184.0 } else { 132.0 };
                    // A playlist of the library's: its cover is changed by a click.
                    let list = self.page.playlist_id.clone().filter(|_| !self.demo);
                    let (rect, hit) = ui.allocate_exact_size(vec2(side, side), if list.is_some() { Sense::click() } else { Sense::hover() });
                    let kind = if is_liked { Kind::Liked } else if round { Kind::Artist } else { Kind::Album };
                    // A playlist without a cover shows its first song's, once it is listed.
                    let first = || self.page.tracks.iter().find_map(|t| t.art.as_deref());
                    let art = self.page.art.as_deref().or_else(|| if list.is_some() { first() } else { None });
                    match (round, art) {
                        (true, Some(url)) => portrait(ui, rect, url),
                        // (A crate's page has its crate's cover: its songs' covers two by
                        // two, or its sleeve. See `crate_cover`.)
                        (false, _) if self.page.label == "crate" && self.crate_open().is_some() => crate_cover(ui, rect, self.crate_open().expect("a crate"), 4.0),
                        (_, art) => cover(ui, rect, art, if round { side / 2.0 } else { 4.0 }, &self.page.title, kind),
                    }
                    if let Some(id) = list {
                        if hit.hovered() {
                            // A veil and a pencil say the cover can be changed.
                            ui.painter().rect_filled(rect, 4.0, Color32::from_black_alpha(110));
                            icon_at(ui, rect.center() - vec2(0.0, 10.0), "\u{f040}", 22.0, Color32::WHITE);
                            ui.painter().text(rect.center() + vec2(0.0, 16.0), egui::Align2::CENTER_CENTER, "Change cover", FontId::proportional(12.0), Color32::WHITE);
                        }
                        if hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            act = Some(Act::Edit(Edit::Cover(id, true)));
                        }
                    }
                    ui.add_space(if round { 14.0 } else { 6.0 });
                }
                ui.vertical(|ui| {
                    if !is_home {
                        ui.add_space(if self.page.label.is_empty() { 0.0 } else if round { 30.0 } else { 14.0 });
                        ui.label(RichText::new(caption(self.page.label, self.nav.as_ref())).size(12.0).color(p.accent2));
                    }
                    let size = if is_home { 24.0 } else if round { 44.0 } else { 32.0 };
                    let title = RichText::new(&self.page.title).size(size).strong().family(theme::bold());
                    // A playlist made here is renamed where its name is: by a double-click
                    // on it, or the pencil beside it while it's pointed at.
                    match self.page.playlist_id.clone().filter(|id| crate::library::is_own(id)) {
                        Some(id) if self.title_edit.as_ref().is_some_and(|(visit, ..)| *visit == self.visit) => {
                            let Some((_, text, fresh)) = &mut self.title_edit else { unreachable!() };
                            let field = egui::TextEdit::singleline(text).font(FontId::new(size, theme::bold())).desired_width(ui.available_width().min(560.0)).margin(vec2(0.0, 0.0)).show(ui);
                            let edit = &field.response;
                            if std::mem::take(fresh) {
                                // Taken in whole, so typing replaces it.
                                let mut state = field.state.clone();
                                state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::select_all(&field.galley)));
                                state.store(ui.ctx(), edit.id);
                                edit.request_focus();
                            } else if edit.lost_focus() {
                                // Enter keeps the new name (an empty one isn't taken: it stays
                                // open for one); Escape or a click elsewhere leaves it as it was.
                                let name = text.trim().to_owned();
                                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                                if enter && name.is_empty() {
                                    edit.request_focus();
                                } else {
                                    if enter && name != self.page.title {
                                        act = Some(Act::Edit(Edit::Rename(id, name)));
                                    }
                                    self.title_edit = None;
                                }
                            }
                        }
                        Some(_) => {
                            let mut start = false;
                            ui.horizontal(|ui| {
                                // (Room is kept for the pencil, so a long name doesn't hide it.)
                                let name = ui.scope(|ui| {
                                    ui.set_max_width(ui.available_width() - 34.0);
                                    ui.add(Label::new(title).truncate().selectable(false).sense(Sense::click()))
                                }).inner;
                                let pencil = Rect::from_center_size(pos2(name.rect.right() + 18.0, name.rect.center().y), vec2(26.0, 26.0));
                                if ui.rect_contains_pointer(name.rect.union(pencil)) {
                                    start |= ctl_at(ui, pencil, "rename-title", "\u{f040}", 14.0, p.dim, "Rename").clicked();
                                }
                                start |= name.double_clicked();
                            });
                            if start {
                                self.title_edit = Some((self.visit, self.page.title.clone(), true));
                            }
                        }
                        None => drop(ui.add(Label::new(title).truncate())),
                    }
                    // One of Spotify's renamed or given a cover here: what it is on Spotify,
                    // which leads there.
                    let spotify = self.page.playlist_id.as_deref().filter(|id| !crate::library::is_own(id)).and_then(|id| self.spotify_lists.iter().find(|c| c.id == id));
                    if let Some(c) = spotify.filter(|c| c.name != self.page.title || crate::library::has_cover(&c.id)) {
                        let line = RichText::new(format!("On Spotify: {}", c.name)).size(12.0).color(p.dim);
                        let link = ui.add(Label::new(line).truncate().sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                        if link.on_hover_text("Its name and cover here are noobify's own: Spotify's playlist is as it was. Opens it on Spotify").clicked() {
                            act = Some(Act::Link(format!("https://open.spotify.com/playlist/{}", c.id)));
                        }
                    }
                    if !self.page.sub.is_empty() {
                        match album_by(&self.page) {
                            Some(by) => {
                                if let Some(nav) = linked_line(ui, &by, p.dim) {
                                    act = Some(Act::Open(nav));
                                }
                            }
                            None => match radio_line(&self.nav, &self.page.sub) {
                                // A radio says what it is of, and that is the way there.
                                Some(line) => {
                                    if let Some(nav) = linked_line(ui, &line, p.dim) {
                                        act = Some(Act::Open(nav));
                                    }
                                }
                                None => {
                                    ui.label(RichText::new(&self.page.sub).color(p.dim));
                                }
                            },
                        }
                    }
                    // A shared list plays as its sharer's mix: said, not changed here.
                    if let Some(mix) = &self.page.shared_mix {
                        ui.label(RichText::new(mix.summary()).size(12.0).color(p.dim)).on_hover_text("Plays as its sharer mixed it, each song handing over to the next. Save it to keep the mix as your own playlist's");
                    }
                    if self.page.label == "crates" || self.page.label == "dig" {
                        // Digging through them, or the crates themselves four ways.
                        ui.add_space(10.0);
                        let here = match &self.nav {
                            Some(Nav::YouTube(u)) => u.clone(),
                            _ => String::new(),
                        };
                        let (to, to_dig) = dig_tabs(ui, &here, page_right);
                        if let Some(to) = to {
                            act = Some(Act::Open(Nav::YouTube(to.into())));
                        }
                        rest_dig |= to_dig && here != "crates:dig";
                        if self.page.label == "dig" {
                            // The filters under the tabs, folded into a line until asked for.
                            if let Some(filter) = filter_drawer(ui, page_right, &mut self.dig_filters_open) {
                                config::update(|c| c.dig = filter);
                                act = Some(Act::Open(Nav::YouTube("crates:dig".into())));
                            }
                        }
                    } else if self.page.label == "crate" {
                        // Back to every crate, and this one's heart: saved while listening in it.
                        let name = match &self.nav {
                            Some(Nav::YouTube(u)) => u.strip_prefix("crate:").map(str::to_owned),
                            _ => None,
                        };
                        // (Wrapped: beside the cover in a narrow window the three do not
                        // fit on a line, and the last was cut at the page's edge.)
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(14.0, 4.0);
                            if ui.link(RichText::new("All crates").size(12.0)).clicked() {
                                act = Some(Act::Open(Nav::YouTube("crates:".into())));
                            }
                            if let Some(name) = name {
                                let saved = crate::dig::is_liked_crate(&name);
                                let (glyph, words, ink) = if saved { (crate::songs::HEART, "Saved", p.accent) } else { (crate::songs::HEART_OUTLINE, "Save crate", p.dim) };
                                let text = egui::text::LayoutJob::simple_singleline(format!("{glyph}  {words}"), FontId::proportional(12.5), ink);
                                let hint = if saved { "In your saved crates: click to take it out" } else { "Keeps it at the top of Your crates" };
                                // Another cut of the crate: other songs, from another corner of it.
                                let cuts = egui::text::LayoutJob::simple_singleline("\u{f021}  Fresh cuts".to_owned(), FontId::proportional(12.5), p.dim);
                                if !self.loading && ui.add(Label::new(cuts).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::dig::FRESH_CUTS_HINT).clicked() {
                                    crate::dig::fresh_cut(&name);
                                    act = self.nav.clone().map(Act::Reload);
                                }
                                if ui.add(Label::new(text).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                                    act = Some(Act::LikeCrate(name, !saved));
                                }
                            }
                        });
                    }
                    // Liked Songs and Spotify's playlists: ask Spotify now for what
                    // changed, instead of when it's next due.
                    let spotify_list = match &self.nav {
                        Some(Nav::Liked) => self.api.as_ref().is_some_and(|a| a.connected()),
                        Some(Nav::Playlist(c)) => !crate::library::is_own(&c.id),
                        _ => false,
                    };
                    // (What plays, keeps or shares its songs needs some: an empty
                    // playlist has the rest, its menu and the check for changes.)
                    let has_songs = !self.page.tracks.is_empty();
                    // (And what the page has of its own whatever it lists: an artist or a
                    // channel to follow, with their radio and their menu, a list from a
                    // link to keep, once it has loaded, and a pin.)
                    let of_its_own = followable(self.nav.as_ref(), &self.page).is_some() || (self.page.keepable && !self.loading) || self.page_pin().is_some() || !self.page.kin.is_empty();
                    if actions_row_shows(self.page.tracks.len(), self.page.playlist_id.is_some(), spotify_list && !self.loading, of_its_own) {
                        ui.add_space(6.0);
                        // The buttons wrap onto a second row rather than run past the
                        // page's edge (which widened the page, and pushed the list's
                        // last columns off it); see `actions_row`.
                        actions_row(ui, page_right, if has_songs { 38.0 } else { 28.0 }, |ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            if has_songs && play_button(ui, "Play") {
                                act = Some(Act::Play(shown.first().copied().unwrap_or(0)));
                            }
                            if has_songs && icon_button(ui, icons().shuffle, 17.0, p.dim, "Shuffle play") {
                                act = Some(Act::Shuffle);
                            }
                            // (Not on a search's All tab, which lists none of its songs in
                            // full: there is no list there to keep on this PC, nor to sort.)
                            let search_all = search_all_tab(searching, self.search_tab.1);
                            if has_songs && !search_all && self.download_button(ui) {
                                act = Some(Act::Download);
                            }
                            if let Some((list, m)) = mix_now.as_ref().filter(|_| has_songs) {
                                let words = if m.custom() { "Mix \u{2022}" } else { "Mix" };
                                let hint = if m.enabled { "Playing as a mix: each song hands over to the next as its seam says. Click to play it as usual" } else { "Play this list as a mix: choose how each song hands over to the next" };
                                if chip_response(ui, words, m.enabled).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                                    crate::transitions::set_enabled(list, !m.enabled);
                                }
                            }
                            let n = self.page.tracks.len();
                            // A YouTube channel or SoundCloud profile is followed as an artist
                            // is, by its own link (once its page has said it), whoever put
                            // its uploads up.
                            let followable = followable(self.nav.as_ref(), &self.page);
                            if let Some(own) = &followable {
                                let (id, sub) = &followed_as(own, &self.page);
                                // The artist as the page has them, picture and all, is what
                                // the library keeps and what the station is named for.
                                let me = Card { id: id.clone(), name: self.page.title.clone(), sub: (*sub).into(), art: self.page.art.clone(), date: String::new(), by: Vec::new(), added: 0, explicit: false };
                                // (An artist of several accounts is followed when any of them is.)
                                // (And one followed by the link its page was opened by.)
                                let opened_by = match &self.nav {
                                    Some(Nav::Artist(ArtistRef::Channel(c))) if c.id.starts_with("https://") => Some(c.id.clone()),
                                    _ => None,
                                };
                                let pages: Vec<String> = [id.clone(), own.0.clone()].into_iter().chain(opened_by).chain(self.page.kin.iter().map(|m| m.page.clone())).collect();
                                let following = crate::kinship::followed(&pages, &self.artists);
                                if chip(ui, if following { "Following" } else { "Follow" }, following) {
                                    // (Stopping is about the one that is followed.)
                                    let followed = self.artists.iter().find(|a| following && pages.contains(&a.id)).cloned();
                                    act = Some(Act::Follow(followed.unwrap_or_else(|| me.clone()), !following));
                                }
                                // (Offline it is greyed, saying why, as a song's radio is.)
                                if net_chip(ui, "Artist radio").clicked() {
                                    act = Some(Act::Open(Nav::Radio(crate::artist_radio(id, &me.name, me.art))));
                                }
                            }
                            // An artist is shared by their own link where they are (Spotify's
                            // page of them, a channel's or a profile's own): one known only
                            // here has none (see `artists::link`).
                            if let Some(link) = self.nav.as_ref().and_then(|nav| artist_link(nav, &self.page.link)) {
                                if chip_response(ui, "Share", false).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Copies a link to this artist's page").clicked() {
                                    act = Some(Act::CopyLink(link, self.page.title.clone()));
                                }
                            }
                            // An album is saved to the library in one click, and taken out
                            // by the next: kept here, with or without Spotify.
                            if let Some(album) = &self.page.album {
                                let saved = album_saved(&self.albums, &album.id);
                                let hint = if saved { "In your library: click to take it out" } else { "Keeps this album in your library, under Albums" };
                                if chip_response(ui, if saved { "Saved" } else { "Save" }, saved).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                                    act = Some(Act::SaveAlbum(album.clone(), !saved));
                                }
                            }
                            // A playlist opened from a link (Spotify's, YouTube's, SoundCloud's)
                            // can be kept whole in one click, as a playlist of your own.
                            // (Known as saved by what it is, the link it opens by, not by
                            // its name: another playlist called the same is not it. And
                            // not while its songs are still coming in, as Share: it would
                            // be saved with only those here so far.)
                            if let Some(source) = crate::kept_source(self.nav.as_ref()).filter(|_| self.page.keepable) {
                                let name = self.page.title.trim().to_owned();
                                let kept = crate::library::kept_as(&source).is_some();
                                let (words, ready, hint) = save_whole(kept, self.loading);
                                // (Saved, it is lit and says so, as it did; waiting, greyed.)
                                if chip_enabled(ui, words, kept, kept || ready).on_hover_text(hint).on_disabled_hover_text(hint).clicked() && ready {
                                    act = Some(Act::Edit(Edit::Keep(crate::Kept { name, songs: self.page.tracks.clone(), mix: self.page.shared_mix.clone(), art: self.page.art.clone(), source })));
                                    // A party's mix: its recap says it's saved, as it did
                                    // when saved from there.
                                    if let Some(Nav::YouTube(link)) = &self.nav
                                        && let Some(id) = crate::recap::mix_id(link)
                                    {
                                        crate::party_log::saved(id);
                                    }
                                }
                            }
                            // A list of songs, shared as a link (none of your own files in it).
                            if has_songs && !self.loading && shares_as_list(self.nav.as_ref(), &self.page.label, self.page.keepable) {
                                // (Its id is the page visit's own: a popover left open on
                                // another page is never this one's.)
                                let visit = self.visit;
                                // (Its id's scope takes the rest of the row, and can't
                                // wrap by itself: it starts the next row if it must.)
                                if ui.available_size_before_wrap().x < chip_w(ui, "Share") {
                                    ui.end_row();
                                }
                                let share = ui.push_id(share_button_salt(visit), |ui| chip_response(ui, "Share", false)).inner.on_hover_cursor(egui::CursorIcon::PointingHand);
                                if share.clicked() {
                                    let list = crate::share::list_share(self.page.title.trim_matches('"'), &self.page.tracks, self.share_mix().as_ref());
                                    // (Sharing or deleting this one still: left to finish, as it was.)
                                    if !share_shown(self.share_seen.as_ref(), visit).is_some_and(|s| s.key == list.key && s.busy) {
                                        let link = crate::share::active(&list.key, crate::now_secs());
                                        self.share_seen = Some(crate::ShareSeen { key: list.key, kept: list.kept, skipped: list.skipped, link, busy: false, copied_at: None, visit });
                                    }
                                }
                                if let Some(seen) = share_shown(self.share_seen.as_ref(), visit) {
                                    right_popover(&share).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                                        if let Some(pick) = share_popover(ui, seen, &mut self.share_expiry) {
                                            act = Some(pick);
                                        }
                                    });
                                }
                                let page_title = self.page.title.trim_matches('"').trim();
                                let page_key = crate::export_page_key(self.nav.as_ref(), page_title);
                                if !self.export_picking
                                    && self.export_job.is_none()
                                    && let Some(pending) = self.pending_export.as_ref().filter(|p| p.matches(&page_key, page_title))
                                {
                                    let track_len = self.page.tracks.len();
                                    let cached = self.pending_export_seen.as_ref().and_then(|(v, n, dir, fmt, ok, ex)| {
                                        (*v == visit && *n == track_len && *dir == pending.target_dir && *fmt == pending.format).then_some((*ok, *ex))
                                    });
                                    let (dir_exists, existing) = match cached {
                                        Some(res) => res,
                                        None => {
                                            let in_flight = self.pending_export_checking.as_ref().is_some_and(|(v, n, dir, fmt)| {
                                                *v == visit && *n == track_len && *dir == pending.target_dir && *fmt == pending.format
                                            });
                                            if !in_flight {
                                                let target_dir = pending.target_dir.clone();
                                                let format = pending.format;
                                                self.pending_export_checking = Some((visit, track_len, target_dir.clone(), format));
                                                let tracks = self.page.tracks.clone();
                                                let tx = self.tx.clone();
                                                let wake = ui.ctx().clone();
                                                crate::pool::spawn(move || {
                                                    let dir_exists = target_dir.is_dir();
                                                    let existing = if dir_exists { crate::export::count_existing_tracks(&target_dir, &tracks, format) } else { 0 };
                                                    let _ = tx.send(crate::Msg::PendingExportCount {
                                                        visit,
                                                        tracks_len: track_len,
                                                        target_dir,
                                                        format,
                                                        dir_exists,
                                                        existing,
                                                    });
                                                    wake.request_repaint();
                                                });
                                            }
                                            (false, 0)
                                        }
                                    };
                                    if dir_exists {
                                        let tip = if existing > 0 {
                                            format!(
                                                "Resume exporting to {} ({}) \u{2014} {} of {} already exported and will be skipped",
                                                pending.target_dir.display(),
                                                pending.format.label(),
                                                existing,
                                                track_len
                                            )
                                        } else {
                                            format!("Resume exporting to {} ({}) \u{2014} existing files will be skipped", pending.target_dir.display(), pending.format.label())
                                        };
                                        // (What it says on hover, for an e2e test; and its click.)
                                        #[cfg(feature = "e2e")]
                                        {
                                            crate::e2e::shown("continue", &tip);
                                            if crate::e2e::asked("continue").is_some() {
                                                act = Some(Act::ContinueExport);
                                            }
                                        }
                                        let resume_btn = chip_response(ui, "Continue export", true).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
                                        if resume_btn.clicked() {
                                            act = Some(Act::ContinueExport);
                                        }
                                    } else {
                                        #[cfg(feature = "e2e")]
                                        crate::e2e::shown("continue", "");
                                    }
                                } else {
                                    #[cfg(feature = "e2e")]
                                    crate::e2e::shown("continue", "");
                                }
                                let export_btn = chip_response(ui, "Export folder", false)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text("Export this playlist to a portable folder with audio files, playlist.m3u8, and noobify-playlist.json");
                                if export_btn.clicked() {
                                    act = Some(Act::ExportFolder);
                                }
                            }
                            if has_songs && self.page.playlist_id.is_none() {
                                // Any list of songs (an album, a mix, a YouTube playlist, search
                                // results) can be kept whole as a playlist of your own.
                                // (One with none, empty Liked Songs say, has none to keep.)
                                let all = &self.page.tracks;
                                let name = self.page.title.trim_matches('"').to_owned();
                                // Add to playlist, as a song's menu has it, for all of them.
                                let (at, plus) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                                paint_ctl(ui, snap(ui, at), &plus, crate::songs::SongAction::AddToPlaylist.icon(), 16.0, p.dim);
                                let plus = hover(plus, "Save all of these to a playlist");
                                playlist_picker(&plus).show(|ui| {
                                    ui.label(RichText::new(format!("Save all {n} to a playlist")).color(p.dim));
                                    if let Some(pick) = playlist_choices(ui, &self.playlists, &name, || all.clone()) {
                                        // (A new playlist of a shared list's songs plays by
                                        // its mix too; one already kept keeps its own.)
                                        act = Some(match pick {
                                            Act::Ask(d) => Act::Ask(NameDialog { mix: self.page.shared_mix.clone(), ..d }),
                                            pick => pick,
                                        });
                                    }
                                });
                            }
                            // What's in the library can be pinned from its page as well.
                            let pin = self.page_pin();
                            let list = self.page.playlist_id.clone();
                            // Any list of songs has its radio, first in its menu.
                            let radio = self.page_radio();
                            // An artist's accounts (kin ids), the page's own first, and those
                            // said not to be them: what "Not the same artist" is about.
                            let kin_ids: Vec<String> = followable.iter().map(|(id, _)| crate::kinship::kin_id(id)).chain(self.page.kin.iter().map(|m| m.id.clone())).collect();
                            let apart = if kin_ids.is_empty() { Vec::new() } else { crate::kinship::apart_from(&kin_ids) };
                            let kin_menu = !self.page.kin.is_empty() || !apart.is_empty();
                            if list.is_some() || pin.is_some() || radio.is_some() || kin_menu {
                                let more = round_more(ui, "page-more", "More: radio, rename, cover, pin");
                                // Its lines are its row's in the library, by the same
                                // words and in the same order (see `cards::page_menu`).
                                use crate::cards::CardAction as Do;
                                let kind = match (&list, &radio, &pin) {
                                    (Some(_), _, _) => Kind::Playlist,
                                    (None, Some((kind, _)), _) => *kind,
                                    (None, None, Some(pin)) => match pin.kind {
                                        Shelf::Album => Kind::Album,
                                        Shelf::Artist => Kind::Artist,
                                        Shelf::Playlist => Kind::YtList,
                                    },
                                    (None, None, None) => Kind::Artist,
                                };
                                let pinned = pin.as_ref().map(|pin| crate::pinned::all().contains(pin));
                                let place = crate::cards::Place { own: list.as_deref().is_some_and(crate::library::is_own), pinned, bare: radio.is_none(), list: list.is_some() };
                                let lines = crate::cards::page_menu(kind, &place, list.is_some());
                                egui::Popup::menu(&more).gap(6.0).frame(popover_frame()).show(|ui| {
                                    for (i, a) in lines.iter().enumerate() {
                                        // (Its radio set apart from the rest, as it was.)
                                        if i > 0 && matches!(lines[i - 1], Do::Radio(_)) {
                                            ui.separator();
                                        }
                                        if let Some(a) = crate::cards::pick(ui, std::slice::from_ref(a)) {
                                            match (a, &list, &pin) {
                                                (Do::Radio(_), _, _) => {
                                                    if let Some((_, card)) = &radio {
                                                        // Found around the songs as the page has them, once
                                                        // all are in: else fetched whole as it opens.
                                                        if !self.loading {
                                                            crate::radio::keep_list(card, self.page.tracks.clone());
                                                        }
                                                        act = Some(Act::Open(Nav::Radio(card.clone())));
                                                    }
                                                }
                                                // (The page's own songs, as it has them.)
                                                (Do::AddToQueue | Do::PlayNext, _, _) => act = Some(Act::QueueSongs(self.page.tracks.clone(), a == Do::PlayNext, self.page.title.clone())),
                                                (Do::Rename, Some(id), _) => act = Some(Act::Ask(NameDialog { heading: "Rename playlist", text: self.page.title.clone(), rename: Some(id.clone()), with: Vec::new(), mix: None, just_opened: true })),
                                                (Do::ChangeCover, Some(id), _) => act = Some(Act::Edit(Edit::Cover(id.clone(), true))),
                                                (Do::Pin | Do::Unpin, _, Some(pin)) => crate::pinned::set(pin, a == Do::Pin),
                                                (Do::Delete | Do::RemoveFromLibrary | Do::Unfollow, Some(id), _) => act = Some(Act::Edit(Edit::Delete(id.clone()))),
                                                _ => {}
                                            }
                                        }
                                        // After its cover, what only its page offers: one
                                        // of its own songs' covers (kept as a copy, so it
                                        // stays when the song is taken out), or the cover
                                        // it had.
                                        if let (Do::ChangeCover, Some(id)) = (a, &list) {
                                            if crate::library::is_own(id) && has_songs {
                                                if let Some(Some(t)) = ui.menu_button("Use a song's cover\u{2026}", |ui| song_cover_choices(ui, &self.page.tracks)).inner {
                                                    act = Some(Act::Edit(Edit::SongCover(id.clone(), t)));
                                                }
                                            }
                                            if crate::library::has_cover(id) && ui.button(if crate::library::is_own(id) { "Use the first song's cover" } else { "Use Spotify's cover" }).clicked() {
                                                act = Some(Act::Edit(Edit::Cover(id.clone(), false)));
                                                ui.close();
                                            }
                                        }
                                    }
                                    if kin_menu {
                                        if pin.is_some() || radio.is_some() {
                                            ui.separator();
                                        }
                                        if let Some(pick) = kin_items(ui, &self.page.kin, &kin_ids, &apart) {
                                            act = Some(pick);
                                        }
                                    }
                                });
                            }
                            // On the right, about the list itself: finding a song in it,
                            // and how many there are with the check for changes beside
                            // the count it changes. (What can be done with the list is
                            // on the left, the most used first.)
                            let counted = if view.only.any() { format!("{} of {n} songs", shown.len()) } else { format!("{n} song{}", if n == 1 { "" } else { "s" }) };
                            // With how long the whole list plays for, after the count
                            // ("60 songs, 3 hr 12 min"), where there is room for both.
                            let timed = length_said(&self.page.tracks).filter(|_| !view.only.any()).map(|length| format!("{counted}, {length}"));
                            let said_w = |ui: &Ui, words: &str| ui.painter().layout_no_wrap(words.to_owned(), egui::TextStyle::Body.resolve(ui.style()), p.dim).size().x + 4.0;
                            let counted_w = if artist.is_none() { said_w(ui, timed.as_deref().unwrap_or(&counted)) } else { 0.0 };
                            // (Beside the buttons where all of it fits there, else on
                            // a row of its own under them: see `list_tools`.)
                            list_tools(ui, list_tools_w(n, spotify_list, counted_w), |ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                // Only what fits in the room it has: the filter narrows,
                                // then the sort and the filter's chips, the check and the
                                // count go, never over the buttons.
                                // (The sort's words, then the filter's icon. Short of room
                                // for the words beside the filter box, the sort is an icon.)
                                let room = ui.available_width();
                                let words = room >= sort_control_w(ui, &view, true) + 10.0 + 24.0 + 10.0 + if n > 15 { 150.0 } else { 0.0 };
                                let sort_w = sort_control_w(ui, &view, words) + 10.0 + 24.0;
                                let sorts = n > 1 && !search_all && room >= sort_w;
                                // (The filter box is no use narrower than its word.)
                                let filter_w = (room - if sorts { sort_w + 10.0 } else { 0.0 }).min(200.0);
                                if n > 15 && filter_w >= 150.0 {
                                    search_field(ui, &mut self.filter, "Filter", filter_w);
                                }
                                if sorts {
                                    if let Some(v) = sort_control(ui, &view, words) {
                                        act = Some(Act::Arrange(v));
                                    }
                                    let on = self.chips_open || view.only.any();
                                    let hint = if on { "Hide the filters" } else { "Filter by where songs are from, downloaded, music video, not played yet" };
                                    if icon_button(ui, "\u{f0b0}", 13.0, if view.only.any() { p.accent } else { p.dim }, hint) {
                                        self.chips_open = !on;
                                        if view.only.any() {
                                            // (Hidden, they no longer keep the list to anything.)
                                            act = Some(Act::Arrange(crate::arrange::View { only: Default::default(), ..view }));
                                        }
                                    }
                                }
                                if spotify_list && ui.available_width() >= 30.0 && icon_button(ui, "\u{f021}", 13.0, p.dim, "Check Spotify for changes") {
                                    match &self.nav {
                                        Some(Nav::Liked) => crate::shelf::forget_liked(),
                                        Some(Nav::Playlist(c)) => crate::lists::refresh(&c.id),
                                        _ => {}
                                    }
                                    act = self.nav.clone().map(Act::Reload);
                                }
                                // (With the length only where both fit in what is left of
                                // the row, else the count alone, else neither: never wider.)
                                let room = ui.available_width();
                                let words = counted_words(&counted, timed.as_deref(), room, |words| said_w(ui, words));
                                // (None counted while they are still on their way.)
                                if let Some(words) = words.filter(|_| artist.is_none() && (has_songs || !self.loading)) {
                                    ui.label(RichText::new(words).color(p.dim));
                                }
                            });
                        });
                    }
                });
            });
            // A channel whose uploads couldn't be listed says so as an empty or limited
            // page does, not as an error.
            let channel_trouble = match (&self.nav, &self.page_error) {
                (Some(Nav::Artist(ArtistRef::Channel(c))), Some(e)) => {
                    if channel_unlisted(ui, e, &c.id) {
                        act = self.nav.clone().map(Act::Reload);
                    }
                    true
                }
                _ => false,
            };
            if let Some(e) = self.page_error.as_ref().filter(|_| !channel_trouble).or(self.notice.as_ref()) {
                // Said for people: what happened, what to do, and the raw error behind
                // "Details" for a bug report.
                let service = match &self.nav {
                    Some(Nav::YouTube(url)) if crate::youtube::is_sound_link(url) => "SoundCloud",
                    Some(Nav::YouTube(_)) => "YouTube",
                    Some(Nav::Search(_)) => "the internet",
                    _ => "Spotify",
                };
                let said = crate::said::said(e, service);
                ui.add_space(4.0);
                ui.label(RichText::new(&said.headline).size(14.0).strong().color(theme::danger()));
                if !said.advice.is_empty() {
                    ui.label(RichText::new(&said.advice).size(12.5).color(p.dim));
                }
                ui.horizontal_wrapped(|ui| {
                    if let Some(raw) = &said.detail {
                        let details = ui.add(Label::new(RichText::new("Details").size(11.5).color(p.dim).underline()).sense(Sense::click()));
                        if details.on_hover_text(format!("{raw}\n\nClick to copy, for a bug report.")).clicked() {
                            ui.ctx().copy_text(raw.clone());
                        }
                        // A failure (one with a raw error behind it) can be reported.
                        if report_link(ui) {
                            act = Some(Act::Report(e.clone()));
                        }
                    }
                    // A playlist that is gone can only be taken off the list; any other
                    // page that failed to load can be asked for again.
                    match &self.nav {
                        Some(Nav::Playlist(c)) if self.page_error.as_deref() == Some(crate::PLAYLIST_GONE) => {
                            if ui.link(crate::cards::CardAction::RemoveFromLibrary.label()).on_hover_text("Takes it out of noobify only. It can be brought back from Settings.").clicked() {
                                act = Some(Act::Remove(c.clone()));
                            }
                        }
                        _ => {
                            if self.page_error.is_some() && !channel_trouble && ui.link("Try again").clicked() {
                                act = self.nav.clone().map(Act::Reload);
                            }
                        }
                    }
                });
            }
            // A list with nothing in it says how something gets there.
            if self.page.tracks.is_empty() && !self.loading && self.page_error.is_none() {
                let empty = match (self.page.label, &self.nav) {
                    (_, Some(Nav::Liked)) => Some("Nothing liked yet. The heart beside a song puts it here."),
                    // (Not while the music folders are being read into it.)
                    ("playlist", _) if crate::folders::status().busy && self.page.playlist_id.as_deref().is_some_and(crate::folders::fills) => None,
                    ("playlist", _) => Some("This playlist is empty. Add songs from their menu (right-click or ⋯), or all of an album or a search at once from its Add to playlist button."),
                    _ => None,
                };
                if let Some(empty) = empty {
                    ui.label(RichText::new(empty).color(p.dim));
                }
                // A dig or a crate that brought nothing up says why, and can be drawn again.
                // (Not a crate whose songs wait to be checked: that is said under it.)
                let waiting = self.page.label == "crate" && self.crate_open().is_some_and(|cr| crate::dig::crate_waits(cr).songs > 0);
                if let Some((said, why, again)) = crate::dig::nothing_dug(self.page.label, config::load().dig.mode, crate::net::up()).filter(|_| !waiting) {
                    ui.add_space(14.0);
                    ui.label(RichText::new(said).size(15.0));
                    ui.label(RichText::new(why).color(p.dim));
                    if let Some(again) = again {
                        ui.add_space(6.0);
                        if ui.button(again).clicked() {
                            act = self.nav.clone().map(Act::Reload);
                        }
                    }
                }
            }
            // A radio is the song itself until the rest is found, which takes a few
            // seconds; and one that found nothing says so, never just its header.
            if self.page.label == "radio" && self.page.tracks.len() <= 1 && self.page_error.is_none() {
                ui.add_space(14.0);
                if self.loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Finding songs like this…").size(15.0));
                    });
                    ui.label(RichText::new("Similar songs and artists, from everywhere noobify finds music. They appear here in a few seconds.").color(p.dim));
                } else if let Some((said, advice)) = self.page.note.split_once('\n') {
                    // A list's radio with nothing to start from: why (see `radio::Bare`),
                    // and a way to look again only when more of it is on the way.
                    ui.label(RichText::new(said).size(15.0));
                    ui.label(RichText::new(advice).color(p.dim));
                    if advice == crate::radio::Bare::Coming.words("").1 {
                        ui.add_space(6.0);
                        if ui.button("Try again").clicked() {
                            act = self.nav.clone().map(Act::Reload);
                        }
                    }
                } else {
                    ui.label(RichText::new("No songs like this came up.").size(15.0));
                    ui.label(RichText::new("Nowhere answered with any just now, or the song is not known there. Try again in a moment.").color(p.dim));
                    ui.add_space(6.0);
                    if ui.button("Try again").clicked() {
                        act = self.nav.clone().map(Act::Reload);
                    }
                }
            }
            // A dig takes a few seconds to bring its first songs up: say so, where they
            // will be, so the page is not just its filters meanwhile.
            if self.page.label == "dig" && self.page.tracks.is_empty() && self.loading && self.page_error.is_none() {
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Pulling records out of the crates…").size(15.0));
                });
                ui.label(RichText::new("The songs appear here in a few seconds, with Play at the top. It keeps adding more as you listen.").color(p.dim));
            }
            // Any other page still loading with nothing to show yet says so, where its
            // songs and rows will be: no page is an empty window while it loads.
            if let Some(line) = crate::loading_line(self.nav.as_ref(), &self.page, self.loading, self.page_error.is_some()) {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(line).color(p.dim));
                });
            }
            // A playlist (Liked Songs most of all) arrives a batch at a time: say that more
            // is on the way, and how many are in so far, so a short list is not taken
            // for the whole of it. (Not while the last copy is shown and a new one is read
            // behind it: that one is whole.)
            if self.page.label == "playlist" && self.loading && self.fresh.is_none() && self.page_error.is_none() {
                let (n, total) = (self.page.tracks.len(), self.page.total);
                let what = match (&self.nav, n) {
                    (Some(Nav::Liked), 0) => "Getting your liked songs from Spotify…".to_owned(),
                    (Some(Nav::Liked), n) if total > n => format!("{} of {} liked songs. Getting the rest from Spotify…", count(n), count(total)),
                    (Some(Nav::Liked), n) => format!("{} liked songs so far. Getting the rest from Spotify…", count(n)),
                    (_, 0) => "Getting this playlist's songs…".to_owned(),
                    (_, n) if total > n => format!("{} of {} songs. Getting the rest…", count(n), count(total)),
                    (_, n) => format!("{} songs so far. Getting the rest…", count(n)),
                };
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(what).color(p.dim));
                });
                if total > n && n > 0 {
                    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width().min(320.0), 3.0), Sense::hover());
                    ui.painter().rect_filled(bar, 1.5, p.hover);
                    let done = Rect::from_min_size(bar.min, vec2(bar.width() * n as f32 / total as f32, bar.height()));
                    ui.painter().rect_filled(done, 1.5, p.accent);
                }
                if matches!(self.nav, Some(Nav::Liked)) {
                    ui.label(RichText::new("A few thousand songs can take a minute the first time. After that they open straight away.").size(12.0).color(p.dim));
                }
            } else if self.page.label == "playlist" && self.loading && self.fresh.is_some() && self.page_error.is_none() {
                // The last copy is up while Spotify is asked again: say so, quietly.
                let what = if matches!(self.nav, Some(Nav::Liked)) { "Checking Spotify for new liked songs…" } else { "Checking Spotify for changes to this playlist…" };
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(what).size(12.0).color(p.dim));
                });
            }
            // "Local files" while the music folders are read: how far along.
            let reading = crate::folders::status();
            if reading.busy && reading.to_read > 0 && self.page.playlist_id.as_deref().is_some_and(crate::folders::fills) {
                ui.add_space(6.0);
                let width = ui.available_width().min(320.0);
                ui.horizontal(|ui| {
                    ui.set_width(width);
                    ui.label(RichText::new("Reading tags").size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("{} / {}", count(reading.read), count(reading.to_read))).size(11.5).monospace().color(p.dim));
                    });
                });
                let (bar, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
                ui.painter().rect_filled(bar, 2.0, p.hover);
                let done = Rect::from_min_size(bar.min, vec2(bar.width() * reading.read as f32 / reading.to_read as f32, bar.height()));
                ui.painter().rect_filled(done, 2.0, p.accent2);
            }
            if self.page.label == "playlist" {
                // What the list shows differently from Spotify, and songs Spotify would
                // not describe (greyed out below), with a way to ask again.
                if !self.page.note.is_empty() {
                    ui.add_space(4.0);
                    ui.label(RichText::new(&self.page.note).size(12.0).color(p.dim));
                }
                let gaps = self.page.tracks.iter().filter(|t| t.unloaded()).count();
                if gaps > 0 && !self.loading {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        let words = if gaps == 1 { "1 song hasn't come from Spotify yet. It's asked for again in a moment, and shows up when it comes.".to_owned() } else { format!("{} songs haven't come from Spotify yet. They're asked for again in a moment, and show up as they come.", count(gaps)) };
                        ui.label(RichText::new(words).size(12.0).color(p.dim));
                        if ui.link(RichText::new("Try again").size(12.0)).clicked() {
                            act = self.nav.clone().map(Act::Reload);
                        }
                    });
                }
            }
            ui.add_space(10.0);

            if !self.page.tiles.is_empty() && !searching {
                if let Some(a) = quick_tiles(ui, &self.page.tiles, false, &|kind, c| self.radio_bare(kind, c)) {
                    act = Some(a);
                }
                ui.add_space(22.0);
            }
            if searching {
                if let Some(a) = self.search_head(ui, &shown, &by_source, records_from, playing_uri.as_deref()) {
                    act = Some(a);
                }
            }
            // The filter's chips, under the header while asked for (and while one is on).
            if (self.chips_open || view.only.any()) && !self.page.tracks.is_empty() {
                if let Some(only) = list_chips(ui, &self.page.tracks, &view.only) {
                    act = Some(Act::Arrange(crate::arrange::View { only, ..view }));
                }
                ui.add_space(10.0);
                if shown.is_empty() && view.only.any() {
                    ui.label(RichText::new("No songs here match these filters.").color(p.dim));
                    ui.add_space(12.0);
                }
            }
            if let Some((list, m)) = mix_on.as_ref().filter(|_| !self.page.tracks.is_empty()) {
                mix_bar(ui, list, m);
                ui.add_space(8.0);
            }
            // (A search lists its songs in full only on its Songs tab.)
            if !shown.is_empty() && (!searching || self.search_tab.1 == 1) {
                if round {
                    ui.label(RichText::new(if channel { "Latest uploads" } else if top_five { "Popular" } else { concat!("On ", crate::os::this_pc!()) }).size(19.0).strong().family(theme::bold()));
                    ui.add_space(6.0);
                }
                // A playlist made here, in its own order: its songs can be dragged about.
                let reorder = reorders(self.page.playlist_id.as_deref(), &view, &self.filter, rows.len(), self.page.tracks.len(), self.loading);
                let drag = std::cell::Cell::new(self.list_drag.filter(|_| reorder));
                let app = &*self;
                let is_liked = |uri: &str| app.is_liked(uri);
                let dated = matches!(self.nav, Some(Nav::Liked | Nav::Playlist(_)));
                let picked = self.picks_page();
                let kept = self.nav.as_ref().and_then(crate::page_key).is_some_and(|k| config::load().kept_pages.contains(&k));
                // (An album's page, Spotify's or the catalogue's: its songs are all its own.)
                let one_album = matches!(self.nav, Some(Nav::Album(_))) || self.page.label == "album";
                let info = RowInfo { liked: &is_liked, playlist_id: self.page.playlist_id.as_deref(), view, dated, picked, playlists: &self.playlists, kept, drag: reorder.then_some(&drag), one_album, surface: Surface::of_page(app.page.label, matches!(app.nav, Some(Nav::Liked)), is_home), headless: false };
                // A playlist played as a mix shows its seams (see `transitions`).
                let mut mix = mix_on.as_ref().map(|(list, m)| MixRows::new(ui, list, m, &self.page.tracks, rows, self.player.as_ref()));
                match disc_groups(&self.page.tracks, rows).filter(|_| one_album && mix.is_none() && !reorder) {
                    // An album of several discs, in its own order: each disc under its
                    // name, the columns' header over the first only.
                    Some(discs) => {
                        for (n, (disc, of)) in discs.iter().enumerate() {
                            if n > 0 {
                                ui.add_space(10.0);
                            }
                            ui.label(RichText::new(format!("Disc {disc}")).size(13.0).strong().color(pal().dim));
                            ui.add_space(2.0);
                            let info = RowInfo { headless: n > 0, ..info };
                            track_rows(ui, &self.page.tracks, of, playing_uri.as_deref(), is_playing, thumbs, &info, &mut act, None);
                        }
                    }
                    None => track_rows(ui, &self.page.tracks, rows, playing_uri.as_deref(), is_playing, thumbs, &info, &mut act, mix.as_mut()),
                }
                self.list_drag = drag.get();
                // A search goes on as far as it's scrolled: YouTube's next page comes in
                // once the end of the list is near.
                if let Some(Nav::Search(q)) = &self.nav {
                    let id = self.page_id();
                    // (More of YouTube's come only where YouTube's songs are shown.)
                    let endless = matches!(self.search_tab.2, 0 | 2);
                    if endless && self.searching_more != Some(id) && !self.loading && crate::youtube::has_more(q) && self.page.tracks.len() >= 10 {
                        let near = ui.min_rect().bottom() - ui.clip_rect().bottom() < ROW_H * 8.0;
                        if near {
                            self.searching_more = Some(id);
                            let (q, tx, ctx) = (q.clone(), self.tx.clone(), ui.ctx().clone());
                            crate::pool::spawn(move || {
                                let more = crate::youtube::search_more(&q);
                                let _ = tx.send(crate::Msg::Tracks(id, more));
                                let _ = tx.send(crate::Msg::MoreDone(id));
                                ctx.request_repaint();
                            });
                        }
                    }
                    if self.searching_more == Some(id) {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.spinner();
                            ui.label(RichText::new("More from YouTube").size(12.0).color(p.dim));
                        });
                    }
                }
                if top_five && shown.len() > 5 {
                    ui.add_space(6.0);
                    let word = if self.popular_all { "Show less" } else { "Show more" };
                    if ui.add(Label::new(RichText::new(word).size(12.0).monospace().color(p.dim)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.popular_all = !self.popular_all;
                    }
                }
                ui.add_space(22.0);
            }
            // A crate opened shows only what YouTube is known to file as music, a few
            // asked about at a time: what still waits is said, and asked about when
            // asked for, or as its end is scrolled to.
            if let Some(cr) = self.crate_open().filter(|_| self.page.label == "crate" && !self.loading && self.page_error.is_none()) {
                let waits = crate::dig::crate_waits(cr);
                if let Some((line, button)) = crate::dig::waits_said(waits, self.page.tracks.len()) {
                    let mut asked = false;
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        if self.growing {
                            ui.spinner();
                            ui.label(RichText::new("Checking a few more\u{2026}").size(12.0).color(p.dim));
                        } else {
                            ui.label(RichText::new(line).size(12.0).color(p.dim));
                            if let Some(button) = button {
                                asked = ui.link(RichText::new(button).size(12.0)).on_hover_text(crate::dig::CHECK_MORE_HINT).clicked();
                            }
                        }
                    });
                    let scrolled = ui.min_rect().top() < ui.clip_rect().top() - 40.0;
                    let near = ui.cursor().top() < ui.clip_rect().bottom() + ROW_H * 4.0;
                    let by_itself = button.is_some() && crate::dig::looks_further(scrolled, near, self.page.tracks.len(), self.crate_looked);
                    if !self.growing && (asked || by_itself) {
                        self.crate_looked = Some(self.page.tracks.len());
                        self.more_crate(ui.ctx());
                    }
                    ui.add_space(22.0);
                }
            }
            if crate::dig::keeps_digging(self.page.label, self.loading, crate::dig::endless(), self.page.tracks.len()) {
                // The dig goes on: by itself once the song playing is among its last
                // three, and when asked to.
                let near_end = playing_uri.as_ref().is_some_and(|uri| self.page.tracks.iter().rev().take(3).any(|t| t.uri == *uri));
                let asked = ui
                    .horizontal(|ui| {
                        if self.growing {
                            ui.spinner();
                            ui.label(RichText::new("Digging further…").color(p.dim));
                            false
                        } else {
                            ui.button("Keep digging").clicked()
                        }
                    })
                    .inner;
                if !self.growing && (asked || (near_end && !self.dry)) {
                    self.growing = true;
                    let (tx, ctx, id) = (self.tx.clone(), ui.ctx().clone(), self.page_id());
                    let have: Vec<String> = self.page.tracks.iter().map(|t| t.uri.clone()).collect();
                    // Dug on and on, a batch waits its turn (its songs are all YouTube's).
                    let (wait, slower) = crate::steady::wait(crate::steady::Flow::Endless);
                    if let Some(words) = slower {
                        self.toast = Some((std::time::Instant::now(), words.to_owned()));
                    }
                    crate::pool::spawn(move || {
                        std::thread::sleep(wait);
                        let _ = tx.send(crate::Msg::Grew(id, crate::dig::stream(&config::load().dig, &have), None));
                        ctx.request_repaint();
                    });
                }
                ui.add_space(22.0);
            }
            if self.page.label == "radio" && !self.loading && self.page.tracks.len() > 1 {
                // A radio goes on as far as it's scrolled, and as far as it's listened
                // to: the next batch comes once its end is near, or once the song
                // playing is among its last three. (Not while filtered: a filter that
                // keeps few songs would keep its end near, batch after batch.)
                let near = ui.min_rect().bottom() - ui.clip_rect().bottom() < ROW_H * 8.0 && self.filter.is_empty() && !view.only.any();
                let near_end = playing_uri.as_ref().is_some_and(|uri| self.page.tracks.iter().rev().take(3).any(|t| t.uri == *uri));
                // For trying it offscreen: `--batches 3` asks for three at most by itself.
                static MOST: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
                static ASKED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let most = *MOST.get_or_init(|| crate::args::all().skip_while(|a| a != "--batches").nth(1).and_then(|n| n.parse().ok()).unwrap_or(usize::MAX));
                let mut asked = false;
                if self.growing {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.spinner();
                        ui.label(RichText::new("Finding more like these…").size(12.0).color(p.dim));
                    });
                } else if self.dry {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add_space(12.0);
                        ui.label(RichText::new("That's all for this station").color(p.dim));
                        asked = ui.button("Try again").clicked();
                    });
                } else if (near || near_end) && ASKED.load(std::sync::atomic::Ordering::Relaxed) < most {
                    ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    asked = true;
                }
                if asked {
                    self.dry = false;
                    self.more_radio(ui.ctx());
                }
                ui.add_space(22.0);
            }
            let crates_page = self.page.label == "crates";
            // (The surface the page's cards are on: see `Surface::of_page`.)
            let surface = Surface::of_page(self.page.label, matches!(self.nav, Some(Nav::Liked)), is_home);
            let passed = if is_home || crates_page { crate::dig::passed() } else { Vec::new() };
            // Home's rows still to load, and crates' covers still to find, that are within
            // a screen of the view (see `want_row` and `want_covers`).
            let near = |ui: &Ui, top: f32| top < ui.clip_rect().bottom() + ui.clip_rect().height();
            for s in self.page.sections.iter().filter(|_| !searching) {
                // A row of songs (Home's "On repeat"): played from its tiles. Without the
                // songs the listener turned down, as every other row.
                if !s.tracks.is_empty() || s.row == crate::HOME_ROW_REPEAT {
                    let shown;
                    let s = if passed.is_empty() {
                        s
                    } else {
                        shown = without_passed(s, &passed);
                        &shown
                    };
                    if let Some(a) = song_shelf(ui, surface, s, false, s.row == crate::HOME_ROW_REPEAT, &|u: &str| self.is_liked(u), &self.playlists) {
                        act = Some(a);
                    }
                    continue;
                }
                // Stretch the cards so each row exactly fills the width.
                let width = ui.available_width();
                let fit = (((width + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor() as usize).max(1);
                let card_w = (width - (fit - 1) as f32 * CARD_GAP) / fit as f32;
                // Without what the listener turned down.
                let wanted: Vec<(Kind, &Card)> = s.cards.iter().enumerate().map(|(i, c)| (s.kind_of(i), c)).filter(|(kind, c)| !crate::dig::card_turned_down(&passed, c, *kind == Kind::Artist, *kind == Kind::YtVideo)).collect();
                if wanted.is_empty() && !s.cards.is_empty() {
                    continue;
                }
                let cards = if s.shelf { &wanted[..fit.min(wanted.len())] } else { &wanted[..] };
                if !s.title.is_empty() {
                    // (Or more than it holds: releases still known only by id.)
                    let more = s.shelf && (wanted.len() > cards.len() || !s.more.is_empty());
                    if shelf_heading(ui, &s.title, more).1.is_some_and(|all| all.clicked()) {
                        act = Some(Act::Open(Nav::Shelf(s.clone())));
                    }
                    ui.add_space(6.0);
                }
                if s.waiting && near(ui, ui.cursor().top()) {
                    want_rows.push(s.row);
                }
                if s.waiting && cards.is_empty() {
                    // Its room is kept while it loads, so nothing below it moves.
                    let (rect, _) = ui.allocate_exact_size(vec2(width, card_w.floor() + 46.0), Sense::hover());
                    egui::Spinner::new().paint_at(ui, Rect::from_center_size(rect.center(), vec2(20.0, 20.0)));
                    ui.add_space(24.0);
                    continue;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
                    for &(kind, c) in cards {
                        let (mut clicked, resp, to_artist) = card(ui, c, kind, card_w.floor());
                        // (A crate's card only: any other card in view first would say the
                        // shelf in view has no crates, and none would be looked up.)
                        if storefront && shelf_in_view.is_none() && c.id.starts_with("crate:") && ui.is_rect_visible(resp.rect) {
                            shelf_in_view = Some(shelf_front(cards));
                        }
                        if crates_page && c.art.is_none() && near(ui, resp.rect.top()) {
                            if let Some(name) = c.id.strip_prefix("crate:") {
                                want_covers.push(name.to_owned());
                            }
                        }
                        // A crate's heart, in its cover's corner: filled once saved, an
                        // outline while the card is pointed at. (A click on it saves, and
                        // doesn't open the crate.)
                        let crate_name = c.id.strip_prefix("crate:");
                        let saved = crate_name.is_some_and(crate::dig::is_liked_crate);
                        if let Some(name) = crate_name.filter(|_| ui.is_rect_visible(resp.rect)) {
                            if saved || ui.rect_contains_pointer(resp.rect) {
                                let w = card_w.floor();
                                let badge = Rect::from_center_size(pos2(resp.rect.left() + w - 18.0, resp.rect.top() + 18.0), vec2(26.0, 26.0));
                                ui.painter().circle_filled(badge.center(), 13.0, Color32::from_black_alpha(130));
                                let (glyph, ink, hint) = if saved { (crate::songs::HEART, p.accent, "In your saved crates: click to take it out") } else { (crate::songs::HEART_OUTLINE, Color32::WHITE, "Save this crate") };
                                if ctl_at(ui, badge, &format!("crate-heart:{:?}", resp.id), glyph, 13.0, ink, hint).clicked() {
                                    act = Some(Act::LikeCrate(name.to_owned(), !saved));
                                    clicked = None;
                                }
                            }
                        }
                        match (clicked, to_artist) {
                            (_, Some(nav)) => act = Some(Act::Open(nav)),
                            (Some(true), _) => act = Some(Act::PlayCard(kind, c.clone())),
                            (Some(false), _) => act = Some(Act::Open(nav_for(kind, c))),
                            _ => {}
                        }
                        if resp.hovered() && matches!(kind, Kind::Album | Kind::Artist) {
                            warm = Some(nav_for(kind, c));
                        }
                        // Its radio, wherever it is; on Home, what it says shapes what
                        // Home, the crates and Up next put forward. (Nothing to turn down in
                        // the listener's own lists, Jump back in's included, or a radio.)
                        let radio = crate::cards::menu(kind, &crate::cards::Place { bare: self.radio_bare(kind, c), ..Default::default() });
                        let own = kind == Kind::Liked || kind == Kind::Playlist && s.kind != Kind::Playlist;
                        // (On the crates' own tabs, a crate can be turned down too.)
                        let pass = (is_home || crates_page && crate_name.is_some()) && s.kind != Kind::Liked && !own && kind != Kind::Radio;
                        // A song's card (Home's shelves, an artist's Videos and On
                        // SoundCloud, a crate's Long sets) is a song: it has the song's
                        // whole menu, and where its card could be turned down (Home),
                        // its artist can be too.
                        if let Some(t) = crate::entity_menu::song_of_card(kind, c) {
                            let liked = self.is_liked(&t.uri);
                            let spot = Site::on(surface);
                            crate::entity_menu::context(&resp, |ui| {
                                entity_menu(ui, &spot, EntityRef::Card(kind, c), liked, &self.playlists, &mut act);
                                use crate::songs::{SongAction::NotInterested, item_for};
                                // (Not of a song that is liked: nothing of it is turned
                                // down, as its own menu has it. See `quick_allowed`.)
                                if pass && !c.sub.is_empty() && crate::entity_menu::quick_allowed(NotInterested, liked, crate::local::is_local(&t.uri)) {
                                    ui.separator();
                                    if item_for(ui, NotInterested, &format!("Not interested in {}", c.sub), "Stops suggesting anything from them").clicked() {
                                        act = Some(Act::Pass(vec![(1, c.sub.clone(), c.sub.clone())]));
                                        ui.close();
                                    }
                                }
                            });
                            continue;
                        }
                        if c.id.starts_with("crates:") || (radio.is_empty() && !pass && crate_name.is_none()) {
                            continue;
                        }
                        crate::entity_menu::context(&resp, |ui| {
                            if let Some(a) = crate::cards::pick(ui, &radio) {
                                act = card_act(a, kind, c);
                            }
                            if let Some(name) = crate_name {
                                if !radio.is_empty() {
                                    ui.separator();
                                }
                                use crate::songs::SongAction::{Like, Unlike};
                                let (a, label, hint) = if saved { (Unlike, "Remove saved crate", "Takes it out of Saved crates") } else { (Like, "Save crate", "Keeps it at the top of Your crates") };
                                if crate::songs::item_for(ui, a, label, hint).clicked() {
                                    act = Some(Act::LikeCrate(name.to_owned(), !saved));
                                    ui.close();
                                }
                            }
                            if !pass {
                                return;
                            }
                            if !radio.is_empty() {
                                ui.separator();
                            }
                            let song = (0u8, c.id.clone(), if c.sub.is_empty() { c.name.clone() } else { format!("{} - {}", c.sub, c.name) });
                            let mut picked = None;
                            // (Told as a song is: the same line, icon and all.)
                            use crate::songs::{SongAction::NotInterested, item_for};
                            if let Some(name) = c.id.strip_prefix("crate:") {
                                if item_for(ui, NotInterested, &format!("Not interested in {name}"), "Hides this crate and puts less of its kind of music forward").clicked() {
                                    picked = Some(vec![(2, name.to_owned(), name.to_owned())]);
                                }
                            } else if kind == Kind::Artist {
                                if item_for(ui, NotInterested, &format!("Not interested in {}", c.name), "").clicked() {
                                    picked = Some(vec![song, (1, c.name.clone(), c.name.clone())]);
                                }
                            } else {
                                if crate::songs::item(ui, NotInterested).clicked() {
                                    // (A song's card: also by its artist and title, as a row of songs.)
                                    picked = Some(if kind == Kind::YtVideo { crate::dig::card_passes(c) } else { vec![song] });
                                }
                                if kind == Kind::YtVideo && !c.sub.is_empty() && item_for(ui, NotInterested, &format!("Not interested in {}", c.sub), "Stops suggesting anything from them").clicked() {
                                    picked = Some(vec![(1, c.sub.clone(), c.sub.clone())]);
                                }
                            }
                            if picked.is_some() {
                                act = picked.map(Act::Pass);
                                ui.close();
                            }
                        });
                    }
                });
                ui.add_space(24.0);
            }
            // A row of releases opened in full: the rest of them, a stretch at a time.
            if let (Some(Nav::Shelf(_)), Some(s)) = (&self.nav, self.page.sections.first()) {
                if self.releases_loading {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Loading more…").color(p.dim));
                    });
                } else if !s.more.is_empty() && ui.button(format!("Show more ({} to go)", s.more.len())).clicked() {
                    act = Some(Act::MoreReleases);
                }
            }
            if is_home && self.loading && self.page.sections.is_empty() {
                ui.label(RichText::new("Loading your music…").color(p.dim));
            }
            // (`--scroll end` keeps to the page's end as it grows.)
            if down == Some(f32::INFINITY) {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
        });

        if let Some(nav) = warm {
            self.hover_card(&ctx, nav);
        }
        if rest_dig {
            self.rest_on_dig(&ctx);
        }
        for row in want_rows {
            self.want_row(&ctx, row);
        }
        if !want_covers.is_empty() {
            self.want_covers(&ctx, want_covers);
        }
        if let Some(shelf) = shelf_in_view.filter(|shelf| !shelf.is_empty()) {
            self.want_prefill(&ctx, shelf);
        }
        let list = || -> Vec<Track> { shown.iter().map(|&j| self.page.tracks[j].clone()).collect() };
        // Played while the list is still arriving (whole, in its own order): the rest
        // join the queue as they come (see `Msg::Tracks`).
        if matches!(act, Some(Act::Play(_) | Act::Shuffle)) && !matches!(self.nav, Some(Nav::Search(_))) {
            let whole = self.filter.trim().is_empty() && view.sort == crate::arrange::Sort::Own && !view.only.any();
            let follows = self.loading && self.fresh.is_none() && whole && self.page.label == "playlist";
            self.playing_from = follows.then(|| self.page_id());
        }
        match act {
            Some(Act::Rest(i)) => {
                if let Some(t) = self.page.tracks.get(i).cloned() {
                    self.rest_on_song(&ctx, t);
                }
            }
            Some(Act::Play(i)) => {
                if let Some(pl) = &self.player {
                    if matches!(self.nav, Some(Nav::Search(_))) {
                        // Search results are not a playlist: only the chosen song plays, and
                        // what comes next is songs like it, as a radio would pick them.
                        pl.play_tracks(vec![self.page.tracks[i].clone()], 0);
                    } else {
                        // Play what is listed, as it is sorted and kept to, from the chosen row.
                        // (Each saying which list it is, if the page is one: see `jump`.)
                        let (mut songs, at) = crate::arrange::queue(&self.page.tracks, &shown, i);
                        crate::jump::tag(&mut songs, self.page_source());
                        // (For the site's clips, a developer build's `--demo --playing`: a
                        // list played is shown playing as the demo's own song is, its clock
                        // running, with nothing loaded or heard.)
                        #[cfg(feature = "dev")]
                        if self.demo && crate::showcase() && crate::args::all().any(|a| a == "--playing") {
                            pl.seem_playing(songs, at, 0);
                        } else {
                            pl.play_tracks(songs, at);
                        }
                        #[cfg(not(feature = "dev"))]
                        pl.play_tracks(songs, at);
                    }
                }
            }
            Some(Act::Shuffle) => {
                if let (Some(pl), false) = (&self.player, shown.is_empty()) {
                    let mut songs = list();
                    crate::jump::tag(&mut songs, self.page_source());
                    pl.play_shuffled(songs);
                }
            }
            Some(Act::Toggle) => {
                if let Some(pl) = &self.player {
                    pl.toggle();
                }
            }
            Some(Act::Download) => {
                let key = self.nav.as_ref().and_then(crate::page_key);
                let kept = key.as_ref().is_some_and(|k| config::load().kept_pages.contains(k));
                if kept {
                    // Its Downloads panel: what is coming in, pausing, the songs that
                    // couldn't be had, and no longer keeping it (asked first there).
                    // A click never undoes a download by itself.
                    self.download_fails = true;
                } else {
                    let tracks: Vec<Track> = self.page.tracks.iter().filter(|t| !t.unloaded()).cloned().collect();
                    match key {
                        // A page that can be kept: asked first, with what it takes.
                        Some(key) => self.download_ask = Some((key, self.page.title.clone(), tracks)),
                        // (A search: downloaded now, kept like any fetched song.)
                        None => {
                            let n = crate::fetch_missing(&tracks, crate::jobs::Pri::Soon);
                            let text = if n == 0 { "Everything here is already downloaded".to_owned() } else { format!("Downloading {n} song{} in the background", if n == 1 { "" } else { "s" }) };
                            self.toast = Some((std::time::Instant::now(), text));
                        }
                    }
                }
            }
            Some(Act::Arrange(view)) => self.set_view(view),
            Some(Act::Pass(what)) => self.not_interested(&what),
            Some(Act::PlayCard(kind, c)) => self.play_card(&ctx, kind, c),
            Some(Act::QueueCard(kind, c, next)) => self.queue_card(&ctx, kind, c, next),
            Some(Act::QueueSongs(songs, next, name)) => self.queue_songs(songs, next, &name),
            Some(Act::PlaySongs(songs, at)) => {
                if let Some(pl) = &self.player {
                    pl.play_tracks(songs, at);
                }
            }
            Some(Act::SearchKind(n)) => self.search_tab.1 = n,
            Some(Act::SearchSource(n)) => self.search_tab.2 = n,
            Some(Act::SearchView(ty, src)) => {
                self.search_tab.1 = ty;
                self.search_tab.2 = src;
            }
            Some(Act::Warm(nav)) => self.hover_card(&ctx, nav),
            Some(Act::Repeat(w)) => {
                crate::set_repeat_window(w);
                let (api, tx, ctx) = (self.api.clone(), self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    let row = crate::on_repeat_row(api.as_ref(), w);
                    let _ = tx.send(crate::Msg::Repeat(w, row));
                    ctx.request_repaint();
                });
            }
            Some(Act::Reload(nav)) => self.go(&ctx, nav),
            Some(Act::Report(error)) => self.open_feedback(Some(&error)),
            // (Asked from the playlist's own page, which `hide_from_library` leaves
            // for Home itself: going there again here loaded Home twice.)
            Some(Act::Remove(c)) => self.hide_from_library(&ctx, &c),
            Some(Act::Move(from, to)) => {
                // (Its page as it is now: the rows were its songs' places.)
                if let Some((id, order)) = self.page.playlist_id.clone().zip(moved_order(&self.page.tracks, from, to)) {
                    let name = self.page.tracks[from].name.clone();
                    self.edit(&ctx, Edit::Order(id, order, name));
                }
            }
            Some(Act::Follow(artist, on)) => self.follow(&ctx, artist, on),
            Some(Act::SaveAlbum(album, on)) => self.save_album(&ctx, album, on),
            Some(Act::Split(off, group, name)) => {
                crate::kinship::split(&off, &group);
                self.toast = Some((std::time::Instant::now(), format!("{name} is shown on its own page from now on")));
                act_reload(self, &ctx);
            }
            Some(Act::Unsplit(off, group, name)) => {
                crate::kinship::unsplit(&off, &group);
                self.toast = Some((std::time::Instant::now(), format!("{name} is the same artist again")));
                act_reload(self, &ctx);
            }
            Some(Act::MoreReleases) => self.more_releases(&ctx),
            Some(Act::ExportFolder) => {
                if self.export_picking || self.export_job.is_some() {
                    self.toast = Some((std::time::Instant::now(), "A playlist export is already in progress. Finish or cancel it first.".into()));
                } else {
                    let title = self.page.title.trim_matches('"').trim().to_owned();
                    let playlist_key = crate::export_page_key(self.nav.as_ref(), &title);
                    let tracks = self.page.tracks.clone();
                    let format = crate::export::Format::default();
                    let preflight = crate::export::preflight(&title, &tracks);
                    self.export_ask = Some(crate::ExportAsk { playlist_key, title, tracks, format, preflight });
                }
            }
            Some(Act::ContinueExport) => {
                if let Some(pending) = self.pending_export.clone() {
                    let title = self.page.title.trim_matches('"').trim().to_owned();
                    let playlist_key = crate::export_page_key(self.nav.as_ref(), &title);
                    let tracks = self.page.tracks.clone();
                    self.start_export_folder_direct(&ctx, playlist_key, title, tracks, pending.target_dir, pending.format);
                }
            }
            Some(song) => self.song_act(&ctx, song),
            None => {}
        }
    }

    /// Carries out what `song_chrome` gave.
    pub(crate) fn carry_out(&mut self, ctx: &egui::Context, picked: Picked) {
        self.song_act(ctx, picked.0);
    }

    /// Carries out what was picked for one song (from its menu, wherever it was).
    fn song_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Enqueue(t, next) => {
                if let Some(pl) = &self.player {
                    // (None added, in a party that takes no more of theirs for now: the
                    // party says so itself, see `along::ask`.)
                    if let Some(how) = queued_words(next, crate::along::capability().plays_next(), crate::along::room_to_add()) {
                        self.toast = Some((std::time::Instant::now(), format!("{how} · {}", t.name)));
                    }
                    pl.enqueue(t, next);
                }
            }
            Act::Open(nav) => self.open(ctx, nav),
            Act::Export(track, kind) => self.export(ctx, track, kind),
            Act::Rematch(track) => self.choose_version(ctx, track),
            Act::Like(t, on) => self.like(t, on),
            Act::SaveTo(t, from) => self.open_save_to(ctx, t, from),
            Act::Pass(what) => self.not_interested(&what),
            Act::LikeCrate(name, on) => self.like_crate(ctx, &name, on),
            Act::Unqueue(i, uri) => {
                if let Some(pl) = &self.player {
                    pl.remove_shown(i, &uri);
                }
            }
            Act::Forget(t) => self.forget_played(&[t.uri.clone()].into_iter().collect(), format!("Removed \"{}\" from Recent", t.name)),
            Act::Party(ask) => drop(crate::along::ask(ask)),
            Act::Link(url) => crate::remote::open_url(&url),
            Act::CopyLink(link, name) => {
                ctx.copy_text(link);
                self.toast = Some((std::time::Instant::now(), format!("Link to {name} copied. Pasted into noobify's search, it opens their page")));
            }
            Act::FindAlbum(t) => self.find_album(ctx, t),
            Act::ShareList(expiry) => {
                let (tx, wake, title, tracks, mix) = (self.tx.clone(), ctx.clone(), self.page.title.trim_matches('"').to_owned(), self.page.tracks.clone(), self.share_mix());
                let key = crate::share::list_share(&title, &self.page.tracks, mix.as_ref()).key;
                if let Some(seen) = self.share_seen.as_mut().filter(|s| s.key == key) {
                    seen.busy = true;
                }
                crate::pool::spawn(move || {
                    let msg = match crate::share::share_list(&title, &tracks, mix.as_ref(), expiry) {
                        Ok(shared) => {
                            let (link, said) = share_said(&title, &shared);
                            crate::Msg::Shared { key, copy: link.is_some(), link, said }
                        }
                        Err(said) => crate::Msg::Shared { link: crate::share::active(&key, crate::now_secs()), key, copy: false, said },
                    };
                    let _ = tx.send(msg);
                    wake.request_repaint();
                });
            }
            Act::DeleteShare => {
                let (tx, wake, title) = (self.tx.clone(), ctx.clone(), self.page.title.trim_matches('"').to_owned());
                let key = crate::share::list_share(&title, &self.page.tracks, self.share_mix().as_ref()).key;
                if let Some(seen) = self.share_seen.as_mut().filter(|s| s.key == key) {
                    seen.busy = true;
                }
                crate::pool::spawn(move || {
                    let msg = match crate::share::delete_list(&key) {
                        Ok(()) => crate::Msg::Shared { key, link: None, copy: false, said: format!("Link to {title} deleted. It no longer opens anywhere") },
                        Err(said) => crate::Msg::Shared { link: crate::share::active(&key, crate::now_secs()), key, copy: false, said },
                    };
                    let _ = tx.send(msg);
                    wake.request_repaint();
                });
            }
            Act::Share(t) => {
                if let Some(link) = crate::share::song_link(&t) {
                    ctx.copy_text(link);
                    self.toast = Some((std::time::Instant::now(), format!("Link to {} copied. It plays in a friend's noobify, or opens on Spotify, YouTube and the like", t.name)));
                }
            }
            Act::Edit(edit) => self.edit(ctx, edit),
            Act::Ask(dialog) => self.dialog = Some(dialog),
            Act::Local(t, what) => self.local_do(ctx, t, what),
            _ => {}
        }
    }

    /// A song into Liked Songs or out of them, from its heart, its menu or the
    /// shortcut alike, said with the way back.
    fn like(&mut self, t: Track, on: bool) {
        // (Taken out on the Liked Songs page, that page says so itself.)
        let says = !on && !matches!(self.nav, Some(Nav::Liked));
        self.set_liked(t.clone(), on);
        if on {
            self.toast = Some((std::time::Instant::now(), format!("Saved to Liked Songs · {}", t.name)));
        } else if says {
            self.say(format!("Removed \"{}\" from Liked Songs", t.name), Some(crate::Undo::Liked(t)));
        }
    }

    /// The pages of songs picked for the listener (Dig, a radio, an opened crate): their
    /// rows have a quick Not interested.
    fn picks_page(&self) -> bool {
        matches!(self.page.label, "dig" | "radio" | "crate")
    }

    /// The small "name this playlist" window.
    /// "Wrong version?": opens "Choose a version" for the song, and looks for its versions.
    pub(crate) fn choose_version(&mut self, ctx: &egui::Context, track: Track) {
        self.versions = Some(crate::versions::Dialog::new(track));
        self.look_for_versions(ctx, None);
    }

    /// Looks for the open window's versions, off the UI thread: for the record the song
    /// is, or (`query`) for the words typed in its search field.
    fn look_for_versions(&mut self, ctx: &egui::Context, query: Option<String>) {
        let Some(d) = &mut self.versions else { return };
        d.turn += 1;
        d.found = None;
        let (tx, wake, song, turn, api) = (self.tx.clone(), ctx.clone(), d.track.clone(), d.turn, self.api.clone());
        crate::pool::spawn(move || {
            let found = crate::versions::look(std::sync::Arc::new(crate::search::Web(api)), &song, query, crate::versions::files_here);
            let _ = tx.send(crate::Msg::Versions(song.uri.clone(), turn, found));
            wake.request_repaint();
        });
    }

    /// "Choose a version": the song's versions from everywhere the top bar's search
    /// looks (see `versions`), by where they're from, to pick the right one.
    fn versions_ui(&mut self, ctx: &egui::Context) {
        use crate::arrange::Place;
        use crate::versions::{Version, close_length, counts, next_of, shown, upload_id};
        let Some(d) = &mut self.versions else { return };
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 48.0, 280.0, 560.0);
        let mut close = false;
        // What was chosen: a version (by its place in the list), or "the next one".
        let (mut pick, mut next, mut search) = (None::<Version>, false, false);
        let secs = d.track.duration_ms / 1000;
        let shown = centered_modal(ctx, "versions", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Choose a version").size(18.0).strong().family(theme::bold()).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ctl(ui, "\u{f00d}", 12.0, p.dim, "Close\tEsc").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(format!("{} \u{b7} {}", d.track.name, d.track.artists)).size(12.5).color(p.dim)).truncate());
            ui.add_space(10.0);
            // The search the versions come from, as the top bar would search it: other
            // words are searched on Enter, not at each key.
            ui.horizontal(|ui| {
                let field_w = (width - 84.0).max(140.0);
                let field = search_field(ui, &mut d.query, "Search for another version", field_w);
                let ready = !d.query.trim().is_empty();
                search |= ready && field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                search |= pill_enabled(ui, "Search", true, ready, "Searches for these words as the search at the top would", "Type words to search").clicked() && ready;
            });
            ui.add_space(8.0);
            let found = match &d.found {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new("Looking for versions everywhere the search looks").color(p.dim));
                    });
                    None
                }
                Some(Err(e)) => {
                    ui.colored_label(theme::danger(), crate::said::short(e, "the internet"));
                    ui.label(RichText::new("Try other words in the search above.").size(12.0).color(p.dim));
                    None
                }
                Some(Ok(found)) => Some(found),
            };
            if let Some(found) = found {
                if found.youtube_left_out {
                    let words = format!("{}, so its uploads are left out.", crate::limits::words("YouTube", crate::youtube::refused_minutes()));
                    ui.add(Label::new(RichText::new(words).size(12.0).color(p.accent2)).wrap());
                    ui.add_space(4.0);
                }
                // Tabs by where each is from, wrapping cleanly on narrow viewports.
                let n = counts(&found.versions);
                let all = n.iter().sum::<usize>();
                let label = |place: Place| match place {
                    Place::Local => concat!(crate::os::this_pc_cap!()),
                    Place::Release => "Releases",
                    other => other.name(),
                };
                let draw_sort = |ui: &mut Ui, by_length: &mut bool| {
                    let order = if *by_length { "Closest length" } else { "Best match" };
                    let hint = if *by_length { "The closest to this song's length first. Click for the best match first" } else { "As the search ranks them. Click for the closest to this song's length first" };
                    if ui.add(Label::new(RichText::new(format!("\u{2195} {order}")).size(11.5).monospace().color(p.dim)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                        *by_length = !*by_length;
                    }
                };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
                    let tabs_of = std::iter::once((None, "All", all)).chain(Place::ALL.iter().enumerate().filter(|(i, _)| n[*i] > 0).map(|(i, &place)| (Some(place), label(place), n[i])));
                    for (place, name, count) in tabs_of {
                        let on = d.tab == place;
                        let name = ui.painter().layout_no_wrap(name.to_owned(), FontId::monospace(12.0), if on { p.accent } else { p.dim });
                        let count = ui.painter().layout_no_wrap(count.to_string(), FontId::monospace(10.5), p.dim.gamma_multiply(0.75));
                        let (at, tab) = ui.allocate_exact_size(vec2(name.size().x + 5.0 + count.size().x, name.size().y + 4.0), Sense::click());
                        ui.painter().galley(at.min, name.clone(), p.dim);
                        ui.painter().galley(pos2(at.min.x + name.size().x + 5.0, at.min.y + (name.size().y - count.size().y) * 0.7), count, p.dim);
                        let tab = tab.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if on {
                            ui.painter().hline(tab.rect.x_range(), tab.rect.bottom() - 1.0, Stroke::new(2.0, p.accent));
                        } else if tab.hovered() {
                            ui.painter().hline(tab.rect.x_range(), tab.rect.bottom() - 1.0, Stroke::new(1.0, p.border));
                        }
                        if tab.clicked() {
                            d.tab = place;
                        }
                    }
                    if width >= 420.0 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| draw_sort(ui, &mut d.by_length));
                    }
                });
                if width < 420.0 {
                    ui.add_space(4.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| draw_sort(ui, &mut d.by_length));
                }
                ui.add_space(6.0);
                let order = shown(&found.versions, d.tab, d.by_length, secs);
                if order.len() <= 1 {
                    let what = if found.versions.len() <= 1 { format!("Nothing else was found for \"{}\".", found.query) } else { "Nothing from here for this song.".into() };
                    ui.add(Label::new(RichText::new(what).size(13.0).color(p.dim)).wrap());
                    ui.add(Label::new(RichText::new("Try other words in the search above: the title as the record has it, and the artist.").size(12.0).color(p.dim)).wrap());
                    ui.add_space(6.0);
                }
                egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 300.0).max(120.0)).show(ui, |ui| {
                    for &i in &order {
                        let v = &found.versions[i];
                        let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
                        if v.current {
                            ui.painter().rect_filled(row, 5.0, p.accent.gamma_multiply(0.18));
                        } else if hit.hovered() {
                            ui.painter().rect_filled(row, 5.0, p.hover);
                        }
                        let inner = row.shrink2(vec2(8.0, 4.0));
                        // Where it's from, as a small tag, then its length (lit when it
                        // is about as long as this song is).
                        let (from, colour) = source_of(&v.track);
                        let tag = ui.painter().layout_no_wrap(from.to_owned(), FontId::monospace(10.0), colour);
                        let length = v.track.duration_ms / 1000;
                        let near = !v.current && close_length(secs, length);
                        let clock = if length > 0 { time(length * 1000) } else { "\u{2013}".into() };
                        let clock = ui.painter().layout_no_wrap(clock, FontId::monospace(12.0), if near { p.accent } else { p.dim });
                        let clock_at = pos2(inner.right() - clock.size().x, inner.center().y - clock.size().y / 2.0);
                        let tag_rect = Rect::from_min_size(pos2(clock_at.x - 12.0 - tag.size().x - 10.0, inner.center().y - tag.size().y / 2.0 - 2.0), tag.size() + vec2(10.0, 4.0));
                        ui.painter().rect_filled(tag_rect, 4.0, colour.gamma_multiply(0.14));
                        ui.painter().galley(tag_rect.min + vec2(5.0, 2.0), tag, colour);
                        ui.painter().galley(clock_at, clock, p.dim);
                        let words = inner.with_max_x(tag_rect.left() - 10.0);
                        text_in(ui, words.with_max_y(inner.center().y), &v.track.name, 13.0, if v.current { p.accent } else { p.text });
                        let by = if v.current { format!("{} \u{b7} playing now", v.track.artists) } else { v.track.artists.clone() };
                        text_in(ui, words.with_min_y(inner.center().y), &by, 11.5, p.dim);
                        let hint = if upload_id(&v.track).is_some() { "Plays this song from this upload, from now on" } else { "Plays this one in the song's place" };
                        let hint = if near { format!("{hint}. About as long as the song: likely the same recording") } else { hint.to_owned() };
                        if !v.current && hit.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() {
                            pick = Some(v.clone());
                        }
                    }
                });
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // The next upload from these, in the order shown; before they're here (or
                // with none of them), the next best on YouTube, unless it limits noobify.
                let listed = d.found.as_ref().and_then(|f| f.as_ref().ok());
                let ahead = listed.map(|f| (f, shown(&f.versions, d.tab, d.by_length, secs))).and_then(|(f, order)| next_of(&f.versions, &order, &crate::youtube::tried(&d.track)).map(|i| f.versions[i].clone()));
                let can = ahead.is_some() || !crate::youtube::refused();
                let hint = if can { "Moves to the next upload not tried yet" } else { "No other upload to move to while YouTube is limiting noobify" };
                if pill_enabled(ui, "Try the next one", true, can, hint, hint).clicked() && can {
                    match ahead {
                        Some(v) => pick = Some(v),
                        None => next = true,
                    }
                }
                close |= pill(ui, "Close", false, "Close\tEsc");
            });
        });
        close |= shown.should_close();
        if search {
            let query = d.query.trim().to_owned();
            self.look_for_versions(ctx, Some(query));
            return;
        }
        if pick.is_none() && !next {
            if close {
                self.versions = None;
            }
            return;
        }
        let track = self.versions.take().map(|d| d.track).unwrap_or_default();
        let Some(pl) = &self.player else { return };
        match pick.as_ref().map(|v| (upload_id(&v.track), v)) {
            // Another upload: the song's audio from now on (remembered, see `use_version`).
            Some((Some(id), _)) => self.rematch(track, Some(id)),
            None => self.rematch(track, None),
            // A record or a file: it takes the song's place in the queue.
            Some((None, v)) => {
                let with = v.track.clone();
                let words = if pl.replace(&track.uri, with.clone()) {
                    format!("Playing {} in its place", with.name)
                } else {
                    let how = queued_words(true, crate::along::capability().plays_next(), crate::along::room_to_add());
                    pl.enqueue(with.clone(), true);
                    match how {
                        Some(how) => format!("{how} · {}", with.name),
                        None => return,
                    }
                };
                self.toast = Some((std::time::Instant::now(), words));
            }
        }
    }

    /// Swaps the upload a song plays from (`None`: the next best not tried yet).
    fn rematch(&mut self, track: Track, want: Option<String>) {
        let Some(pl) = &self.player else { return };
        // Its video was lined up with the audio it had: no picture until the new
        // audio plays, when it is lined up afresh (see where `rematched` is read).
        self.video_kind.set(&track.uri, None);
        self.video = None;
        let playing = pl.state.locked().current().is_some_and(|t| t.uri == track.uri);
        self.rematched = Some((track.uri.clone(), !playing));
        pl.rematch(track, want);
    }

    fn overlay_flags(&self) -> OverlayFlags {
        OverlayFlags {
            dialog: self.dialog.is_some(),
            end_party_ask: self.end_party_ask,
            local_edit: self.local_edit.is_some(),
            versions: self.versions.is_some(),
            news: self.news.is_some(),
            feedback: self.feedback.is_some(),
            save_to: self.save_to.is_some(),
            download_ask: self.download_ask.is_some(),
            export_ask: self.export_ask.is_some(),
            download_fails: self.download_fails,
            shortcuts: self.shortcuts,
            video_full: self.video_full,
            popup_was_open: self.popup_was_open,
        }
    }

    /// Single source of truth for whether any overlay, modal, popup, fullscreen video, or
    /// floating stats card is currently open (excluding `shortcuts`, so `Hot::Shortcuts`
    /// can still toggle the shortcuts sheet itself).
    fn any_overlay_open_except_shortcuts(&self, ctx: &egui::Context) -> bool {
        overlay_is_open(self.overlay_flags(), ctx, false)
    }

    /// Single source of truth for whether any overlay/modal/popup is open across the app,
    /// guarding `Esc` in both `App::keys` and `settings_ui` from double-triggering `go_back`.
    pub(crate) fn any_overlay_open(&self, ctx: &egui::Context) -> bool {
        overlay_is_open(self.overlay_flags(), ctx, true)
    }

    /// Going about by keys and the mouse's side buttons: back and forward, and Escape
    /// to leave a page that was opened over the music (Settings, Stats, the big player).
    fn keys(&mut self, ctx: &egui::Context) {
        let other_over = self.any_overlay_open_except_shortcuts(ctx);
        let typing = ctx.egui_wants_keyboard_input();
        // (Every key, a window open or not: the sheet's own shortcut closes it. The
        // rest is left alone under one, just below.)
        let acts = keys::pressed_anywhere(ctx);
        let (back, forward, escape) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Extra1) || acts.contains(&Hot::PageBack),
                i.pointer.button_pressed(egui::PointerButton::Extra2) || acts.contains(&Hot::PageForward),
                i.key_pressed(Key::Escape) && !typing,
            )
        });
        if acts.contains(&Hot::Shortcuts) && !other_over {
            self.shortcuts = !self.shortcuts;
            return;
        }
        if self.any_overlay_open(ctx) {
            return;
        }
        let to_dig = crate::dig::dig_opens_from(match &self.nav {
            Some(Nav::YouTube(u)) => Some(u.as_str()),
            _ => None,
        });
        for act in &acts {
            match act {
                Hot::Home if !matches!(self.nav, Some(Nav::Home)) => self.open(ctx, Nav::Home),
                Hot::Dig if to_dig => self.open(ctx, Nav::YouTube("crates:dig".into())),
                Hot::NowPlaying if matches!(self.nav, Some(Nav::NowPlaying)) => self.go_back(ctx),
                Hot::NowPlaying => self.open(ctx, Nav::NowPlaying),
                _ => {}
            }
        }
        // (Escape with words in Settings' search box clears them first: see `settings_ui`,
        // which takes the key before this is reached.)
        if back || (escape && matches!(self.nav, Some(Nav::Settings | Nav::Stats | Nav::NowPlaying))) {
            self.go_back(ctx);
        } else if forward {
            self.go_forward(ctx);
        }
    }

    /// Every keyboard shortcut, by group: Ctrl+/ or ?, or Keyboard shortcuts in the
    /// account menu. Escape, the shortcut again, or a click outside closes it.
    fn shortcuts_ui(&mut self, ctx: &egui::Context) {
        if !self.shortcuts {
            return;
        }
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 40.0, 280.0, 400.0);
        // (Its own key, Ctrl+/ or ?, opens and closes it in `keys`, which runs first: read
        // here as well, the press that opened it would close it in the same frame.)
        let mut close = false;
        let shown = centered_modal(ctx, "shortcuts", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Keyboard shortcuts").size(19.0).strong().family(theme::bold()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ctl(ui, "\u{f00d}", 12.0, p.dim, "Close\tEsc").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 140.0).clamp(240.0, 560.0)).show(ui, |ui| {
                let group_head = |ui: &mut Ui, group: &str| {
                    ui.label(RichText::new(group.to_uppercase()).size(11.5).strong().family(theme::bold()).color(p.accent));
                    let line = ui.cursor().left_top();
                    ui.painter().hline(line.x..=line.x + ui.available_width(), line.y + 2.0, Stroke::new(1.0, p.accent.gamma_multiply(0.3)));
                    ui.add_space(6.0);
                };
                // One row a thing to do, with every way of doing it ("/" or Ctrl+K).
                let row = |ui: &mut Ui, what: &str, ways: &[&str], alpha: f32| {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 25.0), Sense::hover());
                    let used = ui.painter().text(row.left_center(), Align2::LEFT_CENTER, what, FontId::proportional(13.0), p.text.gamma_multiply(alpha)).width();
                    // In a narrow window: the first way alone, or the words alone, never overlapping.
                    let room = row.width() - used - 14.0;
                    let width = |ways: &[&str]| ways.iter().map(|w| keycaps_w(ui.painter(), w) + 10.0).sum::<f32>();
                    let ways = if width(ways) <= room { ways } else if width(&ways[..1]) <= room { &ways[..1] } else { &[] };
                    let mut right = row.right() - 2.0;
                    for way in ways.iter().rev() {
                        right -= keycaps(ui.painter(), pos2(right, row.center().y), way, alpha) + 10.0;
                    }
                };
                for group in [keys::PLAYBACK, keys::GOING, keys::SIZE] {
                    group_head(ui, group);
                    let mut seen = Vec::new();
                    for s in keys::ALL.iter().filter(|s| s.group == group) {
                        if seen.contains(&s.act) {
                            continue;
                        }
                        seen.push(s.act);
                        let ways: Vec<&str> = keys::ALL.iter().filter(|o| o.act == s.act).map(|o| o.keys).collect();
                        row(ui, s.what, &ways, 1.0);
                    }
                    // What the mouse and the keys heard elsewhere do, of this group.
                    for also in keys::ALSO.iter().filter(|a| a.group == group) {
                        row(ui, also.what, &[also.keys], 1.0);
                    }
                    ui.add_space(12.0);
                }
                // The ones that work anywhere, where they do: a Wayland session, or a
                // Mac that won't pass keys on, is told so, not promised them.
                let cfg = config::load();
                let why_not = if cfg.global_keys { crate::player::anywhere_note() } else { None };
                let (note, dimmed) = keys::anywhere_words(cfg.global_keys, why_not);
                group_head(ui, keys::anywhere_head(why_not));
                for g in &keys::GLOBAL {
                    let combo = cfg.anywhere_keys.combo(g.act).name();
                    row(ui, g.what, &[combo.as_str()], if dimmed { 0.45 } else { 1.0 });
                }
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(note).size(12.0).color(p.dim)).wrap());
            });
        });
        close |= shown.should_close();
        if close {
            self.shortcuts = false;
        }
    }

    /// What is new since the version last run, shown once after an update, and from Settings.
    fn news_ui(&mut self, ctx: &egui::Context) {
        let Some(seen) = &self.news else { return };
        let news = crate::news::since(seen);
        let mut close = news.is_empty();
        if !news.is_empty() {
            let p = pal();
            let room = ctx.content_rect().size();
            let width = modal_width(room.x, 48.0, 280.0, 520.0);
            let shown = centered_modal(ctx, "news", |ui| {
                ui.set_width(width);
                // One change: its name, and a quieter sentence under it, set in from the
                // group's mark so the groups read as columns of a changelog.
                let item = |ui: &mut Ui, (name, about): &crate::news::Item, size: f32, mark: Color32| {
                    ui.horizontal_top(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(14.0, size + 2.0), Sense::hover());
                        ui.painter().circle_filled(pos2(dot.left() + 4.0, dot.center().y), 2.5, mark);
                        ui.vertical(|ui| {
                            ui.label(RichText::new(*name).size(size).strong().family(theme::bold()).color(p.text));
                            ui.add(Label::new(RichText::new(*about).size(size - 1.5).color(p.dim)).wrap());
                        });
                    });
                    ui.add_space(9.0);
                };
                // A version: its summary, then each group under a coloured heading.
                let version = |ui: &mut Ui, v: &crate::news::Version, size: f32| {
                    if !v.summary.is_empty() {
                        ui.add(Label::new(RichText::new(v.summary).size(size).color(p.text)).wrap());
                        ui.add_space(10.0);
                    }
                    for (group, items) in &v.groups {
                        let mark = match *group {
                            "New" => p.accent,
                            "Improved" => p.accent2,
                            "Fixed" => theme::ink(theme::FIXED),
                            _ => p.dim,
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(group.to_uppercase()).size(11.5).strong().family(theme::bold()).color(mark));
                            ui.label(RichText::new(items.len().to_string()).size(11.0).color(p.dim));
                        });
                        let line = ui.cursor().left_top();
                        ui.painter().hline(line.x..=line.x + ui.available_width(), line.y, Stroke::new(1.0, mark.gamma_multiply(0.35)));
                        ui.add_space(8.0);
                        for one in items {
                            item(ui, one, size, mark);
                        }
                        ui.add_space(6.0);
                    }
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new("What's new").size(21.0).strong().family(theme::bold()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ctl(ui, "\u{f00d}", 12.0, p.dim, "Close\tEsc").clicked() {
                            close = true;
                        }
                    });
                });
                ui.label(RichText::new(format!("noobify {}", news[0].number)).size(13.0).color(p.accent));
                ui.add_space(12.0);
                egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 200.0).max(160.0)).show(ui, |ui| {
                    version(ui, news[0], 14.5);
                    // The versions before it, for whoever skipped some, out of the way.
                    if news.len() > 1 {
                        egui::CollapsingHeader::new(RichText::new("Earlier versions").size(13.0).color(p.dim)).show(ui, |ui| {
                            for v in &news[1..] {
                                ui.add_space(8.0);
                                ui.label(RichText::new(format!("noobify {}", v.number)).size(13.0).strong().color(p.accent));
                                ui.add_space(4.0);
                                version(ui, v, 13.5);
                            }
                        });
                    }
                });
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= pill(ui, "Got it", true, "Close\tEsc");
                });
            });
            close |= shown.should_close();
        }
        if close {
            self.news = None;
            config::update(|c| c.seen_version = crate::update::CURRENT.to_owned());
        }
    }

    /// How the page's songs stand in the bank, those that couldn't be downloaded with
    /// why, and the space the songs not here yet would take: counted every couple of
    /// seconds (a list can be thousands long), and again at once for another list.
    fn page_tally(&self) -> (crate::downloads::Tally, Vec<(Track, String)>, u64) {
        type Counted = (String, usize, String, std::time::Instant, crate::downloads::Tally, Vec<(Track, String)>, u64);
        static COUNT: std::sync::Mutex<Option<Counted>> = std::sync::Mutex::new(None);
        let name = self.nav.as_ref().and_then(crate::page_key).unwrap_or_default();
        let tracks = || self.page.tracks.iter().filter(|t| !t.unloaded());
        let total = tracks().count();
        // (A search has no key: its first song tells one from another.)
        let first = tracks().next().map(|t| t.uri.clone()).unwrap_or_default();
        let mut c = COUNT.lock().unwrap();
        match &*c {
            Some((k, n, f, at, tally, failed, bytes)) if *k == name && *n == total && *f == first && at.elapsed() < Duration::from_secs(2) => (*tally, failed.clone(), *bytes),
            _ => {
                let (mut tally, failed) = crate::downloads::tally(tracks());
                // A list of local files with other songs all here: are those kept on
                // purpose (the button then says "On this PC"), or only played?
                if tally.local > 0 && tally.done == tally.total && tally.local < tally.total {
                    let saved = crate::bank::saved_keys();
                    tally.kept = tracks().filter(|t| !crate::local::is_local(&t.uri)).filter(|t| crate::bank::key_for(&t.uri).is_some_and(|k| saved.contains(&k))).count();
                }
                let bytes: u64 = tracks().filter(|t| !crate::youtube::is_banked(t)).map(|t| crate::bank::song_bytes(t.duration_ms)).sum();
                *c = Some((name, total, first, std::time::Instant::now(), tally, failed.clone(), bytes));
                (tally, failed, bytes)
            }
        }
    }

    /// The page's Download button, the same on every list (`downloads::button`): a
    /// plain "Download" until the list is downloaded (songs only played or fetched
    /// ahead don't make it look as if it were), then Liked Songs' badge, a ring filling
    /// as its songs come in. True when clicked.
    fn download_button(&self, ui: &mut Ui) -> bool {
        use crate::downloads::{Button, Standing};
        let p = pal();
        let key = self.nav.as_ref().and_then(crate::page_key);
        let kept = key.as_ref().is_some_and(|k| config::load().kept_pages.contains(k));
        let (tally, _, bytes) = self.page_tally();
        let hold = if kept { crate::downloads::hold() } else { None };
        // (What it says, for a test: by the list it's on.)
        #[cfg(feature = "e2e")]
        crate::e2e::shown("download", &format!("{}: {}", self.page.title, match crate::downloads::button(kept, tally, hold) {
            Button::Plain => "Download".to_owned(),
            Button::Here => concat!("On ", crate::os::this_pc!()).to_owned(),
            Button::Kept(words, _) => words,
        }));
        match crate::downloads::button(kept, tally, hold) {
            // Lit on hover as the other pills are (a plain button sank in instead).
            Button::Plain => {
                let hint = if bytes == 0 && tally.total > 0 {
                    concat!("Keep these songs on ", crate::os::this_pc!(), " so they play instantly, even offline. They're all here for now, so it takes no more space.").to_owned()
                } else {
                    format!(concat!("Keep these songs on ", crate::os::this_pc!(), " so they play instantly, even offline: about {}"), gb(bytes))
                };
                outline_pill(ui, "\u{f019}", "Download", p.dim, &hint)
            }
            Button::Here => {
                let hint = if tally.local >= tally.total {
                    concat!("These are your own music files, already on ", crate::os::this_pc!(), ": they play instantly, even offline.")
                } else {
                    concat!("Your own music files and songs you've kept, all on ", crate::os::this_pc!(), ": they play instantly, even offline.")
                };
                status_pill(ui, tally, None, concat!("On ", crate::os::this_pc!()), hint)
            }
            Button::Kept(words, standing) => {
                if tally.done < tally.total {
                    ui.ctx().request_repaint_after(Duration::from_secs(2));
                }
                let hint = match standing {
                    Standing::Done => "Every song is here: they play instantly, even offline. Songs added later come in too.".to_owned(),
                    Standing::Short => format!("{} couldn't be downloaded. Click to see why, and what you can do.", songs_said(tally.failed)),
                    _ => match hold {
                        Some(hold) => crate::downloads::hold_said(hold, &gb(crate::bank::reserve())),
                        None => format!("{} to come, one at a time. Click to see what's coming in, or pause it.", tally.waiting()),
                    },
                };
                status_pill(ui, tally, Some(standing), &words, &hint)
            }
        }
    }

    /// Asks before downloading a playlist: how many songs, the space they take and the
    /// space there is. Small ones (under 50 songs and 300 MB) go without asking.
    fn download_ask_ui(&mut self, ctx: &egui::Context) {
        let Some((_, title, tracks)) = &self.download_ask else { return };
        let missing: Vec<&Track> = tracks.iter().filter(|t| !crate::youtube::is_banked(t)).collect();
        let bytes: u64 = missing.iter().map(|t| crate::bank::song_bytes(t.duration_ms)).sum();
        let (free, reserve) = (crate::bank::free(), crate::bank::reserve());
        // The drive the songs are kept on, by name ("D:"), and whether it is connected.
        let drive = crate::bank_place::drive_name(&crate::youtube::bank_dir());
        let unplugged = crate::bank_place::trouble();
        // What the drive has left afterwards: fine, low (under twice the reserve, said
        // in the accent colour), or too little (under the reserve: not offered).
        let after = free.map(|f| f.saturating_sub(bytes));
        let fits = unplugged.is_none() && after.is_none_or(|a| a >= reserve && free.unwrap_or(0) >= bytes);
        let low = after.is_some_and(|a| a < 2 * reserve);
        let small = missing.len() < 50 && bytes < 300_000_000 && !low;
        let (mut go, mut cancel) = (fits && small, false);
        if !go {
            let p = pal();
            let room = ctx.content_rect().size();
            let width = modal_width(room.x, 32.0, 260.0, 380.0);
            let shown = centered_modal(ctx, "download-ask", |ui| {
                ui.set_width(width);
                ui.add(Label::new(RichText::new(format!("Download {}?", title)).size(17.0).strong().family(theme::bold()).color(p.text)).wrap());
                ui.add_space(6.0);
                let songs = ask_songs(missing.len(), tracks.len());
                ui.add(Label::new(RichText::new(format!("{songs}, about {}.", gb(bytes))).size(14.0)).wrap());
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(concat!("They stay on ", crate::os::this_pc!(), " and play instantly, even offline. Songs added to it later come in too. About the space Spotify's High quality takes.")).size(12.5).color(p.dim)).wrap());
                if let Some(why) = &unplugged {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(why).size(12.5).color(theme::danger())).wrap());
                } else if let (Some(f), Some(a)) = (free, after) {
                    ui.add_space(4.0);
                    let line = if !fits {
                        format!("Not enough space. {drive} has {} free, and noobify always leaves {} for {} and your other files. Free up {} to download it all.", gb(f), gb(reserve), crate::os::system!(), gb((bytes + reserve).saturating_sub(f)))
                    } else if low {
                        format!("{drive} is getting full: {} free now, {} left after this.", gb(f), gb(a))
                    } else {
                        format!("{drive} has {} free now, {} after.", gb(f), gb(a))
                    };
                    ui.add(Label::new(RichText::new(line).size(12.5).color(if fits && !low { p.dim } else { p.accent })).wrap());
                }
                // (From the downloads' own pace: see `steady::download_time`.)
                if !missing.is_empty() {
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new(format!("Songs come one at a time, so this takes {}. Keep using noobify meanwhile.", crate::steady::download_estimate(missing.len()))).size(12.5).color(p.dim)).wrap());
                }
                ui.add_space(16.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let why_not = if unplugged.is_some() { "The drive your songs are kept on isn't connected" } else { "Not enough free space on this drive" };
                    go = pill_enabled(ui, "Download", true, fits, concat!("Keep these songs on ", crate::os::this_pc!()), why_not).clicked() && fits;
                    cancel |= pill(ui, "Cancel", false, "Close\tEsc");
                });
            });
            // A click outside or Escape is Cancel: it never starts the download.
            cancel |= shown.should_close();
            go &= !cancel;
        }
        if go {
            let (key, _, tracks) = self.download_ask.take().unwrap();
            // The page on screen with no copy kept yet (downloaded while it was still
            // loading, say): kept now, or until it is opened again its songs' being saved
            // isn't known, and the bank lets nothing go (see `bank::saved_for_keeping`).
            if self.nav.as_ref().and_then(crate::page_key).as_ref() == Some(&key) && !self.page.tracks.is_empty() {
                if let Some(file) = crate::snapshot_path(&key).filter(|f| !f.exists()) {
                    crate::keep_page(file, self.page.clone());
                }
            }
            config::update(|c| if !c.kept_pages.contains(&key) { c.kept_pages.push(key) });
            crate::bank::again();
            let n = crate::fetch_missing(&tracks, crate::jobs::Pri::Soon);
            let text = if n == 0 { concat!("Downloaded: everything here was already on ", crate::os::this_pc!()).to_owned() } else { format!(concat!("Downloading {} song{}. They stay on ", crate::os::this_pc!(), "."), n, if n == 1 { "" } else { "s" }) };
            self.toast = Some((std::time::Instant::now(), text));
        } else if cancel {
            self.download_ask = None;
        }
    }

    /// Pre-flight dialog before exporting a playlist to a portable folder: lets the user
    /// pick MP3 (320k), Original audio, or WAV, shows track breakdown & rough size
    /// estimate, warns if ffmpeg is missing, and launches the folder picker.
    fn export_ask_ui(&mut self, ctx: &egui::Context) {
        let Some(ask) = &mut self.export_ask else { return };
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 32.0, 280.0, 420.0);
        let (mut go, mut cancel) = (false, false);
        let shown = centered_modal(ctx, "export-ask", |ui| {
            ui.set_width(width);
            ui.add(Label::new(RichText::new(format!("Export \u{201c}{}\u{201d}", ask.title)).size(17.0).strong().family(theme::bold()).color(p.text)).wrap());
            ui.add_space(8.0);
            ui.label(RichText::new("Format").size(12.5).color(p.dim));
            ui.add_space(4.0);
            let mut picked_format = ask.format;
            ui.horizontal_wrapped(|ui| {
                for fmt in crate::export::Format::ALL {
                    if chip_response(ui, fmt.label(), picked_format == fmt).on_hover_text(fmt.hint()).clicked() {
                        picked_format = fmt;
                    }
                }
            });
            ask.format = picked_format;
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(ask.format.hint()).size(12.0).color(p.dim)).wrap());
            ui.add_space(8.0);

            let pf = &ask.preflight;
            let mut breakdown = Vec::new();
            if pf.local > 0 {
                breakdown.push(format!("{} local (copied as-is)", pf.local));
            }
            if pf.cached > 0 {
                breakdown.push(format!("{} cached", pf.cached));
            }
            if pf.to_fetch > 0 {
                breakdown.push(format!("{} to fetch", pf.to_fetch));
            }
            if pf.missing_local > 0 {
                breakdown.push(format!("{} missing local", pf.missing_local));
            }
            if pf.unavailable > 0 {
                breakdown.push(format!("{} unavailable", pf.unavailable));
            }
            ui.add(Label::new(RichText::new(format!("{}, about {}.", songs_said(pf.total), gb(pf.estimated_bytes(ask.format)))).size(14.0)).wrap());
            if !breakdown.is_empty() {
                ui.add(Label::new(RichText::new(breakdown.join(" \u{b7} ")).size(12.5).color(p.dim)).wrap());
            }
            ui.add_space(4.0);
            ui.add(Label::new(RichText::new(format!("Folder: {}/ (includes playlist.m3u8 & noobify-playlist.json)", pf.folder_name)).size(12.0).color(p.dim)).wrap());
            if pf.to_fetch > 0 {
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(format!("Songs not cached yet are fetched steadily ({}). Existing files are skipped if you resume later.", crate::steady::download_estimate(pf.to_fetch))).size(12.0).color(p.dim)).wrap());
            }
            let mut blocked_ffmpeg = ask.format.needs_ffmpeg() && !pf.ffmpeg_available && (pf.cached + pf.to_fetch) > 0;
            if blocked_ffmpeg {
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new(concat!("ffmpeg was not found on ", crate::os::this_pc!(), ", so transcoding to MP3/WAV isn't available right now.")).size(12.5).color(p.accent)).wrap());
                if ui.link("Switch to Original audio (no ffmpeg needed)").clicked() {
                    ask.format = crate::export::Format::Original;
                    blocked_ffmpeg = false;
                }
            }
            ui.add_space(16.0);
            let exportable = pf.total.saturating_sub(pf.missing_local + pf.unavailable) > 0;
            let ready = exportable && !blocked_ffmpeg;
            let why = if blocked_ffmpeg { "ffmpeg is required for MP3/WAV export" } else { "No exportable songs in this list" };
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                go = pill_enabled(ui, "Choose folder & export\u{2026}", true, ready, "Pick a destination folder", why).clicked() && ready;
                cancel |= pill(ui, "Cancel", false, "Close\tEsc");
            });
        });
        cancel |= shown.should_close();
        go &= !cancel;
        if go {
            let ask = self.export_ask.take().unwrap();
            self.start_export_folder(ctx, ask.playlist_key, ask.title, ask.tracks, ask.format);
        } else if cancel {
            self.export_ask = None;
        }
    }

    /// Non-blocking progress strip shown while a portable playlist folder export runs.
    fn export_progress_ui(&mut self, ui: &mut Ui) {
        let Some(job) = &self.export_job else { return };
        let prog = job.progress.lock().map(|g| g.clone()).unwrap_or_default();
        let cancelling = job.cancel.load(std::sync::atomic::Ordering::Relaxed);
        let p = pal();
        Frame::new()
            .fill(p.hover.gamma_multiply(0.55))
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let skipped_note = if prog.skipped > 0 { format!(" ({} already exported, skipping)", prog.skipped) } else { String::new() };
                    let head = if prog.total > 0 && prog.current > 0 {
                        if prog.track_label.is_empty() {
                            format!("Exporting {} / {}{}", prog.current, prog.total, skipped_note)
                        } else {
                            format!("Exporting {} / {}{} \u{2014} {}", prog.current, prog.total, skipped_note, prog.track_label)
                        }
                    } else {
                        format!("Exporting \u{201c}{}\u{201d}\u{2026}", job.title)
                    };
                    // Cancel keeps its place at the right, a quiet chip; the words take
                    // what's left, ending in "…" (in full on hover) rather than pushing
                    // it off a narrow window.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled_ui(!cancelling, |ui| chip(ui, if cancelling { "Cancelling\u{2026}" } else { "Cancel" }, false)).inner {
                            job.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let style = ui.style().clone();
                            let mut words = egui::text::LayoutJob::default();
                            RichText::new(&head).size(13.0).strong().append_to(&mut words, &style, egui::FontSelection::Default, Align::Center);
                            if !prog.status.is_empty() {
                                RichText::new(format!("  \u{b7} {}", prog.status)).size(12.0).color(p.dim).append_to(&mut words, &style, egui::FontSelection::Default, Align::Center);
                            }
                            // (Cut short, egui shows it whole on hover.)
                            ui.add(Label::new(words).truncate());
                        });
                    });
                });
                if prog.total > 0 {
                    ui.add_space(4.0);
                    let done = prog.exported + prog.skipped + prog.failed;
                    let frac = (done as f32 / prog.total as f32).clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(frac).desired_height(4.0));
                }
            });
        ui.add_space(6.0);
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }

    /// Undoes the page's download: the songs stay until room is needed, like any
    /// played song, and those not here yet aren't fetched after all (saved songs still
    /// are: they are wanted for themselves).
    fn remove_download(&mut self) {
        let Some(key) = self.nav.as_ref().and_then(crate::page_key) else { return };
        config::update(|c| c.kept_pages.retain(|k| *k != key));
        crate::bank::again();
        let saved: std::collections::HashSet<&str> = self.yt_saved.iter().map(|t| t.uri.as_str()).collect();
        let keys: Vec<String> = self.page.tracks.iter().filter(|t| !saved.contains(t.uri.as_str())).filter_map(|t| crate::youtube::source_for(t, true)).map(|s| crate::youtube::key_of(&s)).collect();
        crate::downloads::unwant(&keys);
        self.toast = Some((std::time::Instant::now(), format!("{} is no longer kept offline. Songs already here stay until the space is needed.", self.page.title)));
    }

    /// The message the page says under its title, if any: not what YouTube's "Try now"
    /// found while the Downloads panel is open, which says it itself, beside its own
    /// Try now (the same line twice, at once, otherwise).
    fn toast_line(&self) -> Option<&(std::time::Instant, String)> {
        self.toast.as_ref().filter(|(at, _)| !(self.download_fails && self.check_said == Some(*at)))
    }

    /// Floating app-wide toast pill rendered above the player bar (and below `along_requests`),
    /// visible on every view (Now Playing, Settings, Stats, Party Recap, and scrolled pages).
    fn toast_ui(&mut self, ctx: &egui::Context, bar: Rect) {
        let toast_h_id = egui::Id::unique("toast-h");
        let Some((at, text)) = self.toast_line().map(|(at, s)| (*at, s.clone())) else {
            ctx.data_mut(|d| d.remove_temp::<(u64, f32)>(toast_h_id));
            return;
        };
        let is_export_notice = self.export_notice.as_ref().is_some_and(|n| n.at == at);
        let ttl = if is_export_notice { 20.0 } else { 8.0 };
        let elapsed = at.elapsed().as_secs_f32();
        // Gone only once its time is up: at 0.0 (the frame it was made on, with a fast clock)
        // it is still to fade in, not over.
        if toast_expired(elapsed, ttl) {
            self.toast = None;
            ctx.data_mut(|d| d.remove_temp::<(u64, f32)>(toast_h_id));
            return;
        }
        let has_undo = self.undo.as_ref().is_some_and(|(of, _)| *of == at);
        let export_open = self.export_notice.as_ref().filter(|n| n.at == at && !n.ffmpeg_missing && n.target_dir.is_dir()).map(|n| n.target_dir.clone());
        let export_fallback = self.export_notice.as_ref().filter(|n| n.at == at && n.ffmpeg_missing).map(|n| (n.playlist_key.clone(), n.title.clone(), n.tracks.clone()));
        let page_right = ctx.data(|d| d.get_temp::<f32>(egui::Id::unique("queue-left"))).map_or(bar.right(), |left| left - 12.0);
        // ("Save to", open where the toast would be, is kept clear of: each tick in
        // it says what it did in a toast, which covered the panel's last rows.)
        let (cx, bottom, span) = toast_place(bar.left(), page_right, bar.top() - 14.0, self.save_to.as_ref().and_then(|s| s.rect()));
        let alpha = toast_alpha(elapsed, ttl);
        let max_w = toast_width(span);
        let anchor = pos2(cx, bottom);
        let report = self.toast_report.as_ref().filter(|(of, _)| *of == at).map(|(_, e)| e.clone());
        let (action, height) = render_floating_toast(ctx, anchor, max_w, alpha, &text, has_undo, export_open.is_some(), export_fallback.is_some(), report.is_some());
        record_toast_height(ctx, height);
        match action {
            Some(ToastAct::Dismiss) => self.toast = None,
            Some(ToastAct::Undo) => {
                self.undo(ctx);
                self.toast = None;
            }
            Some(ToastAct::OpenFolder) => {
                if let Some(dir) = export_open {
                    crate::export::open_folder(&dir);
                }
            }
            Some(ToastAct::ExportOriginal) => {
                if let Some((playlist_key, title, tracks)) = export_fallback {
                    self.start_export_folder(ctx, playlist_key, title, tracks, crate::export::Format::Original);
                }
            }
            Some(ToastAct::Report) => {
                self.open_feedback(report.as_deref());
                self.toast = None;
            }
            None => {}
        }
        let fade_window = elapsed < TOAST_FADE_IN || elapsed >= ttl - TOAST_FADE_OUT;
        let wait = if fade_window {
            Duration::from_millis(16)
        } else {
            Duration::from_secs_f32((ttl - TOAST_FADE_OUT - elapsed).clamp(0.05, 0.5))
        };
        ctx.request_repaint_after(wait);
    }

    /// The downloaded page's Downloads panel, which its badge opens. From the top: how
    /// far it has come, with a bar; what is happening, in one plain sentence; the songs
    /// here from SoundCloud for now, those still to come, and those that couldn't be
    /// downloaded (each with why in a few words, and trying it again, choosing another
    /// version or taking it out); then pausing, and, quietly and behind a question of its
    /// own, no longer keeping the page.
    fn download_fails_ui(&mut self, ctx: &egui::Context) {
        use crate::downloads::{Hold, Standing};
        if !self.download_fails {
            return;
        }
        let asking_id = egui::Id::unique("download-stop-ask");
        let key = self.nav.as_ref().and_then(crate::page_key);
        if !key.as_ref().is_some_and(|k| config::load().kept_pages.contains(k)) {
            self.download_fails = false;
            ctx.data_mut(|d| d.remove_temp::<bool>(asking_id));
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        let (tally, failed, _) = self.page_tally();
        let p = pal();
        let mut asking = ctx.data(|d| d.get_temp::<bool>(asking_id)).unwrap_or(false);
        let mut close = false;
        let (mut act, mut again, mut remove) = (None, Vec::new(), false);
        let playlist_id = self.page.playlist_id.clone();
        let liked_page = matches!(self.nav, Some(Nav::Liked));
        let title = self.page.title.clone();
        let hold = crate::downloads::hold();
        let paused = crate::downloads::paused();
        let (_, standing) = crate::downloads::badge(tally, hold);
        // This page's songs still to come, in the order they will, and those here from
        // SoundCloud for now.
        let mine: std::collections::HashMap<String, &Track> = self.page.tracks.iter().filter(|t| !t.unloaded() && !crate::youtube::is_banked(t)).filter_map(|t| Some((crate::youtube::key_of(&crate::youtube::source_for(t, true)?), t))).collect();
        let mut next: Vec<&Track> = crate::downloads::waiting().iter().filter_map(|k| mine.get(k).copied()).filter(|t| !failed.iter().any(|(f, _)| f.uri == t.uri)).collect();
        // (Any not in the line yet, say just added, after those that are.)
        for t in self.page.tracks.iter().filter(|t| !t.unloaded() && !crate::youtube::is_banked(t) && !failed.iter().any(|(f, _)| f.uri == t.uri)) {
            if next.len() >= tally.waiting() {
                break;
            }
            if !next.iter().any(|n| n.uri == t.uri) {
                next.push(t);
            }
        }
        let stood_in: Vec<&Track> = if tally.stand_ins > 0 { self.page.tracks.iter().filter(|t| crate::youtube::banked_stand_in(t)).collect() } else { Vec::new() };
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 32.0, 280.0, 440.0);
        let shown = centered_modal(ctx, "downloads", |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            // The page, and a way out.
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((width - 36.0).max(160.0));
                    ui.add(Label::new(RichText::new(&title).size(18.0).family(theme::bold()).color(p.text)).truncate());
                    ui.add_space(2.0);
                    ui.label(RichText::new(concat!("Kept on ", crate::os::this_pc!())).size(12.5).color(p.dim));
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Min), |ui| {
                    if ctl(ui, "\u{f00d}", 12.0, p.dim, "Close\tEsc").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(14.0);
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 180.0).max(160.0)).show(ui, |ui| {
                let inner_w = ui.available_width().min(width);
                ui.set_width(inner_w);
                // How far: the count, the bar, and what is left.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} of {}", count(tally.done), count(tally.total))).size(15.0).family(theme::bold()).color(p.text));
                    ui.label(RichText::new(if tally.total == 1 { " song" } else { " songs" }).size(15.0).color(p.dim));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        let left = match standing {
                            Standing::Done => "All here".to_owned(),
                            _ if tally.waiting() == 0 => format!("{} couldn't come", tally.failed),
                            _ => format!("{} to go", count(tally.waiting())),
                        };
                        ui.label(RichText::new(left).size(12.5).color(p.dim));
                    });
                });
                ui.add_space(8.0);
                let (bar, _) = ui.allocate_exact_size(vec2(inner_w, 6.0), Sense::hover());
                let frac = if tally.total == 0 { 1.0 } else { tally.done as f32 / tally.total as f32 };
                ui.painter().rect_filled(bar, 3.0, p.border);
                let ink = standing_ink(standing);
                if frac > 0.0 {
                    ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * frac).max(6.0), bar.height())), 3.0, ink);
                }
                if tally.failed > 0 {
                    // (The songs that couldn't come, at the bar's end, in their own colour.)
                    let w = (bar.width() * tally.failed as f32 / tally.total.max(1) as f32).max(4.0);
                    ui.painter().rect_filled(Rect::from_min_max(pos2(bar.right() - w, bar.top()), bar.max), 3.0, theme::danger().gamma_multiply(0.8));
                }
                ui.add_space(14.0);
                // What is happening, in one sentence.
                let (icon, said, tone) = match (standing, hold) {
                    (Standing::Done, _) => ("\u{f00c}", "Every song is here. They play instantly, even offline, and songs added later come in too.".to_owned(), p.accent2),
                    (Standing::Short, _) => ("\u{f00c}", "Everything that could be downloaded is here. The rest are tried again by themselves now and then.".to_owned(), p.accent2),
                    (_, Some(Hold::Limited(_))) => ("\u{f04c}", crate::downloads::hold_said(hold.unwrap(), ""), p.accent),
                    (_, Some(Hold::Paused)) => ("\u{f04c}", crate::downloads::hold_said(Hold::Paused, ""), p.accent),
                    (_, Some(Hold::Offline)) => ("\u{f1eb}", crate::downloads::hold_said(Hold::Offline, ""), p.accent),
                    (_, Some(Hold::Full)) => ("\u{f0a0}", crate::downloads::hold_said(Hold::Full, &gb(crate::bank::reserve())), theme::danger()),
                    (_, Some(Hold::Pacing)) => ("\u{f017}", crate::downloads::hold_said(Hold::Pacing, ""), p.accent2),
                    (_, Some(Hold::NoDrive)) => ("\u{f0a0}", crate::downloads::hold_said(Hold::NoDrive, ""), theme::danger()),
                    (_, None) => (
                        "\u{f019}",
                        match crate::downloads::coming_in() {
                            Some(now) => format!("Coming in now: {now}"),
                            None => "Coming in one at a time, gently, so YouTube never minds.".to_owned(),
                        },
                        p.accent2,
                    ),
                };
                Frame::new().fill(tone.gamma_multiply(if p.light() { 0.10 } else { 0.12 })).stroke(Stroke::new(1.0, tone.gamma_multiply(0.30))).corner_radius(10.0).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width((inner_w - 24.0).max(160.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (spot, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                        if standing == Standing::Coming && hold.is_none() && crate::downloads::coming_in().is_some() && !paused {
                            egui::Spinner::new().size(14.0).color(tone).paint_at(ui, spot);
                        } else {
                            icon_at(ui, spot.center(), icon, 13.0, tone);
                        }
                        ui.add(Label::new(RichText::new(said).size(13.0).color(p.text)).wrap());
                    });
                    // What YouTube said, and when, and a way to check at once.
                    if matches!(hold, Some(Hold::Limited(_))) {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                if let Some(said) = crate::limits::YOUTUBE.said_words() {
                                    ui.add(Label::new(RichText::new(format!("{said}.")).size(12.0).color(p.dim)).wrap());
                                }
                                youtube_try_now(ui);
                            });
                        });
                    }
                    if tally.stand_ins > 0 && matches!(hold, Some(Hold::Limited(_))) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            ui.add(Label::new(RichText::new("Songs on SoundCloud as the very same release come from there for now.").size(12.0).color(p.dim)).wrap());
                        });
                    }
                });
                // The lists, each folded to a line until opened.
                if !stood_in.is_empty() {
                    ui.add_space(14.0);
                    if section(ui, "dl-from-sc", "From SoundCloud for now", stood_in.len(), false, "Swaps to YouTube's later") {
                        list_box(ui, inner_w, |ui| {
                            for t in &stood_in {
                                song_line(ui, t, p.accent2, Some("from SoundCloud for now \u{b7} swaps to the YouTube copy later"));
                            }
                        });
                    }
                }
                if !next.is_empty() {
                    ui.add_space(14.0);
                    let note = match hold {
                        Some(Hold::Limited(_)) => "Each comes once YouTube is back",
                        Some(Hold::Paused) => "Paused",
                        _ => "In the order they come",
                    };
                    if section(ui, "dl-waiting", "Waiting", tally.waiting(), false, note) {
                        list_box(ui, inner_w, |ui| {
                            for t in next.iter().take(200) {
                                song_line(ui, t, p.dim, None);
                            }
                            if next.len() > 200 {
                                ui.label(RichText::new(format!("and {} more", count(next.len() - 200))).size(12.0).color(p.dim));
                            }
                        });
                    }
                }
                if !failed.is_empty() {
                    ui.add_space(14.0);
                    if section(ui, "dl-failed", "Couldn't download", failed.len(), true, "Tried again by themselves, less often as time goes on") {
                        list_box(ui, inner_w, |ui| {
                            for (i, (t, why)) in failed.iter().enumerate() {
                                ui.push_id(i, |ui| {
                                    let source = crate::youtube::source_for(t, true);
                                    let out = match &playlist_id {
                                        Some(id) => Some((Act::Edit(Edit::Remove(id.clone(), t.clone())), "Remove from the playlist")),
                                        None if liked_page => Some((Act::Like(t.clone(), false), "Remove from Liked Songs")),
                                        None => None,
                                    };
                                    let buttons = 1 + usize::from(crate::youtube::can_pick(t)) + usize::from(out.is_some());
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width((inner_w - 28.0 - 26.0 * buttons as f32 - 8.0).max(100.0));
                                            let by = if t.artists.is_empty() { String::new() } else { format!(" \u{b7} {}", t.artists) };
                                            ui.add(Label::new(RichText::new(format!("{}{by}", t.name)).size(13.0).color(p.text)).truncate());
                                            ui.add_space(2.0);
                                            ui.add(Label::new(RichText::new(crate::downloads::plain_reason(why)).size(12.0).color(theme::danger().gamma_multiply(0.9))).truncate()).on_hover_text(crate::said::short(why, "YouTube"));
                                        });
                                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            if let Some((out, words)) = out {
                                                if small_icon(ui, "\u{f1f8}", 12.0, p.dim, words) {
                                                    act = Some(out);
                                                }
                                            }
                                            if crate::youtube::can_pick(t) && small_icon(ui, "\u{f0ec}", 12.0, p.dim, "Choose another version of this song to download") {
                                                act = Some(Act::Rematch(t.clone()));
                                            }
                                            if let Some(source) = &source {
                                                if small_icon(ui, "\u{f01e}", 12.0, p.dim, "Try again now, ahead of the rest") {
                                                    again.push((crate::youtube::key_of(source), t.name.clone()));
                                                }
                                            }
                                        });
                                    });
                                    ui.add_space(8.0);
                                });
                            }
                        });
                        if failed.len() > 1 {
                            ui.add_space(4.0);
                            if text_action(ui, "Try them all again", "Asks for each of them again now").clicked() {
                                again = failed.iter().filter_map(|(t, _)| Some((crate::youtube::key_of(&crate::youtube::source_for(t, true)?), t.name.clone()))).collect();
                            }
                        }
                    }
                }
            });
            ui.add_space(16.0);
            ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0, p.border));
            ui.add_space(14.0);
            if asking {
                // What no longer keeping it does, said before it is done: nothing is
                // deleted and the list itself is untouched.
                let here = if tally.done == 1 { "The 1 song already here stays".to_owned() } else { format!("The {} songs already here stay", count(tally.done)) };
                ui.add(Label::new(RichText::new(format!(concat!("Stop keeping {} on ", crate::os::this_pc!(), "?"), title)).size(14.5).family(theme::bold()).color(p.text)).wrap());
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(format!("{here} until the space is needed. Songs not here yet won't be downloaded. {title} itself isn't changed.")).size(12.5).color(p.dim)).wrap());
                ui.add_space(12.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    remove = pill_danger(ui, "Stop keeping it", "Stop keeping this list offline");
                    if pill(ui, "Cancel", false, "Keep it offline") {
                        asking = false;
                    }
                });
            } else {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    // Quiet, and on its own side: it is the one that undoes.
                    if text_action(ui, "Stop keeping offline\u{2026}", "Asks first. Nothing is deleted now").clicked() {
                        asking = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if tally.waiting() > 0 || paused {
                            let (words, hint) = if paused { ("Resume", "Carries on where it left off") } else { ("Pause", "Stops the song coming in now and waits until you resume (or noobify starts again). Nothing here is removed") };
                            if pill(ui, &format!("{}  {words}", if paused { "\u{f04b}" } else { "\u{f04c}" }), true, hint) {
                                crate::downloads::pause(!paused);
                            }
                        }
                        close |= pill(ui, "Close", false, "Close\tEsc");
                    });
                });
            }
        });
        // Closing it only closes the list: the downloads carry on.
        close |= shown.should_close();
        // Last first, so the first asked for comes first.
        for (key, _) in again.iter().rev() {
            crate::downloads::try_again(key);
        }
        if let [(_, name)] = again.as_slice() {
            self.toast = Some((std::time::Instant::now(), format!("Trying {name} again")));
        } else if !again.is_empty() {
            self.toast = Some((std::time::Instant::now(), format!("Trying {} songs again", again.len())));
        }
        if remove {
            self.remove_download();
            close = true;
        }
        if let Some(act) = act {
            // (Another version is picked in a window of its own, over this one.)
            close |= matches!(act, Act::Rematch(_));
            self.song_act(ctx, act);
        }
        if close {
            self.download_fails = false;
            asking = false;
        }
        ctx.data_mut(|d| d.insert_temp(asking_id, asking));
    }

    pub fn local_do(&mut self, ctx: &egui::Context, t: Track, what: LocalDo) {
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        match what {
            LocalDo::Edit => {
                let e = crate::local::entry(&t.uri).unwrap_or_default();
                let was = [e.title.clone(), e.artist.clone(), e.album.clone()];
                self.local_edit = Some(crate::LocalEdit { uri: t.uri, title: e.title, artist: e.artist, album: e.album, was, warn_unsaved: false });
            }
            LocalDo::Reveal => {
                if let Some(file) = crate::local::path(&t.uri) {
                    let _ = crate::procs::reveal(&file);
                }
            }
            LocalDo::Cover | LocalDo::NoCover | LocalDo::Locate => {
                // (The pickers wait on the listener: off the UI thread.)
                crate::pool::spawn(move || {
                    let done = match what {
                        LocalDo::Cover => {
                            let Some(pic) = rfd::FileDialog::new().set_title(format!("Pick a cover for \"{}\"", t.name)).add_filter("Pictures", &["jpg", "jpeg", "png", "gif", "webp"]).pick_file() else { return };
                            crate::local::set_cover(&t.uri, Some(&pic))
                        }
                        LocalDo::NoCover => crate::local::set_cover(&t.uri, None).map(|cleared| {
                            // Looked for online again straight away.
                            crate::local::find_covers(std::slice::from_ref(&t.uri)).pop().unwrap_or(cleared)
                        }),
                        _ => {
                            let mut pick = rfd::FileDialog::new().set_title(format!("Where is \"{}\" now?", t.name)).add_filter("Music", &crate::local::KINDS);
                            if let Some(dir) = crate::local::entry(&t.uri).and_then(|e| std::path::Path::new(&e.path).ancestors().skip(1).find(|d| d.is_dir()).map(|d| d.to_owned())) {
                                pick = pick.set_directory(dir);
                            }
                            let Some(file) = pick.pick_file() else { return };
                            crate::local::locate(&t.uri, &file).map(|_| t.clone())
                        }
                    };
                    let _ = tx.send(match done {
                        Ok(t) => crate::Msg::Local(t),
                        Err(e) => crate::Msg::Toast(e),
                    });
                    wake.request_repaint();
                });
            }
        }
    }

    /// The list whose page is open, if it's a list songs could be dropped into: Liked
    /// Songs or a playlist, as the library has it (its name as given here).
    /// The mix the page's list is shared with (see `share::list_share`): a playlist's
    /// or the liked songs' own, or a shared list's as it was opened. Every Share of the
    /// page (its popover, sharing, deleting the link) goes by the same one, so its link
    /// is the same.
    pub(crate) fn share_mix(&self) -> Option<crate::transitions::PlaylistMix> {
        match &self.nav {
            Some(Nav::Playlist(c)) => crate::transitions::list_id(Kind::Playlist, &c.id).map(|list| crate::transitions::mix(&list)),
            Some(Nav::Liked) => crate::transitions::list_id(Kind::Liked, "").map(|list| crate::transitions::mix(&list)),
            Some(Nav::YouTube(url)) if url.starts_with(crate::SHARED_LIST) => self.page.shared_mix.clone(),
            _ => None,
        }
    }

    pub(crate) fn open_list(&self) -> Option<Card> {
        match &self.nav {
            Some(Nav::Liked) => Some(liked_card()),
            Some(Nav::Playlist(c)) if c.id == "liked" => Some(liked_card()),
            Some(Nav::Playlist(c)) => Some(self.playlists.iter().find(|p| p.id == c.id).unwrap_or(c).clone()),
            _ => None,
        }
    }

    /// Where songs dropped on `over` (a list's row, tile or page; `None`: nothing in
    /// particular) go: that list if it's the listener's own, else "Local files"
    /// (`None`). See `library::drop_into`.
    pub(crate) fn drop_into(&self, over: Option<&Card>) -> Option<Card> {
        // (As the library has it: a tile's card may not say whose it is.)
        let known = over.map(|c| self.playlists.iter().find(|p| p.id == c.id).unwrap_or(c).clone());
        crate::library::drop_into(known.as_ref(), self.open_list().as_ref(), &self.user)
    }

    /// Music files dragged in from Explorer: while held over the window, where they'd
    /// go is shown, the list lit; dropped, they're added there as local songs (see
    /// `local`), as its newest. They go into the list they're let go over (its row in
    /// the library, its tile on Home, its open page) when it's the listener's own:
    /// Liked Songs or one of their playlists. Anywhere else, into "Local files", a
    /// playlist made the first time that happens.
    fn file_drop(&mut self, ctx: &egui::Context) {
        // (Taken every frame: they're noted again as they're drawn.)
        let targets: Vec<(Rect, Card)> = ctx.data_mut(|d| d.remove_temp(egui::Id::unique(DROP_TARGETS))).unwrap_or_default();
        let (mut hovered, dropped) = ctx.input(|i| (i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(), i.raw.dropped_files.iter().map(|f| f.path().to_owned()).collect::<Vec<_>>()));
        // For looking at it without Explorer: `--drop <files…> --drop-hover [--into
        // <list>]` holds them over that list (else the middle of the window).
        let held = crate::args::all().any(|a| a == "--drop-hover");
        if held {
            hovered = crate::args::all().skip_while(|a| a != "--drop").skip(1).take_while(|a| !a.starts_with("--")).map(Into::into).collect();
        }
        if hovered.is_empty() && dropped.is_empty() {
            return;
        }
        // (Windows doesn't move egui's pointer while something is dragged in from
        // another app: where the mouse is comes from Windows itself.)
        let at = if held {
            let name = crate::args::all().skip_while(|a| a != "--into").nth(1);
            Some(targets.iter().find(|(_, c)| name.as_ref().is_some_and(|n| *n == c.name || *n == c.id)).map_or(ctx.content_rect().center(), |(r, _)| r.center()))
        } else {
            crate::cursor_at(ctx).or_else(|| ctx.input(|i| i.pointer.latest_pos()))
        };
        // (The innermost: a tile on the page before the page.)
        let over = at.and_then(|at| targets.iter().filter(|(r, _)| r.contains(at)).min_by(|(a, _), (b, _)| a.area().total_cmp(&b.area()))).cloned();
        let into = self.drop_into(over.as_ref().map(|(_, c)| c));
        if !hovered.is_empty() {
            let name = into.clone().or_else(crate::library::catch_all).map_or(crate::library::CATCH_ALL.to_owned(), |c| c.name);
            let p = pal();
            // (Spotify's listening history is told apart first: its `.json` files would
            // otherwise be taken for anything else that is `.json`.)
            // (Told by their names alone, each frame: nothing held over the window is
            // opened, so a slow or network drive never holds the window up. Letting go
            // reads what is in them: see below.)
            let (mut history, mut libraries, mut either, mut playlist_drops, mut non_playlist) = (0, 0, 0, 0, Vec::new());
            for f in &hovered {
                use crate::stats::HoverKind;
                if let Some(kind) = crate::stats::hover_kind(f) {
                    match kind {
                        HoverKind::History => history += 1,
                        // (Apple Music's library, a CSV of songs, Apple's privacy export.)
                        HoverKind::Library => libraries += 1,
                        HoverKind::Either => either += 1,
                    }
                } else if crate::export::is_playlist_drop(f) {
                    playlist_drops += 1;
                } else {
                    non_playlist.push(f);
                }
            }
            let music = history + libraries + either + playlist_drops + non_playlist.iter().filter(|f| f.is_dir() || crate::local::takes(f)).count();
            let layer = egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("file-drop"));
            let painter = ctx.layer_painter(layer);
            let screen = ctx.content_rect();
            painter.rect_filled(screen, 0.0, Color32::from_black_alpha(110));
            // The list they'd go into, lit where it's held over.
            if let Some((rect, _)) = over.as_ref().filter(|_| into.is_some() && music > 0 && non_playlist.iter().any(|f| !f.is_dir() && crate::local::takes(f))) {
                painter.rect_filled(rect.shrink(1.0), 6.0, p.accent.gamma_multiply(0.18));
                painter.rect_stroke(rect.shrink(1.0), 6.0, Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
            }
            let dirs = non_playlist.iter().filter(|f| f.is_dir()).count();
            let files = non_playlist.iter().filter(|f| !f.is_dir() && crate::local::takes(f)).count();
            let words = if history > 0 && libraries == 0 && either == 0 && playlist_drops == 0 && dirs == 0 && files == 0 {
                "Drop to import listening history".to_owned()
            } else if either > 0 && playlist_drops == 0 && dirs == 0 && files == 0 {
                "Drop to import music or history".to_owned()
            } else if libraries > 0 && playlist_drops == 0 && dirs == 0 && files == 0 {
                "Drop to import your music library: its playlists and listens".to_owned()
            } else if music == 0 {
                "None of these are music files or playlists noobify reads (MP3, WAV, FLAC, M4A, OGG, Opus, M3U8\u{2026})".to_owned()
            } else if playlist_drops > 0 && dirs == 0 && files == 0 {
                if playlist_drops == 1 {
                    "Drop to import this playlist into your library in exact order".to_owned()
                } else {
                    format!("Drop to import {playlist_drops} playlists into your library")
                }
            } else {
                // (Folders let go of anywhere become music folders: see below.)
                let what = if files == 1 { "1 song".to_owned() } else { format!("{files} songs") };
                match (dirs, files, playlist_drops) {
                    (1, 0, 0) => "Drop to keep this folder's music in a playlist of its own".to_owned(),
                    (_, 0, 0) => "Drop to keep each folder's music in a playlist of its own".to_owned(),
                    (0, _, 0) => format!("Drop to add {what} to \u{201c}{name}\u{201d}"),
                    (0, _, p) => format!("Drop to import {p} playlist{} and add {what} to \u{201c}{name}\u{201d}", if p == 1 { "" } else { "s" }),
                    _ => format!("Drop: the folders get playlists of their own, {what} go to \u{201c}{name}\u{201d}"),
                }
            };
            let wrap_w = (screen.width() - 80.0).max(200.0);
            let galley = painter.layout(words, egui::FontId::proportional(15.0), p.text, wrap_w);
            let pill = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 120.0), galley.size() + vec2(36.0, 20.0));
            let radius = (pill.height() / 2.0).min(20.0);
            painter.rect_filled(pill, radius, p.tile);
            painter.rect_stroke(pill, radius, Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
            painter.galley(pill.center() - galley.size() / 2.0, galley, p.text);
            if music > 0 && dirs > 0 {
                let tip = painter.layout(format!("Kept in step, and in \u{201c}{}\u{201d} too: songs added to the folder later come in. Manage your music folders in Settings", crate::library::CATCH_ALL), egui::FontId::proportional(12.0), p.dim, wrap_w);
                painter.galley(pos2(screen.center().x - tip.size().x / 2.0, pill.bottom() + 8.0), tip, p.dim);
            } else if into.is_none() && files > 0 {
                let why = match &over {
                    Some((_, c)) => format!("\u{201c}{}\u{201d} isn't yours to add to: hold over Liked Songs or one of your playlists", c.name),
                    None => "Hold over Liked Songs or one of your playlists to add them there".to_owned(),
                };
                let tip = painter.layout(why, egui::FontId::proportional(12.0), p.dim, wrap_w);
                painter.galley(pos2(screen.center().x - tip.size().x / 2.0, pill.bottom() + 8.0), tip, p.dim);
            }
            ctx.request_repaint();
        }
        if dropped.is_empty() {
            return;
        }
        // Spotify's data export (its .zip or its listening history .json files) is
        // imported into the listening stats, read on this PC only.
        let (history, dropped): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| crate::stats::is_history_drop(p));
        if !history.is_empty() {
            self.import_history(ctx, history);
            if dropped.is_empty() {
                return;
            }
        }
        // A music library from elsewhere (Apple Music's, a CSV of songs, Apple's privacy
        // export): its playlists and listens (see `importers`).
        let (libraries, dropped): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| crate::importers::is_library_drop(p));
        if !libraries.is_empty() {
            self.import_library(ctx, Some(libraries));
            if dropped.is_empty() {
                return;
            }
        }
        // Exported playlist folders, playlist.m3u8, and noobify-playlist.json import as
        // new local playlists in exact order.
        let (playlist_drops, rest): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| crate::export::is_playlist_drop(p));
        if !playlist_drops.is_empty() {
            let (tx, wake) = (self.tx.clone(), ctx.clone());
            crate::pool::spawn(move || {
                let results = playlist_drops.iter().map(|p| crate::export::import_path(p)).collect();
                let _ = tx.send(crate::Msg::ImportedPlaylists(results));
                wake.request_repaint();
            });
            if rest.is_empty() {
                return;
            }
        }
        // Folders let go of anywhere become music folders: gone through whole, however
        // big, and kept in step with them, each in a playlist of its own and in "Local
        // files". Files go in as they always have.
        let (folders, dropped) = crate::folders::split_drop(rest);
        if !folders.is_empty() {
            let added = folders.iter().filter(|d| crate::folders::add(d)).count();
            let name = |d: &std::path::PathBuf| d.file_name().map_or_else(|| d.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
            let said = match (folders.len(), added) {
                (1, 1) => format!("\u{201c}{}\u{201d} is one of your music folders now: its songs get a playlist of their own and stay in step with it", name(&folders[0])),
                (1, _) => format!("\u{201c}{}\u{201d} is one of your music folders already", name(&folders[0])),
                (_, 0) => "Those are your music folders already".to_owned(),
                (_, n) => format!("{n} folders added to your music folders: each gets a playlist of its own, kept in step with it"),
            };
            self.toast = Some((std::time::Instant::now(), said));
            if dropped.is_empty() {
                return;
            }
        }
        // Tags are read off the UI thread (a folder can hold hundreds).
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            let songs = crate::local::import(&dropped);
            let _ = tx.send(crate::Msg::Dropped(into, songs));
            wake.request_repaint();
        });
    }

    /// Local songs dropped in, read: added to `into` (Liked Songs, as liked now, or a
    /// playlist) as its newest, or (`None`) to "Local files", made the first time.
    pub fn dropped(&mut self, ctx: &egui::Context, into: Option<Card>, songs: Vec<Track>) {
        if songs.is_empty() {
            self.toast = Some((std::time::Instant::now(), "None of those are music files noobify plays (MP3, WAV, FLAC, M4A, OGG, Opus\u{2026})".into()));
            return;
        }
        // Covers for those without one, looked up after (one question each).
        let uris: Vec<String> = songs.iter().filter(|t| t.art.is_none()).map(|t| t.uri.clone()).collect();
        let (tx, wake) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            for t in crate::local::find_covers(&uris) {
                let _ = tx.send(crate::Msg::Local(t));
                wake.request_repaint();
            }
        });
        let list = match into.or_else(crate::library::catch_all) {
            Some(list) if list.id == "liked" => {
                // Liked here, as a song from YouTube is: Spotify can't hold a file on
                // this computer, and its own list is never changed. The first dropped
                // on top, each as liked now.
                let new: Vec<Track> = songs.into_iter().filter(|t| !self.is_liked(&t.uri)).collect();
                let n = new.len();
                for t in new.into_iter().rev() {
                    self.set_liked(t, true);
                }
                let said = match n {
                    0 => "Already in Liked Songs".to_owned(),
                    1 => "Added to Liked Songs".to_owned(),
                    n => format!("Added {n} songs to Liked Songs"),
                };
                self.toast = Some((std::time::Instant::now(), said));
                list
            }
            Some(list) => {
                // (Ones it holds already aren't added twice, nor said to be.)
                let held: Vec<String> = crate::youtube::extras(&list.id).into_iter().map(|t| t.uri).collect();
                let new: Vec<Track> = songs.into_iter().filter(|t| !held.contains(&t.uri)).collect();
                if new.is_empty() {
                    self.toast = Some((std::time::Instant::now(), format!("Already in \u{201c}{}\u{201d}", list.name)));
                } else {
                    self.edit(ctx, Edit::Add(list.clone(), new));
                }
                list
            }
            None => {
                let list = crate::library::make_catch_all();
                self.edit(ctx, Edit::Add(list.clone(), songs));
                list
            }
        };
        // The list's page, open, shows them straight away (`--drop` opens it).
        let showing = self.open_list().is_some_and(|open| open.id == list.id);
        if showing || crate::args::all().any(|a| a == "--drop") {
            let nav = if list.id == "liked" { Nav::Liked } else { Nav::Playlist(self.playlists.iter().find(|c| c.id == list.id).cloned().unwrap_or(list)) };
            if showing { self.go(ctx, nav) } else { self.open(ctx, nav) }
        }
    }

    /// Creates new local playlists in exact order for dropped exported playlist folders,
    /// `playlist.m3u8`, or `noobify-playlist.json` files.
    pub fn imported_playlists(&mut self, ctx: &egui::Context, results: Vec<Result<crate::export::ImportedPlaylist, String>>) {
        let mut created: Vec<(Card, usize, usize)> = Vec::new();
        let mut cover_uris: Vec<String> = Vec::new();
        let mut first_err: Option<String> = None;
        for res in results {
            match res {
                Ok(pl) if !pl.tracks.is_empty() => {
                    let count = pl.tracks.len();
                    for t in &pl.tracks {
                        if crate::local::is_local(&t.uri) && t.art.is_none() {
                            cover_uris.push(t.uri.clone());
                        }
                    }
                    let card = crate::library::create(&pl.name);
                    crate::library::mark_imported(&card.id);
                    crate::library::add(&card.id, pl.tracks);
                    created.push((card, count, pl.missing));
                }
                Ok(pl) => {
                    first_err.get_or_insert_with(|| format!("No playable audio files found in \u{201c}{}\u{201d}", pl.name));
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        if !cover_uris.is_empty() {
            let (tx, wake) = (self.tx.clone(), ctx.clone());
            crate::pool::spawn(move || {
                for t in crate::local::find_covers(&cover_uris) {
                    let _ = tx.send(crate::Msg::Local(t));
                    wake.request_repaint();
                }
            });
        }
        if !created.is_empty() {
            self.playlists = crate::library::playlists(&self.spotify_lists);
            // (Songs an `.m3u` named whose files aren't here are looked up, gently.)
            crate::resolve::wake();
            let said = if created.len() == 1 {
                let (card, count, missing) = &created[0];
                if *missing > 0 {
                    format!("Imported \u{201c}{}\u{201d} ({}; {missing} missing skipped)", card.name, songs_said(*count))
                } else {
                    format!("Imported \u{201c}{}\u{201d} ({})", card.name, songs_said(*count))
                }
            } else {
                let total_songs: usize = created.iter().map(|(_, n, _)| *n).sum();
                format!("Imported {} playlists ({})", created.len(), songs_said(total_songs))
            };
            let first = created[0].0.clone();
            let card = self.playlists.iter().find(|c| c.id == first.id).cloned().unwrap_or(first);
            self.open(ctx, Nav::Playlist(card));
            self.toast = Some((std::time::Instant::now(), said));
        } else if let Some(err) = first_err {
            self.toast = Some((std::time::Instant::now(), err));
        }
    }

    /// The modal for a local song's details: title, artist and album.
    fn local_edit_ui(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.local_edit else { return };
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 40.0, 280.0, 380.0);
        let field_w = (width - 68.0).max(160.0);
        let (mut done, mut cancel, mut want_close) = (false, false, false);
        let ready = local_edit_can_save(&d.title);
        let shown = centered_modal(ctx, "local-edit", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Edit details").size(17.0).strong().family(theme::bold()).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ctl(ui, "\u{f00d}", 12.0, p.dim, "Close\tEsc").clicked() {
                        want_close = true;
                    }
                });
            });
            ui.add_space(12.0);
            let mut field_enter = false;
            ui.scope(|ui| {
                let v = ui.visuals_mut();
                for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                    w.corner_radius = egui::CornerRadius::same(10);
                }
                v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::control_edge());
                v.selection.stroke = Stroke::new(1.0, p.accent);
                egui::Grid::new("local-edit-grid").num_columns(2).spacing(vec2(10.0, 8.0)).show(ui, |ui| {
                    for (label, text, hint) in [("Title", &mut d.title, "Song title"), ("Artist", &mut d.artist, "Who made it"), ("Album", &mut d.album, "What it's from (optional)")] {
                        ui.label(RichText::new(label).size(13.0).color(p.dim));
                        let resp = ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(field_w).margin(egui::Margin { left: 10, right: 10, top: 7, bottom: 5 }));
                        if (resp.has_focus() || resp.lost_focus()) && ui.input(|i| i.key_pressed(Key::Enter)) {
                            field_enter = true;
                        }
                        ui.end_row();
                    }
                });
            });
            ui.add_space(8.0);
            ui.add(Label::new(RichText::new("Shown this way everywhere in noobify; the file itself isn't changed. Lyrics and a cover are found by artist and title.").size(12.0).color(p.dim)).wrap());
            if d.warn_unsaved {
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new("Unsaved changes \u{2014} click Save to keep or Cancel to discard.").size(12.0).color(p.accent2)).wrap());
            }
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let save = pill_enabled(ui, "Save", true, ready, "Save changes\tEnter", "Title is required");
                let submit_enter = save.has_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                done = (save.clicked() || field_enter || submit_enter) && ready;
                cancel |= pill(ui, "Cancel", false, "Discard changes");
            });
        });
        // Unchanged, a click outside or Escape closes it; changed, show a subtle hint
        // and require explicit Save or Cancel so typed changes are never lost by accident.
        let edited = [&d.title, &d.artist, &d.album].into_iter().zip(&d.was).any(|(now, was)| now != was);
        if !edited {
            d.warn_unsaved = false;
        }
        want_close |= shown.should_close();
        if !done && want_close {
            if edited {
                d.warn_unsaved = true;
            } else {
                cancel = true;
            }
        }
        if done && local_edit_can_save(&d.title) {
            let d = self.local_edit.take().unwrap();
            if let Some(t) = crate::local::edit(&d.uri, &d.title, &d.artist, &d.album) {
                self.local_changed(ctx, t.clone());
                // Named anew: a cover is looked for again by the new name.
                let (tx, wake) = (self.tx.clone(), ctx.clone());
                crate::pool::spawn(move || {
                    for f in crate::local::find_covers(std::slice::from_ref(&t.uri)) {
                        let _ = tx.send(crate::Msg::Local(f));
                    }
                    wake.request_repaint();
                });
            }
        } else if cancel {
            self.local_edit = None;
        }
    }

    /// The feedback form (see `feedback`): what kind of report, the message, a way to
    /// reply, and, only when switched on, the technical details, shown in full exactly as
    /// they would be sent. Nothing goes until Send is clicked. Not sent (offline, the
    /// server busy, too many this hour), what was written stays and can be copied.
    fn feedback_ui(&mut self, ctx: &egui::Context) {
        use crate::feedback::{CONTACT_MAX, Category, MESSAGE_MAX, Problem, chars};
        let Some(d) = &mut self.feedback else { return };
        d.poll();
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 40.0, 300.0, 460.0);
        let offline = crate::net::working_offline();
        let sent = d.sent();
        // (Nothing changes while it's being sent, or once it's gone.)
        let locked = d.locked();
        let body = d.body();
        let (mut send, mut close, mut copy, mut want_close) = (false, false, false, false);
        let shown = centered_modal(ctx, "feedback", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Send feedback").size(17.0).strong().family(theme::bold()).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let close_color = if d.sending() { p.dim.linear_multiply(0.45) } else { p.dim };
                    let close_hint = if d.sending() { "Sending\u{2026}" } else { "Close\tEsc" };
                    if ctl(ui, "\u{f00d}", 12.0, close_color, close_hint).clicked() && d.can_cancel() {
                        want_close = true;
                    }
                });
            });
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new("Goes straight to noobify's developer. Only what you see here is sent, and only when you click Send.").size(12.0).color(p.dim)).wrap());
            ui.add_space(12.0);
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 200.0).max(220.0)).show(ui, |ui| {
                let now = Category::ALL.iter().position(|c| *c == d.category).unwrap_or(0);
                if let Some(at) = crate::settings::segmented(ui, &Category::ALL.map(Category::label), now) {
                    d.set_category(Category::ALL[at]);
                }
                ui.add_space(12.0);
                ui.scope(|ui| {
                    let v = ui.visuals_mut();
                    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(10);
                    }
                    v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::control_edge());
                    v.selection.stroke = Stroke::new(1.0, p.accent);
                    let margin = egui::Margin { left: 10, right: 10, top: 8, bottom: 8 };
                    let hint = match d.category {
                        Category::Bug => "What happened, and what were you doing just before?",
                        Category::Feature => "What would you like noobify to do?",
                        Category::Feedback => "What's on your mind?",
                    };
                    let message = ui.add(egui::TextEdit::multiline(&mut d.message).hint_text(hint).desired_rows(5).desired_width(f32::INFINITY).char_limit(MESSAGE_MAX).margin(margin).interactive(!locked));
                    // The keys go to the message from the start (Space types, not pauses).
                    if d.just_opened {
                        if message.has_focus() || locked {
                            d.just_opened = false;
                        } else {
                            message.request_focus();
                        }
                    }
                    let count = chars(&d.message);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        ui.label(RichText::new(format!("{count} / {MESSAGE_MAX}")).size(11.5).color(if count >= MESSAGE_MAX { p.accent2 } else { p.dim }));
                    });
                    ui.add_space(6.0);
                    let contact = ui.add(egui::TextEdit::singleline(&mut d.contact).hint_text("Discord handle or email (optional, for a reply)").desired_width(f32::INFINITY).char_limit(CONTACT_MAX).margin(margin).interactive(!locked));
                    if message.changed() || contact.changed() {
                        d.edited();
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if crate::settings::switch(ui, d.include) {
                        d.toggle_include();
                    }
                    ui.add(Label::new(RichText::new(if cfg!(windows) { "Include technical details (version, Windows build, recent error)" } else { "Include technical details (version, system version, recent error)" }).size(12.5).color(p.text)).wrap());
                });
                if d.include {
                    ui.add_space(6.0);
                    // Exactly what goes with the message, every character of it.
                    egui::Frame::new().fill(p.base).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                        egui::ScrollArea::vertical().id_salt("feedback-details").max_height(140.0).show(ui, |ui| {
                            let mut shown = d.diagnostics.as_str();
                            ui.add(egui::TextEdit::multiline(&mut shown).font(egui::FontId::monospace(11.5)).text_color(p.dim).desired_width(f32::INFINITY).frame(egui::Frame::NONE).margin(egui::Margin::ZERO));
                        });
                    });
                    ui.add_space(4.0);
                    ui.add(Label::new(RichText::new("This is everything sent with your message: no songs, playlists, files or accounts. User names in folders and anything like a key are taken out.").size(11.5).color(p.dim)).wrap());
                }
            });
            // What happened, or why it can't go yet.
            let said = match (&d.outcome, &body) {
                (Some(Ok(())), _) => Some(("Sent \u{2014} thank you!".to_owned(), p.accent)),
                (Some(Err(e)), _) => Some((e.words(), theme::danger())),
                _ if offline => Some((crate::feedback::Failure::Offline.words(), p.dim)),
                (None, Err(e)) if *e != Problem::Empty => Some((e.words(), p.accent2)),
                _ => None,
            };
            if let Some((words, color)) = said {
                ui.add_space(10.0);
                ui.add(Label::new(RichText::new(words).size(12.5).color(color)).wrap());
            }
            // Closing asked for with a message not sent: said on a line of its own, under
            // whatever else is said.
            if d.warning() {
                ui.add_space(6.0);
                ui.add(Label::new(RichText::new("Not sent yet \u{2014} Send it, copy it, or Cancel to let it go.").size(12.5).color(p.accent2)).wrap());
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Written and not sent: it can be kept, whatever happens to the form.
                if d.copyable() {
                    let just = d.copied.is_some_and(|at| at.elapsed() < Duration::from_secs(2));
                    copy = pill(ui, if just { "Copied" } else { "Copy report" }, false, "Copy all of it, to send another way");
                    if just {
                        ui.ctx().request_repaint_after(Duration::from_millis(250));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if sent {
                        close |= pill(ui, "Close", true, "Close\tEsc");
                        return;
                    }
                    let ready = body.is_ok() && !offline && !d.sending();
                    let why_not = if offline {
                        "Turn off Work offline to send".to_owned()
                    } else if d.sending() {
                        "Sending\u{2026}".to_owned()
                    } else {
                        body.as_ref().err().map_or_else(String::new, |e| e.words())
                    };
                    let label = if d.sending() { "Sending\u{2026}" } else { "Send" };
                    send = pill_enabled(ui, label, true, ready, "Send it to noobify's developer", &why_not).clicked() && ready;
                    let can_cancel = d.can_cancel();
                    close |= pill_enabled(ui, "Cancel", false, can_cancel, "Close without sending", "Sending\u{2026}").clicked() && can_cancel;
                });
            });
        });
        if copy {
            ctx.copy_text(d.copy_text());
            d.copied = Some(std::time::Instant::now());
        }
        if send {
            d.warned = false;
            let wake = ctx.clone();
            d.send(move || wake.request_repaint());
        }
        if d.sending() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        // A click outside or Escape closes it when nothing would be lost; with a message
        // written and not sent, it says so instead, and Cancel lets it go (never while sending).
        want_close |= shown.should_close();
        let should_close = if close {
            d.request_close(true)
        } else if want_close {
            d.request_close(false)
        } else {
            false
        };
        if should_close {
            self.feedback = None;
        }
    }

    /// A local song changed (its details, cover or file): shown as it is now on the
    /// page, in the queue and among the liked songs (kept so by `local::spread`).
    pub fn local_changed(&mut self, ctx: &egui::Context, t: Track) {
        for x in self.page.tracks.iter_mut().chain(self.yt_saved.iter_mut()).filter(|x| x.uri == t.uri) {
            *x = t.clone();
        }
        if let Some(player) = &self.player {
            let mut s = player.state.locked();
            for x in s.queue.iter_mut().filter(|x| x.uri == t.uri) {
                *x = t.clone();
            }
        }
        ctx.request_repaint();
    }

    fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.dialog else { return };
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 32.0, 260.0, 340.0);
        let (mut done, mut cancel) = (false, false);
        // In the middle of the window, over it dimmed: like the Save to card, a
        // heading, the name, and the two buttons at the bottom right.
        let shown = centered_modal(ctx, "name-dialog", |ui| {
            ui.set_width(width);
            let renaming = d.rename.is_some();
            ui.label(RichText::new(d.heading).size(16.0).family(theme::bold()).color(p.text));
            ui.add_space(2.0);
            let about = match d.with.len() {
                _ if renaming => "A new name for this playlist.".to_owned(),
                0 => "Name it, then add songs from anywhere.".to_owned(),
                1 => format!("With {} in it.", d.with[0].name),
                n => format!("With {n} songs in it."),
            };
            ui.add(Label::new(RichText::new(about).size(12.5).color(p.dim)).truncate());
            ui.add_space(14.0);
            let field = ui
                .scope(|ui| {
                    let v = ui.visuals_mut();
                    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(10);
                    }
                    v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::control_edge());
                    v.selection.stroke = Stroke::new(1.0, p.accent);
                    ui.add(egui::TextEdit::singleline(&mut d.text).hint_text("Playlist name").desired_width(width).margin(egui::Margin { left: 12, right: 12, top: 9, bottom: 7 }))
                })
                .inner;
            if d.just_opened {
                if field.has_focus() {
                    d.just_opened = false;
                } else {
                    field.request_focus();
                }
            }
            ui.add_space(18.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let ready = !d.text.trim().is_empty();
                let save = if renaming { "Rename" } else { "Create" };
                let submit = pill_enabled(ui, save, true, ready, "Save it\tEnter", "Type a name first");
                let enter = ui.input(|i| i.key_pressed(Key::Enter)) && (field.has_focus() || field.lost_focus() || submit.has_focus());
                done = (submit.clicked() || enter) && ready;
                cancel |= pill(ui, "Cancel", false, "Close without saving\tEsc");
            });
        });
        cancel |= shown.should_close();
        if done && !d.text.trim().is_empty() {
            let d = self.dialog.take().unwrap();
            let name = d.text.trim().to_owned();
            self.edit(ctx, match d.rename {
                Some(id) => Edit::Rename(id, name),
                None => Edit::Create(name, d.with, d.mix),
            });
        } else if cancel {
            self.dialog = None;
        }
    }

    /// "End the party for everyone?", asked as the playlist name window asks: End ends
    /// it, Cancel (or Escape, or a click outside) leaves it going.
    fn end_party_ui(&mut self, ctx: &egui::Context) {
        if !self.end_party_ask {
            return;
        }
        // (Ended some other way meanwhile: nothing left to ask.)
        if !crate::along::started() || crate::along::following().is_some() {
            self.end_party_ask = false;
            return;
        }
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 32.0, 260.0, 340.0);
        let (mut end, mut cancel) = (false, false);
        let shown = centered_modal(ctx, "end-party", |ui| {
            ui.set_width(width);
            ui.label(RichText::new("End the party for everyone?").size(16.0).family(theme::bold()).color(p.text));
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new("Everyone in it goes back to their own music.").size(12.5).color(p.dim)).wrap());
            ui.add_space(18.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                end = pill_danger(ui, "End", "End the party for everyone");
                cancel |= pill(ui, "Cancel", false, "Keep the party going\tEsc");
            });
        });
        cancel |= shown.should_close();
        if end {
            self.end_party_ask = false;
            crate::along::end_party();
        } else if cancel {
            self.end_party_ask = false;
        }
    }

    /// The big player. What it shows depends on what is available: cover and lyrics
    /// side by side when there are lyrics, a centred cover when there are none, and
    /// the visualiser along the bottom when this PC's audio can be captured.
    fn now_playing_ui(&mut self, ui: &mut Ui) {
        // (With nothing to show, its visualiser has no place here: see `paint_wide_viz`.)
        let Some(player) = self.player.clone() else {
            self.np_viz_at = None;
            return;
        };
        let (p, ctx) = (pal(), ui.ctx().clone());
        // Single-lock snapshot of player state for this frame so video, revoice,
        // fetch_ahead, and lyrics all read one consistent clock with zero torn reads.
        // What is on screen follows what is heard, which can trail the player's clock.
        let extra_delay = crate::output::EXTRA_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed) as i64;
        let (cur, playing, loading, raw_pos_ms, voiced_now, next_up) = {
            let s = player.state.locked();
            let cur = s.current().cloned();
            let playing = s.playing || self.demo;
            let raw_pos = (s.position_ms() as i64 - extra_delay).max(0) as u32;
            let length_ms = s.length_ms();
            let next_up = (playing && crate::video::fetch_ahead(raw_pos, length_ms)).then(|| s.coming(1).pop()).flatten();
            (cur, playing, s.loading, raw_pos, s.voiced().map(str::to_owned), next_up)
        };
        let Some(t) = cur else {
            self.np_viz_at = None;
            ui.centered_and_justified(|ui| ui.label(RichText::new("Nothing is playing. Double-click a song to start.").color(p.dim)));
            return;
        };
        // A song with an official music video can show it where the cover is, as a
        // wide picture instead of a square.
        let picture = self.has_video(&ctx, &t);
        let has_video = picture.is_some();
        let voiced = voiced_now.filter(|id| picture.as_ref().is_some_and(|p| p.id == *id));
        if self.show_lyrics {
            // Waveform-first: non-own videos keep the record's timed lyrics mapped via
            // `Picture::song_at_checked`; only untimed/missing record lyrics (or
            // own-upload MVs) ask for video captions via `fetch_on_video`.
            let untimed = picture.as_ref().is_some_and(|p| !p.own) && self.record_words_untimed(&t.uri);
            self.want_lyrics(&ctx, &t, crate::video::Picture::captioned(picture.as_ref(), voiced.as_deref(), untimed));
        }
        self.want_facts(&ctx, &t);
        if playing && crate::lively(&ctx, self.calm) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let lines = if self.show_lyrics { self.lyrics.as_ref().and_then(|(_, l)| l.clone()) } else { Some(Vec::new()) };
        let searching = lines.is_none();
        let mut lines = lines.unwrap_or_default();
        // A video split into chapters (a mix of songs, say) lists those where the lyrics
        // would be: the current one is lit and a click jumps to it.
        let chapters = self.chapters_for(&ctx, &t);
        let listing = lines.is_empty() && !chapters.is_empty();
        if listing {
            lines = chapters.iter().map(|(ms, name)| (Some(*ms), name.clone())).collect();
        }
        let has_words = !lines.is_empty();

        // Near the end of the song, the next one's video is fetched (see `video::ahead`).
        if let Some(next) = next_up.filter(|next| next.uri != t.uri) {
            let wake = ctx.clone();
            crate::video::ahead(&next, move || wake.request_repaint());
        }
        // The sound that goes with the video: the record's, or the video's own (see
        // `video::plays_own_sound`). Unified `SyncClock` derives video, song, and lyric
        // clocks from the single snapshot above without applying `choice.nudge_ms` under
        // MV audio.
        let choice = crate::video::choice(&t);
        if let Some(pic) = &picture {
            self.revoice(&player, &t, pic, choice, voiced.is_some(), raw_pos_ms, playing && !loading);
        }
        let lyrics_on_video = voiced.as_deref().is_some_and(|vid| self.lyrics.as_ref().is_some_and(|(k, _)| *k == crate::lyric_key(&t.uri, Some(vid))));
        let sync = crate::video::SyncClock::derive(raw_pos_ms, t.duration_ms, picture.as_ref(), choice, voiced.as_deref(), lyrics_on_video);
        // Key the manual lyric offset by the displayed lyric clock so a calibrated
        // record-lyric offset carries smoothly across Song audio <-> MV audio swaps.
        let lyric_audio = crate::lyrics::audio_heard(&t, sync.lyrics.offset_voiced(voiced.as_deref()));
        let lyric_offset = crate::lyrics::offset(&t.uri, &lyric_audio);
        let lyric_pos = crate::lyrics::at_offset(sync.lyrics.pos_ms(), lyric_offset);
        // Under the video's own sound, during an intro, mid-song scene, cut/off stretch,
        // or outro credits, no line is lit or followed.
        let timed_lines = !listing && lines.iter().any(|l| l.0.is_some());
        let unplaced = timed_lines && sync.lyrics.unplaced();
        let unplaced_reason = if timed_lines { sync.lyrics.reason() } else { None };
        // A line picked: the player's clock where it is sung (zero `nudge_ms` under MV audio).
        let line_clock = {
            let (picture, voiced, on_video) = (picture.clone(), voiced.is_some(), sync.lyrics.is_video());
            move |ms: u32| {
                let at = (ms as i64 + lyric_offset as i64).max(0) as u32;
                match &picture {
                    Some(p) if voiced && !on_video => p.at(at),
                    _ => at,
                }
            }
        };
        // Set to play only while focused (or minimized), the cover shows instead and the
        // video is let go; it picks up where the song is when the window is back.
        // (On Now Playing as it is drawn, though it was opened only this frame.)
        let wide = has_video && crate::video::gate(crate::video::GateInput { on_now_playing: true, ..self.gate_in }).visual_ok;
        // Theater: the video is what's shown. The details come down to the title and
        // artist, the visualiser steps aside, and lyrics stay only where there's room.
        let theater = wide && self.theater;
        // (The library steps aside for it with a video showing, whether or not the
        // window has focus: it doesn't come and go as the pointer leaves the window.)
        self.theater_lit = has_video && self.video_on && self.theater;
        let full = now_full(ui.available_rect_before_wrap());
        // Tempo, key and samples each take a line under the artist when they are known.
        let facts = self.facts.as_ref().filter(|(uri, _)| *uri == t.uri).map(|(_, f)| f);
        let tempo = facts.and_then(|f| f.tempo.clone()).flatten();
        let (uses, used_by) = facts.and_then(|f| f.samples.clone()).unwrap_or_default();
        // Tempo, key and samples are behind "Track info" by the switches rather than
        // under the title, unless pinned there.
        let in_pill = !info_pinned();
        // Without lyrics the visualiser gets more room; without a visualiser it gets none.
        // The cover and the words under it come first: in a short window it gives way
        // to them, and is left out when too little is left (see `now_viz_fit`).
        // Beside the lyrics the video takes the share of the width it was dragged to.
        // Theater gives it more: the share dragged to, and a fifth more of the width.
        let bump = if theater { 0.2 } else { 0.0 };
        let share = (self.video_share + bump).clamp(0.3, 0.8);
        let measure = NOW_LYRICS_MOST;
        let viz_h = if theater || self.viz.is_none() || self.viz_style == crate::scenes::OFF {
            0.0
        } else {
            let fact_lines = !has_words as usize + (!in_pill && !uses.is_empty()) as usize + (!in_pill && !used_by.is_empty()) as usize;
            let stacked = has_words && full.width() < 620.0;
            // (The tallest the picture could be with no visualiser at all.)
            let most = if stacked { 0.0 } else { now_layout_in(Rect::from_min_max(full.min + vec2(0.0, NOW_SWITCHES), full.max), wide, has_words, false, share, fact_lines, measure).art.height() };
            now_viz_fit(full.height(), has_words, now_art_least(wide, has_words, stacked), now_text_h(false, fact_lines), most)
        };
        let top = Rect::from_min_max(full.min, pos2(full.right(), full.bottom() - viz_h - if viz_h > 0.0 { NOW_VIZ_GAP } else { 0.0 }));
        // Room above the cover and lyrics for their switches (Lyrics, Video, the look).
        const SWITCHES: f32 = NOW_SWITCHES;
        let top = Rect::from_min_max(pos2(top.left(), top.top() + SWITCHES), top.max);
        let has_words = has_words && !(theater && top.width() < 760.0);
        // (Tempo and key share the album's line, or take one of their own without it.)
        // Under the cover (no lyrics beside it) the text is centred, and a row can't be:
        // the album and the tempo each get their own line there from the first frame, not
        // only once the tempo is known (the album sat to the left until then).
        let own_line = !has_words;
        let fact_lines = own_line as usize + (!in_pill && !uses.is_empty()) as usize + (!in_pill && !used_by.is_empty()) as usize;
        // Right-click the picture or the title for everything that can be done with it.
        let liked = self.is_liked(&t.uri);
        let mut song_pick = None;
        // Where the picture, its words and the lyrics go (see `now_layout`).
        let NowLayout { side, art, info, text, lyrics: words_area, stacked } = now_layout_in(top, wide, has_words, theater, share, fact_lines, measure);
        // The switches always sit top right, in the room kept for them: the same place
        // in every layout, and while lyrics are being looked for.
        // (Never wider than the page: in a narrow one they stay inside its left edge.)
        let row_w = top.width().min(520.0);
        let row = Rect::from_min_max(pos2((top.right() - row_w).max(top.left()), top.top() - 10.0 - 24.0), pos2(top.right(), top.top() - 10.0));
        let mut corner = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(Layout::right_to_left(Align::Max)));
        corner.spacing_mut().item_spacing.x = 6.0;
        use crate::scenes::{LOOKS, OFF, place};
        let name = if self.viz_style == OFF { "No visualizer" } else { LOOKS[place(self.viz_style)].1 };
        if switch(&mut corner, name, self.viz_style != OFF, "Change the visualizer's look") {
            self.viz_style = LOOKS[(place(self.viz_style) + 1) % LOOKS.len()].0;
            let style = self.viz_style;
            config::update(|c| c.viz_style = style);
        }
        // One pill for the video, clicked through Off, Video and Theater (see `VideoMode`).
        let mode = VideoMode::of(self.video_on, self.theater, wide);
        // (Off, the cycle is told whatever the window: `wide` is false with no video showing.)
        let hint = if wide || mode == VideoMode::Off { "Click to cycle: Video -> Theater -> Off" } else { "Click to show or hide the music video" };
        if has_video && switch(&mut corner, mode.label(), mode != VideoMode::Off, hint) {
            let next = mode.next(wide);
            (self.video_on, self.theater) = (next != VideoMode::Off, next == VideoMode::Theater);
            let (on, big) = (self.video_on, self.theater);
            config::update(|c| (c.video, c.theater) = (on, big));
        }
        if switch(&mut corner, "Lyrics", self.show_lyrics, "Show the lyrics beside the cover") {
            self.show_lyrics = !self.show_lyrics;
            let on = self.show_lyrics;
            config::update(|c| c.lyrics = on);
        }
        // Sync: audio source, lyrics & video timing, and sync recovery in one place.
        let timed_lyrics = self.show_lyrics && self.lyrics.as_ref().and_then(|(_, l)| l.as_ref()).is_some_and(|l| l.iter().any(|l| l.0.is_some()));
        let other_video = picture.as_ref().filter(|p| !p.own && has_video && self.video_on);
        if sync_shown(has_video && self.video_on, timed_lyrics) {
            let custom = crate::sync_ui::has_active_override(timed_lyrics, lyric_offset, other_video.is_some(), voiced.is_some(), choice);
            let sync_btn = switch_response(&mut corner, "Sync", false, "Audio source, lyrics & video timing, and recovery");
            if custom {
                // (Active override for this song: a dot says so; never for an inert MV nudge.)
                corner.painter().circle_filled(sync_btn.rect.right_top() + vec2(-5.0, 5.0), 3.0, p.accent);
            }
            let (video_rendered, video_failed) = self.video.as_ref().map_or((false, false), |(_, v, shown)| (shown.is_some() && !v.failed(), v.failed()));
            let revoicing = self.revoicing.as_ref().filter(|(u, _)| *u == t.uri).map(|(_, to_video)| *to_video);
            let sync_state = crate::sync_ui::SyncState {
                track: &t,
                timed_lyrics,
                show_lyrics: self.show_lyrics,
                lyric_offset,
                lyric_audio: &lyric_audio,
                lyrics_on_video: sync.lyrics.is_video(),
                unplaced_reason,
                has_video,
                video_on: self.video_on,
                video_rendered,
                video_failed,
                voiced: voiced.as_deref(),
                picture: other_video,
                choice,
                revoicing,
                can_pick_version: crate::youtube::can_pick(&t),
            };
            let mut sync_act = None;
            egui::Popup::menu(&sync_btn)
                .align(egui::RectAlign::BOTTOM_END)
                .align_alternatives(&[egui::RectAlign::BOTTOM_START, egui::RectAlign::TOP_END, egui::RectAlign::TOP_START])
                .gap(6.0)
                .frame(popover_frame())
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show(|ui| {
                    sync_act = crate::sync_ui::show(ui, &sync_state);
                });
            match sync_act {
                Some(crate::sync_ui::SyncAction::ChooseVersion) => self.choose_version(&ctx, t.clone()),
                Some(crate::sync_ui::SyncAction::HideVideo) => {
                    // (Off, as the video pill's Off: Theater with it.)
                    (self.video_on, self.theater) = (false, false);
                    config::update(|c| (c.video, c.theater) = (false, false));
                }
                Some(crate::sync_ui::SyncAction::RefetchLyrics) => {
                    crate::lyrics::set_offset(&t.uri, &lyric_audio, 0);
                    crate::forget_kept_lyrics(&t, voiced.as_deref().or_else(|| picture.as_ref().map(|p| p.id.as_str())));
                    forget_words(&t.uri, &mut self.lyrics, &mut self.lyric_kept, &mut self.lyric_asked, &mut self.lyric_untimed, &mut self.lyric_video_none);
                    crate::clear_lyrics_lately(&t.uri);
                    self.toast = Some((std::time::Instant::now(), "Refreshing lyrics\u{2026}".into()));
                }
                None => {}
            }
        }
        if !theater && (tempo.is_some() || !uses.is_empty() || !used_by.is_empty()) {
            let pill = switch_response(&mut corner, "Track info", !in_pill, "Tempo, key and samples");
            let mut look = None;
            let mut pin = false;
            let popup = egui::Popup::menu(&pill)
                .align(egui::RectAlign::BOTTOM_END)
                .align_alternatives(&[egui::RectAlign::BOTTOM_START, egui::RectAlign::TOP_END, egui::RectAlign::TOP_START])
                .gap(6.0)
                .frame(popover_frame())
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
            // (`--info-open`: shown open, for a look at it.)
            let popup = if crate::args::all().any(|a| a == "--info-open") { popup.open(true) } else { popup };
            popup.show(|ui| {
                ui.set_max_width(340.0);
                if let Some((bpm, key)) = &tempo {
                    ui.label(RichText::new(format!("{key}  ·  {bpm:.0} BPM")).size(12.5).color(p.accent2)).on_hover_text("Estimated by noobify from the audio");
                }
                for (label, list) in [("Samples", &uses), ("Sampled in", &used_by)] {
                    if list.is_empty() {
                        continue;
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(label).size(11.5).color(p.dim));
                    for (title, by) in list.iter().take(8) {
                        let name = if by.is_empty() { title.clone() } else { format!("{title} — {by}") };
                        let line = ui.add(Label::new(RichText::new(name).size(12.5)).truncate().sense(Sense::click()));
                        if line.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("From MusicBrainz. Click to search for it.").clicked() {
                            look = Some(format!("{by} {title}"));
                        }
                    }
                    if list.len() > 8 {
                        ui.label(RichText::new(format!("+{} more", list.len() - 8)).size(11.5).color(p.dim));
                    }
                }
                ui.add_space(6.0);
                let (words, about) = if in_pill { ("Pin under the video", "Keep tempo, key and samples under the title, below the video (also in Settings)") } else { ("Pinned under the video: unpin", "Put tempo, key and samples back behind this pill") };
                pin = ui.add(Label::new(RichText::new(words).size(11.5).color(if in_pill { p.dim } else { p.accent })).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(about).clicked();
            });
            if pin {
                let on = in_pill;
                set_info_pinned(on);
                config::update(|c| c.pin_track_info = on);
            }
            if let Some(q) = look {
                self.search = q.clone();
                self.open(&ctx, Nav::Search(q));
            }
        }

        // A soft shadow lifts the cover off the backdrop.
        // On the light theme it is a fraction as strong: black on paper reads as a grey box.
        let soften = if pal().light() { 3 } else { 1 };
        for (grow, alpha) in [(10.0, 14), (6.0, 22), (3.0, 34)] {
            ui.painter().rect_filled(art.expand(grow).translate(vec2(0.0, 4.0)), 8.0 + grow, Color32::from_black_alpha(alpha / soften));
        }
        let sharp = self.big_art.as_ref().filter(|(uri, _)| *uri == t.uri).map(|(_, url)| url.as_str());
        if let Some(picture) = picture.filter(|_| wide) {
            let art = snap(ui, art);
            // The picture's place in the video: a record begins some way into its video,
            // and shows as much later as the listener nudged it. Under the video's own
            // sound it is where that sound is.
            let (id, pos_heard) = (picture.id.clone(), sync.song_pos_ms);
            let under_record = voiced.is_none() && !picture.own;
            let pos = sync.video_pos_ms;
            // How tall it is drawn, in pixels (a 16:9 picture's height in a square, or
            // the square's): what decides how sharp a copy is fetched.
            let px = art.height().max(art.width() * 9.0 / 16.0) * ui.pixels_per_point();
            // A video that failed is opened once more for the song, a while after, never
            // while YouTube refuses this computer (see `video::reopen`); before, it was
            // not opened again until the song was played again.
            let failed = self.video.as_ref().is_some_and(|(of, video, _)| *of == id && video.failed());
            let (again, wait) = self.video_reopen.due(&format!("{} {id}", t.uri), failed, std::time::Instant::now(), crate::youtube::refused());
            if let Some(wait) = wait {
                // (Drawn again then: nothing else may move on the page meanwhile.)
                ctx.request_repaint_after(wait.max(Duration::from_millis(500)));
            }
            if again {
                crate::trace(&format!("video: {id} opened once more"));
            }
            if self.video.as_ref().is_none_or(|(of, _, _)| *of != id) || again {
                let wake = ctx.clone();
                // A song that starts in full screen is fetched for the screen, not the page.
                let open_px = if self.video_full { ctx.content_rect().height() * ui.pixels_per_point() } else { px };
                self.video = Some((id.clone(), crate::video::Video::take_or_open(&t.uri, &id, pos, open_px, move || wake.request_repaint()), None));
            }
            if let Some((_, video, shown)) = &mut self.video {
                video.want(px);
                if let Some((size, pixels)) = video.frame(pos) {
                    let picture = egui::ColorImage::from_rgba_premultiplied(size, &pixels);
                    match shown {
                        Some(tex) => tex.set(picture, egui::TextureOptions::LINEAR),
                        None => *shown = Some(ctx.load_texture("music-video", picture, egui::TextureOptions::LINEAR)),
                    }
                }
                // Fallen behind the sound (after a jump to a part still arriving): the
                // still stands in rather than a picture stuck in place.
                let behind = video.behind(pos);
                // Until the first picture arrives: the video's own still, uncropped.
                let still = |ui: &mut Ui| {
                    let of_video = format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg");
                    let still = if t.uri.ends_with(&id) { sharp.or(t.art_big.as_deref()).unwrap_or_default() } else { &of_video };
                    let bars = if still.ends_with("/sddefault.jpg") || still.ends_with("/hqdefault.jpg") { 0.125 } else { 0.0 };
                    if !still.is_empty() {
                        let uri = crate::art::sized(still, art.width().max(art.height()) * ui.pixels_per_point());
                        crate::art::touch(&uri);
                        egui::Image::new(uri).uv(Rect::from_min_max(pos2(0.0, bars), pos2(1.0, 1.0 - bars))).corner_radius(6.0).paint_at(ui, art);
                    }
                };
                match shown {
                    // (Where the video doesn't have the song, the cover stands in.)
                    Some(_) if under_record && !picture.shows(pos_heard) => cover(ui, art, sharp.or(t.art_big.as_deref()).or(t.art.as_deref()), 6.0, &t.album, Kind::Album),
                    Some(tex) if !behind => {
                        // The picture fades in over the still as it first comes.
                        let fade = video.shown();
                        if fade < 1.0 {
                            still(ui);
                            ctx.request_repaint();
                        }
                        egui::Image::from_texture(&*tex).tint(Color32::WHITE.gamma_multiply(fade)).corner_radius(6.0).paint_at(ui, art);
                        crate::speed::draw_video();
                    }
                    _ => still(ui),
                }
                ui.painter().rect_stroke(art, 6.0, Stroke::new(1.0, p.text.gamma_multiply(0.14)), egui::StrokeKind::Inside);
            }
            // A click on the picture pauses and resumes, as on any video.
            let pic = ui.interact(art, ui.scope_id().with("music-video"), Sense::click());
            if pic.clicked() {
                player.toggle();
            }
            if let Some(a) = chrome(ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, "now-playing-video", Chrome { on: Some(&pic), ..Default::default() }) {
                song_pick = Some(a);
            }
            // Full screen: a button in the corner, there only while the pointer is on the
            // picture; a double-click does the same.
            // (`--video-strip` shows them without the pointer, for a look at them.)
            if ui.rect_contains_pointer(art) || pic.double_clicked() || crate::args::all().any(|a| a == "--video-strip") {
                let corner = Rect::from_min_size(art.right_top() + vec2(-40.0, 8.0), vec2(32.0, 32.0));
                ui.painter().circle_filled(corner.center(), 15.0, Color32::from_black_alpha(140));
                let go = ctl_at(ui, corner, "video-full", "\u{f065}", 13.0, Color32::WHITE, "Full screen (double-click the video, Esc to leave)");
                if go.clicked() || pic.double_clicked() {
                    self.set_video_full(&ctx, true);
                }
            }
            if self.video_full {
                self.video_full_ui(&ctx, &player);
            }
            if playing {
                ctx.request_repaint_after(Duration::from_millis(16)); // pictures are due many times a second
            }
        } else {
            self.video = None;
            // (No video now, say the next song has none: full screen ends.)
            if std::mem::take(&mut self.video_full) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            cover(ui, art, sharp.or(t.art_big.as_deref()).or(t.art.as_deref()), 6.0, &t.album, Kind::Album);
            let cover_resp = ui.interact(art, ui.scope_id().with("song-cover"), Sense::click());
            if let Some(a) = chrome(ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, "now-playing-cover", Chrome { on: Some(&cover_resp), ..Default::default() }) {
                song_pick = Some(a);
            }
        }
        let centred = !has_words;
        let layout = if centred { Layout::top_down(Align::Center) } else { Layout::top_down(Align::Min) };
        let mut words_ui = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(layout));
        // The song's ⋯ ends the title's line (but in theater, which has the title and
        // artist only): a title that would run under it ends before it.
        let title_text = RichText::new(&t.name).size(if stacked { 18.0 } else { 23.0 }).strong().family(theme::bold());
        let natural = egui::WidgetText::from(title_text.clone()).into_galley(&words_ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::FontSelection::Default).size().x;
        let tight = !theater && natural > text.width() - if centred { 72.0 } else { 36.0 };
        let title = words_ui.scope(|ui| {
            if tight {
                ui.set_max_width(text.width() - 36.0);
            }
            ui.add(Label::new(title_text).truncate().sense(Sense::click()))
        }).inner;
        if let Some(a) = chrome(&words_ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, "now-playing-title", Chrome { on: Some(&title), ..Default::default() }) {
            song_pick = Some(a);
        }
        if !theater {
            let more = Rect::from_center_size(pos2(text.right() - 14.0, title.rect.center().y), vec2(28.0, 28.0));
            if let Some(picked) = song_chrome(&words_ui, &Site::on(Surface::NowPlaying), &t, liked, &self.playlists, "now-playing", Chrome { more: Some(snap(&words_ui, more)), always: true, ..Default::default() }) {
                self.carry_out(&ctx, picked);
            }
        }
        if let Some(act) = song_pick.take() {
            self.song_act(&ctx, act);
        }
        if centred {
            // Centred text cannot be split into links, so the whole line opens the first artist.
            let line = words_ui.add(Label::new(RichText::new(&t.artists).size(14.0).color(p.dim)).truncate().sense(Sense::click()));
            if uploaded_by(line, &t.uploader).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !t.artists.is_empty() {
                self.open(&ctx, artist_nav(&t));
            }
        } else {
            let (line, _) = words_ui.allocate_exact_size(vec2(text.width(), 20.0), Sense::hover());
            if let Some(nav) = credit_links(&words_ui, line, &t, 14.0, usize::MAX) {
                self.open(&ctx, nav);
            }
        }
        let mut look_up = None;
        let tempo_label = |ui: &mut Ui| {
            if let Some((bpm, key)) = tempo.as_ref().filter(|_| !in_pill) {
                ui.label(RichText::new(format!("{key}  ·  {bpm:.0} BPM")).size(12.0).color(p.accent2)).on_hover_text("Estimated by noobify from the audio");
            }
        };
        if theater {
            // (Theater: the title and artist only.)
        } else if !t.album_id.is_empty() && !t.album.is_empty() {
            let mut go = false;
            let mut album = |ui: &mut Ui| {
                let line = ui.add(Label::new(RichText::new(&t.album).size(13.0).color(p.dim)).truncate().sense(Sense::click()));
                go = line.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Go to the album").clicked();
            };
            if own_line {
                album(&mut words_ui);
                tempo_label(&mut words_ui);
            } else {
                // Beside the lyrics, the album then the tempo and key on one line.
                words_ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    tempo_label(ui);
                    album(ui);
                });
            }
            if go {
                self.open(&ctx, Nav::Album(t.album_id.clone()));
            }
        } else {
            tempo_label(&mut words_ui);
        }
        for (label, list) in [("Samples", &uses), ("Sampled in", &used_by)] {
            if list.is_empty() || theater || in_pill {
                continue;
            }
            let names: Vec<String> = list.iter().take(3).map(|(title, by)| if by.is_empty() { title.clone() } else { format!("{title} — {by}") }).collect();
            let more = if list.len() > 3 { format!("  +{} more", list.len() - 3) } else { String::new() };
            let line = words_ui.add(Label::new(RichText::new(format!("{label}: {}{more}", names.join(",  "))).size(12.0).color(p.dim)).truncate().selectable(false).sense(Sense::click()));
            let all: Vec<String> = list.iter().map(|(title, by)| format!("{title} — {by}")).collect();
            if line.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n\nFrom MusicBrainz. Click to search for the first one.", all.join("\n"))).clicked() {
                look_up = list.first().map(|(title, by)| format!("{by} {title}"));
            }
        }
        if let Some(q) = look_up {
            self.search = q.clone();
            self.open(&ctx, Nav::Search(q));
        }
        if theater {
            // (Theater: nothing more under the title.)
        } else if searching {
            words_ui.label(RichText::new("Looking for lyrics…").size(12.0).color(theme::quiet(0.7)));
        } else if !has_words && self.show_lyrics && !crate::net::up() {
            // (Offline nothing could be asked: no answer, not "none", see `lyrics`.)
            words_ui.label(RichText::new("Lyrics come once you're back online").size(12.0).color(theme::quiet(0.7)));
        } else if !has_words && self.show_lyrics {
            words_ui.label(RichText::new("No accurate lyrics found for this song").size(12.0).color(theme::quiet(0.7)));
        } else if unplaced_reason == Some(crate::video::UnplacedKind::Cut) && self.show_lyrics {
            words_ui.label(RichText::new("Lyrics can't follow this part of the video. Try Sync › Song audio.").size(12.0).color(theme::quiet(0.7)));
        }
        if let Some(page) = crate::youtube::sound_link(&t.uri).filter(|_| !theater) {
            if words_ui.link(RichText::new("Open on SoundCloud").size(12.0)).clicked() {
                crate::remote::open_url(&page);
            }
        }
        if !theater && crate::youtube::is_video(&t.uri) && words_ui.link(RichText::new("Open on YouTube").size(12.0)).clicked() {
            crate::remote::open_url(&crate::youtube::link(&t));
        }

        // Lyrics, following the song when they are synced.
        if has_words {
            // (Beside the cover: level with its top and the bottom of its title.)
            let area = words_area;
            // Between the video and the lyrics: a handle to give the video more or less
            // of the width. It holds where it's left.
            if wide && !stacked {
                let gap = Rect::from_min_max(pos2(info.right() + 8.0, art.top()), pos2(info.right() + 32.0, art.bottom()));
                let grip = ui.interact(gap, ui.scope_id().with("video-share"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                if grip.hovered() || grip.dragged() {
                    let line = Rect::from_center_size(gap.center(), vec2(3.0, (art.height() * 0.3).max(28.0)));
                    ui.painter().rect_filled(line, 1.5, if grip.dragged() { p.accent } else { p.dim });
                }
                if grip.dragged() {
                    // (From the width drawn: where height holds the video back, dragging on
                    // doesn't store a share it can't have.)
                    self.video_share = config::video_share_held((side + grip.drag_delta().x) / top.width() - bump);
                }
                if grip.drag_stopped() {
                    let s = self.video_share;
                    config::update(|c| c.video_share = s);
                }
            }
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(area));
            // The lines fade by themselves; the scroll area's own edge shading would show
            // as a dark box over the backdrop.
            right.style_mut().spacing.scroll.fade.strength = 0.0;
            let now = lines.iter().rposition(|(ms, _)| ms.is_some_and(|ms| ms <= lyric_pos + 250)).filter(|_| !unplaced);
            // Sized for the font's letters, so a line takes about the same width in any.
            let (big, small) = lyric_sizes(listing, theme::text_advance_em(&ctx));
            // The sung line is held in the middle on every frame, not only when it changes,
            // so resizing, new text above, or coming back to the window cannot leave it
            // out of place. Scrolling by hand pauses that for a few seconds.
            let hold = egui::Id::NULL.with("lyrics-hold");
            let time = ui.input(|i| i.time);
            let by_hand = ui.rect_contains_pointer(area) && ui.input(|i| i.smooth_scroll_delta.y != 0.0 || i.pointer.primary_down());
            if by_hand {
                ctx.data_mut(|d| d.insert_temp(hold, time));
            }
            if now.is_some_and(|i| i != self.lyric_at) && self.lyric_at == usize::MAX {
                ctx.data_mut(|d| d.remove::<f64>(hold)); // a new song starts in place
            }
            // Scrolled to once for each line (and again when the space changes, or after a
            // pause by hand): asked every frame, egui starts the scroll over each time, so
            // it never arrives and the window is redrawn without end.
            let scrolled = egui::Id::NULL.with(("lyrics-scrolled", &t.uri));
            let place = (now, area.size().x.round() as i32, area.size().y.round() as i32);
            if by_hand {
                ctx.data_mut(|d| d.remove::<(Option<usize>, i32, i32)>(scrolled));
            }
            let due = ctx.data(|d| d.get_temp::<f64>(hold)).is_none_or(|at| time - at > 4.0) && ctx.data(|d| d.get_temp(scrolled)) != Some(place);
            let follow = now.is_some() && due;
            // Before the first line is sung (or with words that have no times), the top:
            // the scroll kept for a song played before, or a first frame still at the last
            // song's position, otherwise left it at the bottom until its first line.
            // Once each time the song comes up (a scroll by hand stays where it was left).
            let topped = egui::Id::NULL.with(("lyrics-topped", &t.uri));
            let to_top = now.is_none() && matches!(unplaced_reason, None | Some(crate::video::UnplacedKind::Intro)) && due && ctx.data(|d| d.get_temp::<bool>(topped)).is_none();
            if to_top {
                ctx.data_mut(|d| d.insert_temp(topped, true));
            }
            if now.is_some() {
                ctx.data_mut(|d| d.remove::<bool>(topped));
            }
            if due {
                ctx.data_mut(|d| d.insert_temp(scrolled, place));
            }
            let mut seek = None;
            // Genius's notes on the lines (Settings → Lyric notes), asked for once the
            // words show, and which line each is on (worked out once per song's words).
            if !listing && !lines.is_empty() {
                self.want_notes(&ctx, &t);
            }
            let notes = self.lyric_notes.as_ref().filter(|(uri, _)| !listing && *uri == t.uri && crate::genius::on()).map(|(_, n)| n.clone());
            let noted: Vec<Option<usize>> = notes.as_ref().map_or(Vec::new(), |n| {
                let key = egui::Id::NULL.with(("lyric-notes", &t.uri, lines.len(), lines.first().map(|l| l.1.clone()), n.len()));
                ctx.data(|d| d.get_temp::<Vec<Option<usize>>>(key)).unwrap_or_else(|| {
                    let on = crate::genius::on_lines(&lines, n);
                    ctx.data_mut(|d| d.insert_temp(key, on.clone()));
                    on
                })
            });
            // Each song has its own scroll position, starting at the top: one shared by all
            // songs left a new song wherever the last one ended until its first line was sung.
            let scroll = egui::ScrollArea::vertical().id_salt(("lyrics", &t.uri)).auto_shrink([false, false]);
            let scroll = if to_top { scroll.vertical_scroll_offset(0.0) } else { scroll };
            scroll.show(&mut right, |ui| {
                ui.spacing_mut().item_spacing.y = if listing { 2.0 } else { 10.0 };
                // No lead-in: the first lines sit level with the top of the cover until the
                // song moves past them.
                ui.add_space(if listing { area.height() * 0.06 } else { 0.0 });
                // A line the space's edge cuts through fades by how much of it is cut off,
                // instead of showing sliced in half; a line wholly in view stays as it is.
                let edge = |ui: &Ui, tall: f32| {
                    let top = ui.cursor().top();
                    let seen = (top + tall).min(area.bottom()) - top.max(area.top());
                    (seen / tall).clamp(0.0, 1.0).powf(1.5)
                };
                for (i, (ms, words)) in lines.iter().enumerate() {
                    let here = now == Some(i);
                    let fade = edge(ui, if here { big } else { small } * 1.35);
                    // Lines fade with distance from the one being sung.
                    let away = now.map_or(2.0, |n| (i as f32 - n as f32).abs());
                    let color = if here { p.accent } else { p.text.gamma_multiply((0.9 - away * 0.09).max(0.38)) }.gamma_multiply(fade);
                    let text = RichText::new(if words.is_empty() { "\u{f001}" } else { words.as_str() }).size(if here { big } else { small }).color(color);
                    let resp = if listing {
                        chapter_row(ui, ms.unwrap_or(0), words, here, 16.0, color)
                    } else {
                        // The line being sung lights up a word at a time, when asked for
                        // and when the words' times are known; the whole line otherwise.
                        let by_word = ms.filter(|_| here && !words.is_empty() && self.lyric_words > 0).and_then(|start| crate::lyrics::sung(words, start, lines[i + 1..].iter().find_map(|l| l.0), lyric_pos, &self.lyric_heard));
                        let line = match by_word {
                            Some(done) => {
                                let mut job = egui::text::LayoutJob::default();
                                for (n, word) in words.split_whitespace().enumerate() {
                                    let ink = if n < done { p.accent } else { p.text.gamma_multiply(0.62) }.gamma_multiply(fade);
                                    job.append(&format!("{}{word}", if n == 0 { "" } else { " " }), 0.0, egui::TextFormat { font_id: FontId::new(big, theme::bold()), color: ink, ..Default::default() });
                                }
                                ui.add(Label::new(job).wrap().selectable(false).sense(Sense::click()))
                            }
                            _ => ui.add(Label::new(if here { text.strong().family(theme::bold()) } else { text }).wrap().selectable(false).sense(Sense::click())),
                        };
                        if ms.is_some() { line.on_hover_cursor(egui::CursorIcon::PointingHand) } else { line }
                    };
                    if let Some(note) = noted.get(i).copied().flatten().and_then(|k| notes.as_deref()?.get(k)) {
                        lyric_note(ui, &resp, note, color, egui::Id::NULL.with(("genius-note", &t.uri, i)));
                    }
                    if here && follow {
                        resp.scroll_to_me(Some(Align::Center));
                    }
                    if let (true, Some(ms)) = (resp.clicked(), ms) {
                        seek = Some(*ms);
                    }
                }
                ui.add_space(area.height() * 0.4);
            });
            if let Some(i) = now {
                self.lyric_at = i;
            }
            if let Some(ms) = seek {
                player.seek(line_clock(ms));
                ctx.data_mut(|d| d.remove::<f64>(hold)); // picking a line jumps straight to it
            }
        }

        // Its visualiser, on the page's tile over the backdrop and the cover, last, in
        // the room kept for it. With the visualiser across the app it is that one: on
        // its way in it is drawn over the page (see `paint_wide_viz`), as this is, and
        // once in its place it is Now Playing's own, drawn here as without.
        let area = (viz_h > 0.0).then(|| snap(ui, now_viz_area(full, viz_h)));
        self.np_viz_at = area;
        let Some(area) = area else { return };
        if !self.viz_wide {
            let ink = now_ink();
            draw_look(&mut self.scene, ui, area, self.viz_style, &self.spectrum, &self.spectrum_peaks, self.beat, spectrum_color, &ink);
        } else if self.viz_forward(ui.ctx()) >= 1.0 {
            self.draw_now_viz(ui, area);
        }
    }

    fn toggle_mute(&mut self, player: &crate::player::PlayerHandle) {
        match self.muted.take() {
            Some(v) => self.volume = v,
            None => {
                self.muted = Some(self.volume);
                self.volume = 0.0;
            }
        }
        player.set_volume(self.volume);
    }

    /// Bottom tile: what is playing on the left, transport controls and the seek bar
    /// dead-centre, volume and queue on the right.
    /// The equaliser: on/off, ready-made shapes, and a slider per band.
    /// The equaliser's ten bands, for shaping it by hand (Settings → Equaliser → Custom).
    pub(crate) fn eq_bands(&mut self, ui: &mut Ui) {
        use crate::eq;
        let p = pal();
        let before = (self.eq_on, self.eq);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            for (gain, label) in self.eq.iter_mut().zip(eq::LABELS) {
                ui.vertical(|ui| {
                    ui.set_width(28.0);
                    let slider = ui.add(egui::Slider::new(gain, -eq::RANGE..=eq::RANGE).vertical().show_value(false).step_by(0.5));
                    if slider.double_clicked() {
                        *gain = 0.0; // back to neutral
                    }
                    if slider.changed() {
                        self.eq_on = true;
                    }
                    slider.on_hover_text(format!("{label} Hz: {gain:+.1} dB"));
                    ui.label(RichText::new(label).size(11.0).monospace().color(p.dim));
                });
            }
        });
        if (self.eq_on, self.eq) != before {
            eq::set(self.eq_on, &self.eq);
            self.eq_dirty = true;
        }
    }

    /// The queue, For You, Recent or the party, on a window too narrow for them beside
    /// the page (`QueueAs::Drawer`): a drawer slid over the page from its right edge,
    /// the page dimmed under it. Escape, a click on the dimmed page or the Queue
    /// button again closes it; while open it counts as over the app (see
    /// `overlay_is_open`), so Escape closes it and nothing more.
    fn queue_drawer_ui(&mut self, ctx: &egui::Context, band: Rect, open: bool) {
        let shown = ctx.animate_bool_with_time(egui::Id::unique("queue-drawer-ease"), open, 0.18);
        if shown <= 0.0 {
            return;
        }
        if open {
            mark_queue_drawer(ctx);
        }
        let p = pal();
        let mut close = false;
        // The page dimmed, a click on it closing the drawer.
        let scrim = egui::Area::new(egui::Id::unique("queue-drawer-scrim")).order(egui::Order::Middle).fixed_pos(band.min).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(band.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, Color32::from_black_alpha((110.0 * shown) as u8));
            resp
        });
        close |= open && scrim.inner.clicked();
        let w = queue_drawer_width(band.width());
        let at = pos2(band.right() - w * shown, band.top());
        egui::Area::new(egui::Id::unique("queue-drawer")).order(egui::Order::Foreground).constrain(false).fixed_pos(at).show(ctx, |ui| {
            let frame = egui::Frame::new()
                .fill(p.bg.to_opaque())
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(egui::CornerRadius { nw: 12, sw: 12, ne: 0, se: 0 })
                .shadow(egui::Shadow { offset: [-6, 0], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.light() { 45 } else { 110 }) })
                .inner_margin(egui::Margin::same(12));
            frame.show(ui, |ui| {
                let inner = vec2(w - 24.0, (band.height() - 24.0).max(0.0));
                ui.set_min_size(inner);
                ui.set_max_size(inner);
                let room = ui.available_rect_before_wrap();
                let mut body = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::top_down(Align::Min)));
                body.set_clip_rect(room.expand(2.0).intersect(ui.clip_rect()));
                if self.side_party {
                    self.party_ui(&mut body);
                } else {
                    self.queue_ui(&mut body);
                }
                ui.allocate_rect(room, Sense::hover());
            });
        });
        // Escape, while nothing else is over it: not a menu opened from it (open now or
        // closed by this very Escape), nor a dialog drawn above it.
        if drawer_takes_escape(open, self.overlay_flags(), ctx) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
            close = true;
        }
        if close {
            self.show_queue = false;
            self.side_party = false;
            self.side_visit += 1;
        }
        if shown < 1.0 {
            ctx.request_repaint();
        }
    }

    /// The player bar's Audio popover: the equalizer's shape (the same as Settings →
    /// Playback → Equalizer, both changing the one setting), its ten bands and Reset;
    /// the device the sound plays through; and the audio delay of the Advanced tab.
    fn audio_popover(&mut self, ui: &mut Ui) {
        let p = pal();
        ui.set_width(372.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        ui.label(RichText::new("Equalizer").size(12.0).strong().color(p.dim));
        let now = crate::settings::eq_named(self.eq_on, &self.eq);
        let mut pick: Option<Option<[f32; 10]>> = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if chip(ui, "Off", now == "Off") {
                pick = Some(None);
            }
            for (name, shape) in crate::eq::PRESETS.iter().filter(|(n, _)| *n != "Flat") {
                if chip(ui, name, now == *name) {
                    pick = Some(Some(*shape));
                }
            }
            if now == "Custom" {
                chip(ui, "Custom", true);
            }
        });
        match pick {
            Some(None) => self.eq_on = false,
            Some(Some(shape)) => (self.eq, self.eq_on) = (shape, true),
            None => {}
        }
        if pick.is_some() {
            crate::eq::set(self.eq_on, &self.eq);
            self.eq_dirty = true;
        }
        // The bands, as Settings has them (dragging one turns the equalizer on).
        self.eq_bands(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Double-click a band to level it").size(11.0).color(p.dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if chip(ui, "Reset", false) {
                    self.eq = [0.0; 10];
                    crate::eq::set(self.eq_on, &self.eq);
                    self.eq_dirty = true;
                }
            });
        });
        self.keep_eq_when_settled(ui);

        ui.separator();
        ui.label(RichText::new("Output device").size(12.0).strong().color(p.dim));
        // (Listed as the popover opens and every few seconds while it's open, not
        // every frame.)
        let key = egui::Id::unique("audio-devices");
        let now_s = ui.input(|i| i.time);
        let listed = match ui.ctx().data(|d| d.get_temp::<(f64, Vec<String>)>(key)) {
            Some((at, names)) if now_s - at < 3.0 && now_s >= at => names,
            _ => {
                let names = crate::output::output_devices();
                ui.ctx().data_mut(|d| d.insert_temp(key, (now_s, names.clone())));
                names
            }
        };
        let chosen = crate::output::chosen_device();
        let wanted = config::load().output_device;
        let mut set: Option<String> = None;
        egui::ScrollArea::vertical().id_salt("audio-devices").max_height(150.0).show(ui, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            for row in device_rows(&chosen, &wanted, &listed) {
                let words = match &row.note {
                    Some(note) => format!("{}  \u{b7} {note}", row.label),
                    None => row.label.clone(),
                };
                // System default, lit only because the saved pick couldn't be opened, can
                // still be clicked: it forgets that pick (and its note).
                let forgets = row.name.is_empty() && !wanted.is_empty();
                if ui.add(egui::Button::selectable(row.on, words)).clicked() && (!row.on || forgets) {
                    set = Some(row.name.clone());
                }
            }
        });
        if let Some(name) = set {
            crate::output::choose_device(&name);
            config::update(|c| c.output_device = name.clone());
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Audio delay").size(12.0).strong().color(p.dim));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut delay = crate::output::EXTRA_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed);
                let slider = ui.add(egui::Slider::new(&mut delay, -300..=800).step_by(10.0).suffix(" ms"));
                if slider.changed() {
                    crate::output::EXTRA_DELAY_MS.store(delay, std::sync::atomic::Ordering::Relaxed);
                }
                if slider.drag_stopped() || slider.lost_focus() {
                    config::update(|c| c.sound_delay = delay);
                }
                slider.on_hover_text("Lyrics or video ahead of the sound (Bluetooth, a mixer)? Slide right.");
            });
        });
    }

    fn player_bar(&mut self, ui: &mut Ui) {
        let Some(player) = self.player.clone() else { return };
        // Friends' asks to listen along, and this noobify's own, over the page's middle
        // (the side panel open or not: the party's view, when it is, lists the asks too).
        let page_right = ui.ctx().data(|d| d.get_temp::<f32>(egui::Id::unique("queue-left"))).map_or(ui.max_rect().right(), |left| left - 12.0);
        // (Escape answers "Stay"/"Cancel" on an ask to leave or switch party only with
        // nothing else open over the app, and not while typing.)
        let esc_free = !self.any_overlay_open(ui.ctx()) && !ui.ctx().egui_wants_keyboard_input();
        along_requests(ui.ctx(), ui.max_rect(), page_right, esc_free);
        if self.bar_viz < 3 && !self.spectrum.is_empty() {
            // A faint wave (or row of bars) of the music along the bottom of the bar,
            // behind everything.
            let area = ui.max_rect().expand2(vec2(8.0, 6.0));
            let area = Rect::from_min_max(pos2(area.left(), area.top() + area.height() * 0.35), area.max);
            let ink = theme::VizInk::on(theme::viz_ground(self.cover_shown(ui.ctx()), true));
            // (A livelier one to try, `--bar-viz-lively`: see `livelier`.)
            let lively = bar_viz_lively();
            let values = |count: usize| {
                let v = mirrored(&self.spectrum, count);
                if lively { livelier(&v, self.beat) } else { v }
            };
            if self.bar_viz == 2 {
                draw_bar_bars(ui, area, &values((area.width() / 9.0) as usize), &ink);
            } else {
                let strength = if lively { 0.5 + 0.1 * self.beat } else { 0.5 };
                draw_wave(ui, area, area.bottom(), &values((area.width() / 7.0) as usize), strength, false, &ink);
            }
        }
        let ctx = ui.ctx().clone();
        let p = pal();
        // A guest of a listening party: its host controls repeat. (Asked before the
        // player's state is locked: see `along::share_playing`.)
        let party = crate::along::capability();
        let guest = !party.can(crate::along::Action::Repeat);
        let (cur, playing, loading, pos, (shuffle, smart), repeat, error, slow, length) = {
            let s = player.state.locked();
            (s.current().cloned(), s.playing, s.loading, s.position_ms(), (s.shuffle(), s.smart()), s.repeat, s.error.clone().filter(|_| !self.demo), s.slow.clone().filter(|_| s.loading), s.length_ms())
        };
        if playing {
            // Animate smoothly while the window can be seen; tick once a second otherwise.
            let lively = crate::lively(&ctx, self.calm);
            ctx.request_repaint_after(Duration::from_millis(if lively { 120 } else { 1000 }));
        }
        // (A song playing its music video's sound runs to the video's length.)
        let dur = if cur.is_some() { length } else { 0 };
        let chapters = cur.as_ref().map(|t| self.chapters_for(&ctx, t)).unwrap_or_default();
        // Previous and Next step through a video's chapters before leaving the video.
        let skip = |forward: bool| {
            let here = chapters.iter().rposition(|(ms, _)| *ms <= pos);
            match (forward, here) {
                (true, Some(i)) if i + 1 < chapters.len() => player.seek(chapters[i + 1].0),
                (true, _) => player.next(),
                // Early in a chapter goes back one; later on, restarts it.
                (false, Some(i)) if i > 0 || pos > 3000 => player.seek(chapters[if pos - chapters[i].0 > 3000 { i } else { i.saturating_sub(1) }].0),
                (false, _) => player.prev(),
            }
        };
        for act in keys::pressed(&ctx) {
            match act {
                Hot::PlayPause => player.toggle(),
                Hot::Next => skip(true),
                Hot::Prev => skip(false),
                Hot::Back5 => player.seek(pos.saturating_sub(5000)),
                Hot::Ahead5 if dur > 0 => player.seek((pos + 5000).min(dur.saturating_sub(1000))),
                Hot::Louder | Hot::Quieter => {
                    // From where it was before muting, so ↑ after M unmutes.
                    let step = if act == Hot::Louder { 0.05 } else { -0.05 };
                    let v = (self.muted.take().unwrap_or(self.volume) + step).clamp(0.0, 1.0);
                    self.volume = v;
                    player.set_volume(v);
                    config::update(|c| c.volume = v);
                }
                Hot::Mute => self.toggle_mute(&player),
                // (Nothing for a party's guest, as with repeat: see `PlayerHandle::cycle_shuffle`.)
                Hot::Shuffle if !party.can(crate::along::Action::Shuffle) => {}
                Hot::Shuffle => player.cycle_shuffle(),
                Hot::Repeat => {
                    if let Some(then) = repeat_after(repeat, guest) {
                        player.set_repeat(then);
                    }
                }
                Hot::Like => {
                    if let Some(t) = cur.clone() {
                        let liked = self.is_liked(&t.uri);
                        self.like(t, !liked);
                    }
                }
                Hot::Queue => {
                    // (From the party, to the queue.)
                    let open = !self.side_open() || self.side_party;
                    self.set_side(open);
                    self.side_party = false;
                    self.side_visit += 1;
                }
                _ => {}
            }
        }

        let full = ui.max_rect();
        let (mut open, mut to_page) = (None, false);
        // An error's "Report": the feedback form on it.
        let mut report: Option<String> = None;
        if let Some(e) = &error {
            crate::feedback::note(e);
        }
        // The transport controls own the middle (107 either side of centre); each side
        // block gets what is left of its half and sizes itself to that.
        let side = (full.width() / 2.0 - 107.0 - 10.0).max(120.0);
        // Wide, the song's block takes what the seek bar can spare, by the bar's width
        // alone (never by the song, so it doesn't jump from one song to the next): 368
        // costs the seek bar nothing, as the right-hand group is wider still and the
        // seek bar, centred, is held to the room on that side; past that the block grows
        // only as the seek bar reaches its longest (640: 320 a side, then its time (47
        // for "3:35") and 8 clear of the block, hence half the bar less 375), up to 420.
        let wide_w = (full.width() / 2.0 - 375.0).clamp(368.0, 420.0);
        // The right-hand group has only what the transport controls leave of the
        // bar's right half (they reach 107 past its centre, repeat's "1" a little
        // more), and gives up its lesser parts, as measured in the font in use,
        // until it fits: the YouTube note's words first, then the volume slider's
        // length, then the two labelled buttons' words, then the slider itself.
        let room = full.right() - (full.center().x + 107.0 + 14.0);
        let family = egui::TextStyle::Button.resolve(ui.style()).family;
        let pill_w = |words: &str| if words.chars().count() == 1 { 28.0 } else { ui.painter().layout_no_wrap(words.to_owned(), FontId::new(12.0, family.clone()), p.text).size().x + ui.spacing().button_padding.x * 2.0 + 1.0 };
        let note_w = |words: &str| ui.painter().layout_no_wrap(words.to_owned(), FontId::monospace(12.0), p.text).size().x;
        let in_party = crate::along::following().is_some() || crate::along::started();
        let party_words = if in_party { format!("\u{f0c0}{}{}", theme::gap(), crate::along::party_size().min(10)) } else { "\u{f0c0}".to_owned() };
        let queue_words = |words: bool| if words { format!("{}{}Queue", icons().queue, theme::gap()) } else { icons().queue.to_owned() };
        let lyrics_words = |words: bool| if words { format!("\u{f001}{}Lyrics", theme::gap()) } else { "\u{f001}".to_owned() };
        // Offline (see `net`), its chip takes the note's place: YouTube can't be asked anyway.
        let offline = crate::net::chip();
        let youtube_words = |words: bool| match offline {
            Some((said, _)) => Some(if words { format!("\u{f1eb}{}{said}", theme::gap()) } else { "\u{f1eb}".to_owned() }),
            None => crate::youtube::refused().then(|| if words { format!("\u{f071}{}YouTube limited", theme::gap()) } else { "\u{f071}".to_owned() }),
        };
        // Each item, the gaps between them (6) and the spaces added (4, 4 and 6).
        let need = |words: bool, note: bool, vol: f32| {
            let note = youtube_words(note).map_or(0.0, |w| note_w(&w) + 4.0 + 6.0);
            let vol = if vol > 0.0 { vol + 6.0 } else { 0.0 };
            // (The Audio button, 28, beside the volume.)
            pill_w(&queue_words(words)) + 6.0 + pill_w(&party_words) + 6.0 + if in_party { 28.0 + 6.0 } else { 0.0 } + 32.0 + 4.0 + 6.0 + note + 28.0 + 6.0 + vol + 32.0 + 6.0 + 6.0 + pill_w(&lyrics_words(words)) + 4.0
        };
        let note_words = need(true, true, 84.0) <= room;
        let words = need(true, note_words, 36.0) <= room;
        let vol_w = (room - need(words, note_words, 0.0) - 6.0).min(84.0);
        // On a wide bar the seek bar sits between the side blocks, both centred on the
        // bar's height, with its times clear of them. When that would leave it short, it
        // takes the bar's whole width on a line of its own, and the side blocks move up
        // into a shorter row above it.
        let cx = full.center().x;
        let times_w = ui.painter().layout_no_wrap(time(dur), FontId::monospace(12.0), p.text).size().x + 12.0 + 10.0;
        let seek_room = |left_w: f32, right_left: f32| 2.0 * ((cx - (full.left() + left_w + 8.0)).min(right_left - 8.0 - cx) - times_w);
        let right_need = need(words, note_words, if vol_w >= 36.0 { vol_w } else { 0.0 });
        let compact = full.width() < 1160.0 || seek_room(wide_w, full.right() - right_need) < 240.0;
        // Compact, on its own row, it has what is left of its half, up to 326.
        let left_w = if compact { side.min(326.0) } else { wide_w };
        let (row, art) = if compact { (full.with_max_y(full.top() + 40.0), 40.0) } else { (full, 58.0) };
        let mut right_left = full.right() - right_need;
        // Save and download follow the title; download goes when room is very short.
        let actions = if left_w >= 250.0 { 2.0 } else { 1.0 };
        // The song's ⋯ is always there, but for a bar with no room for a title beside it.
        let more_w = bar_more(left_w);
        let name_w = (left_w - art - 18.0 - actions * 32.0 - more_w).max(40.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| ui.horizontal_centered(|ui| {
            ui.allocate_ui_with_layout(vec2(left_w, row.height()), Layout::left_to_right(Align::Center), |ui| {
                ui.set_width(left_w);
                let Some(t) = &cur else {
                    match &error {
                        Some(e) => {
                            ui.colored_label(theme::danger(), crate::said::short(e, "YouTube"));
                            if report_link(ui) {
                                report = Some(e.clone());
                            }
                        }
                        None => {
                            ui.label(RichText::new("Nothing playing").color(p.dim));
                        }
                    }
                    return;
                };
                // The cover and the title open the song's own page (and close it again).
                let on_page = matches!(self.nav, Some(Nav::NowPlaying));
                let page_hint = if on_page { "Close the song's page" } else { "Open the song's page: cover, lyrics and video" };
                let (rect, cover_resp) = ui.allocate_exact_size(vec2(art, art), Sense::click());
                // (A song that came without a cover shows the one looked up for it.)
                let found = self.big_art.as_ref().filter(|(uri, _)| *uri == t.uri).map(|(_, url)| url.as_str());
                cover(ui, rect, t.art.as_deref().or(found), 3.0, &t.album, Kind::Album);
                // Right-click either for everything else that can be done with the song.
                let liked = self.is_liked(&t.uri);
                let mut song_pick = None;
                let cover_resp = cover_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(page_hint);
                to_page = cover_resp.clicked();
                if let Some(a) = chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, "bar-cover", Chrome { on: Some(&cover_resp), ..Default::default() }) {
                    song_pick = Some(a);
                }
                ui.add_space(4.0);
                ui.vertical(|ui| {
                    ui.set_max_width(name_w);
                    ui.set_min_width(name_w);
                    ui.add_space(((row.height() - 36.0) / 2.0 - 1.0).max(0.0));
                    // A cut-off title shows in full almost at once on hover (the cover keeps
                    // the hint of what a click does). Short of room, what is only about the
                    // upload goes first, then the title ends after a whole word (`fit_title`).
                    let name = |s: &str| RichText::new(s).size(14.0).strong().family(theme::bold());
                    let shown = fit_title(&t.name, name_w, |s| egui::WidgetText::from(name(s)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::FontSelection::Default).size().x);
                    let title = ui.add(Label::new(name(&shown)).truncate().show_tooltip_when_elided(false).sense(Sense::click()));
                    full_soon(ui, &title, shown != t.name, &t.name);
                    if crate::offscreen() {
                        *BAR_TITLE.lock().unwrap() = Some(title.rect.center());
                    }
                    let title = title.on_hover_cursor(egui::CursorIcon::PointingHand);
                    to_page |= title.clicked();
                    if let Some(a) = chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, "bar-title", Chrome { on: Some(&title), ..Default::default() }) {
                        song_pick = Some(a);
                    }
                    // A song taking long to start says so, and why, until it starts or is
                    // given up on (see `player::Cmd::Overdue`).
                    let text = match (&error, &slow) {
                        (Some(e), _) => RichText::new(crate::said::short(e, "YouTube")).size(12.0).color(theme::danger()),
                        (None, Some(why)) => RichText::new(format!("Still loading: {why}")).size(12.0).color(p.accent2),
                        (None, None) => RichText::new(&t.artists).size(12.0).color(p.dim),
                    };
                    // The artist, then the album: each leads to its own page.
                    let album = Some(&t.album).filter(|_| error.is_none() && !t.album_id.is_empty());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        let whole = ui.available_width();
                        let by = ui.scope(|ui| {
                            // The artist keeps at least half the line when there is an album too.
                            // (An error leaves room for its "Report" after it.)
                            let room = if album.is_some() { whole * 0.55 } else if error.is_some() { (whole - 52.0).max(40.0) } else { whole };
                            ui.set_max_width(room);
                            // Several artists, each with a page: each name is its own link.
                            if error.is_none() && slow.is_none() && each_linked(&t.credits) {
                                let names = t.credits.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
                                let wide = ui.painter().layout_no_wrap(names, FontId::proportional(12.0), p.dim).size().x;
                                let (line, _) = ui.allocate_exact_size(vec2(wide.min(room), 16.0), Sense::hover());
                                if let Some(nav) = name_links(ui, line, &t.credits, 12.0, "bar", &t.uploader) {
                                    open = Some(nav);
                                }
                                return None;
                            }
                            Some(ui.add(Label::new(text).truncate().sense(Sense::click())))
                        });
                        if by.inner.is_some_and(|by| uploaded_by(by, &t.uploader).on_hover_cursor(egui::CursorIcon::PointingHand).clicked()) && !t.artists.is_empty() {
                            open = Some(artist_nav(t));
                        }
                        if let Some(e) = &error {
                            ui.add_space(8.0);
                            if report_link(ui) {
                                report = Some(e.clone());
                            }
                        }
                        // Another upload standing in for YouTube's while it limits noobify:
                        // said, so what's heard isn't taken for the song's own.
                        // (The song playing may go on from SoundCloud's after YouTube is back.)
                        if let Some(from) = crate::standin::heard_from(t).or_else(|| crate::youtube::stood_in(t).then_some("SoundCloud")).filter(|_| error.is_none()) {
                            ui.add(Label::new(RichText::new(format!(" · from {from}")).size(12.0).color(p.accent2)).selectable(false)).on_hover_text(format!("YouTube is limiting noobify, so this is the very same song from {from}. Once YouTube is back, the next time it plays it's YouTube's."));
                        }
                        if let Some(album) = album {
                            let link = ui.add(Label::new(RichText::new(format!(" · {album}")).size(12.0).color(p.dim)).truncate().sense(Sense::click()));
                            if link.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Go to the album {album}")).clicked() {
                                open = Some(Nav::Album(t.album_id.clone()));
                            }
                        }
                    });
                });
                // What can be done with this song sits with the song: like it, or put it
                // in a playlist.
                ui.spacing_mut().item_spacing.x = 0.0;
                {
                    let (spot, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                    let spot = snap(ui, spot);
                    // (Always there, larger than a row's, and saying its shortcut.)
                    if let Some(a) = chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, "bar", Chrome { heart: Some(spot), always: true, heart_size: Some(15.0), keys: Some(Hot::Like), ..Default::default() }) {
                        song_pick = Some(a);
                    }
                    // Everything else that can be done with it, a click away: its menu.
                    if more_w > 0.0 {
                        let (spot, _) = ui.allocate_exact_size(vec2(more_w, 32.0), Sense::hover());
                        if let Some(picked) = song_chrome(ui, &Site::on(Surface::MiniPlayer), t, liked, &self.playlists, "bar", Chrome { more: Some(snap(ui, spot)), always: true, ..Default::default() }) {
                            self.carry_out(&ui.ctx().clone(), picked);
                        }
                    }
                    if let Some(act) = song_pick.take() {
                        self.song_act(&ui.ctx().clone(), act);
                    }
                    // (None for a file of the listener's own: it is one already, and its
                    // menu has no Download either. It failed after the Save dialog.)
                    if actions < 2.0 || !exports_as_file(&t.uri) {
                        return;
                    }
                    // And out of noobify altogether, as a file.
                    let save = ctl(ui, "\u{f019}", 14.0, theme::quiet(0.6), "Download this song as a file");
                    let mut kind = None;
                    // Above the bar, from the button's left edge.
                    egui::Popup::menu(&save)
                        .align(egui::RectAlign::TOP_START)
                        .align_alternatives(&[egui::RectAlign::TOP_END])
                        .gap(6.0)
                        .frame(popover_frame())
                        .show(|ui| kind = export_choices(ui));
                    if let Some(kind) = kind {
                        self.export(&ui.ctx().clone(), t.clone(), kind);
                    }
                }
            });
            // Wide: centred on the bar's height, as the song on the left is. Compact: on
            // the row above the whole-width seek bar.
            let line = Rect::from_min_max(pos2(full.left() + left_w + 8.0, row.top()), pos2(full.right(), row.bottom()));
            right_left = ui.scope_builder(egui::UiBuilder::new().max_rect(line).layout(Layout::right_to_left(Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // The two labelled buttons open the two views beside the page: the
                // side panel (queue, For You, recent) and Now Playing.
                let queue_words = queue_words(words);
                let queue_shown = self.side_open() && !self.side_party;
                let queue = ui.scope(|ui| pill(ui, &queue_words, queue_shown, &keys::hint(if queue_shown { "Hide the queue, For You and Recent" } else { "Show the queue, For You and Recent" }, Hot::Queue)));
                // (What the tour lights for For You while the side panel is closed.)
                crate::tour::mark(ui, "queue-button", queue.response.rect);
                if queue.inner {
                    self.set_side(!queue_shown);
                    self.side_party = false;
                    self.side_visit += 1;
                }
                // Beside it, the listening party, in the same panel: lit while in one,
                // with how many are in it.
                let party_shown = self.side_open() && self.side_party;
                let hint = match (in_party, crate::along::following().is_some()) {
                    (false, _) => "Listening party: listen together with friends, in time, and share a queue".to_owned(),
                    (true, true) => format!("You're in a listening party ({} in it). Click to see who's here", crate::along::party_size().min(10)),
                    (true, false) => format!("You're hosting a listening party ({} in it). Click to see who's here", crate::along::party_size().min(10)),
                };
                let party = ui.scope(|ui| pill(ui, &party_words, in_party || party_shown, &hint));
                crate::tour::mark(ui, "party", party.response.rect);
                // Friends asking to join, while the party's view is shut: counted on it.
                let asking = crate::along::requests().len();
                if asking > 0 && !party_shown {
                    let at = party.response.rect.right_top() + vec2(-3.0, 3.0);
                    ui.painter().circle(at, 7.5, p.accent, Stroke::new(1.5, p.bg.to_opaque()));
                    ui.painter().text(at, Align2::CENTER_CENTER, asking.to_string(), FontId::new(10.0, theme::bold()), p.on_accent());
                }
                if party.inner {
                    if party_shown {
                        self.close_party_view();
                    } else {
                        // Opened over the queue, it goes back to it when closed.
                        self.queue_under_party = queue_shown;
                        self.set_side(true);
                        self.side_party = true;
                    }
                    self.side_visit += 1;
                }
                // In a party, reacting to the song (see `reactions`).
                if in_party {
                    let button = react_button(ui);
                    if party_shows("react") {
                        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&button));
                    }
                    crate::reactions::picker(&button);
                }
                if ctl(ui, "\u{f066}", 14.0, p.dim, "Mini player: a small window that stays on top").clicked() {
                    self.set_mini(&ctx, true);
                }
                ui.add_space(4.0);
                // While YouTube refuses this computer: said, and what noobify does about it.
                // Clicked, it checks at once whether YouTube answers again.
                // Offline instead, the chip says so; working offline, it opens Settings,
                // where that is turned off.
                if let (Some(words), Some((_, hint))) = (youtube_words(note_words), offline) {
                    let working = crate::net::state() == crate::net::State::WorkingOffline;
                    let chip = ui.add(Label::new(RichText::new(words).size(12.0).monospace().color(p.accent2)).selectable(false).sense(Sense::click()));
                    let chip = if working { chip.on_hover_cursor(egui::CursorIcon::PointingHand) } else { chip };
                    if chip.on_hover_text(hint).clicked() && working {
                        self.open(&ctx, Nav::Settings);
                    }
                    ui.add_space(4.0);
                } else if let Some(words) = youtube_words(note_words) {
                    let checking = crate::limits::YOUTUBE.check() == Some(crate::limits::Check::Checking);
                    let words = if checking { words.replace("YouTube limited", "Checking\u{2026}") } else { words };
                    let chip = ui.add(Label::new(RichText::new(words).size(12.0).monospace().color(p.accent2)).selectable(false).sense(Sense::click()));
                    if chip.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(youtube_limit_hint()).clicked() {
                        crate::limits::YOUTUBE.try_now();
                    }
                    // (So "YouTube is back" is said when it is.)
                    ctx.request_repaint_after(Duration::from_secs(3));
                    ui.add_space(4.0);
                }
                // Beside the volume, the sound itself: the equalizer, the device it
                // plays through and its delay, in a popover above the bar.
                {
                    let (rect, audio) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
                    let rect = snap(ui, rect);
                    crate::tour::mark(ui, "audio", rect);
                    paint_ctl(ui, rect, &audio, "\u{f1de}", 14.0, if self.eq_on { p.accent2 } else { p.dim });
                    let audio = hover(audio.on_hover_cursor(egui::CursorIcon::PointingHand), "Audio: equalizer, output device and delay");
                    egui::Popup::menu(&audio)
                        .align(egui::RectAlign::TOP_END)
                        .align_alternatives(&[egui::RectAlign::TOP_START])
                        .gap(6.0)
                        .frame(popover_frame())
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| self.audio_popover(ui));
                }
                // The volume slider takes what is left (see `need` above), and goes
                // when that is too little to use.
                if vol_w >= 36.0 {
                    let (rect, vol) = ui.allocate_exact_size(vec2(vol_w, 16.0), Sense::click_and_drag());
                    let vol = hover(vol, "Volume\t↑↓ or scroll");
                    if let Some(v) = paint_bar(ui, rect, &vol, self.volume, p.accent2, &[]) {
                        self.volume = v;
                        self.muted = None;
                        player.set_volume(v);
                    }
                    // The wheel over the bar: 5% a notch, up for louder. (Read from the
                    // wheel's own events: the scroll delta is sped up for long lists.)
                    let wheel: f32 = if vol.hovered() {
                        ui.input(|i| {
                            i.events
                                .iter()
                                .map(|e| match e {
                                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 50.0,
                                    egui::Event::MouseWheel { delta, .. } => delta.y.signum(),
                                    _ => 0.0,
                                })
                                .sum()
                        })
                    } else {
                        0.0
                    };
                    if wheel != 0.0 {
                        let v = (self.volume + wheel * 0.05).clamp(0.0, 1.0);
                        self.volume = v;
                        self.muted = None;
                        player.set_volume(v);
                        config::update(|c| c.volume = v);
                    }
                    if vol.drag_stopped() || vol.clicked() {
                        let v = self.volume;
                        config::update(|c| c.volume = v);
                    }
                }
                let icon = match self.volume {
                    v if v <= 0.001 => icons().volume_off,
                    v if v < 0.5 => icons().volume_low,
                    _ => icons().volume,
                };
                if ctl(ui, icon, 16.0, p.dim, &keys::hint("Mute", Hot::Mute)).clicked() {
                    self.toggle_mute(&player);
                }
                // (Leaving or ending a party is in its view, by the party button; asking
                // to be let in is said, with Cancel, over the bar: see `along_requests`.)
                // The way into the big view (cover, lyrics, visualiser, song details) is the
                // one labelled button here, nearest the transport controls.
                ui.add_space(6.0);
                let big = matches!(self.nav, Some(Nav::NowPlaying));
                let now_playing = ui.scope(|ui| pill(ui, &lyrics_words(words), big, &keys::hint("Now playing: cover, lyrics, visualizer and song details", Hot::NowPlaying)));
                crate::tour::mark(ui, "now-playing", now_playing.response.rect);
                if now_playing.inner {
                    if big { self.go_back(&ctx) } else { self.open(&ctx, Nav::NowPlaying) }
                }
            }).response.rect.left();
        }));

        // Transport controls, placed on the bar's true centre so they never drift
        // with the width of the blocks either side.
        // A row of controls with clear air between it and the seek bar below.
        let y = full.top() + 19.0;
        let at = |dx: f32, size: f32| snap(ui, Rect::from_center_size(pos2(cx + dx, y), vec2(size, size)));
        let dot = |ui: &Ui, dx: f32, color: Color32| {
            ui.painter().circle_filled(pos2(cx + dx, y + 14.0), 1.6, color);
        };
        // Off, shuffle, smart shuffle (shuffle with songs like the list mixed in), off:
        // smart shuffle wears a sparkle.
        let said = match (shuffle, smart) {
            (false, _) => "Shuffle is off. Click for shuffle",
            (true, false) => "Shuffle is on. Click for smart shuffle",
            (true, true) => "Smart shuffle is on: songs like this list mixed in. Click to turn shuffle off",
        };
        let rect = at(-92.0, 30.0);
        let guest = !party.can(crate::along::Action::Shuffle);
        if guest {
            // Greyed out, and nothing on a click, as repeat is: the guest's own shuffle
            // is kept for after.
            let resp = ui.interact(rect, ui.scope_id().with("shuffle"), Sense::hover());
            icon_at(ui, rect.center(), icons().shuffle, 14.0, p.dim.gamma_multiply(0.45));
            hover(resp, "The host controls shuffle in this party");
        } else if ctl_at(ui, rect, "shuffle", icons().shuffle, 14.0, if shuffle { p.accent } else { p.dim }, &keys::hint(said, Hot::Shuffle)).clicked() {
            player.cycle_shuffle();
        }
        if smart && !guest {
            icon_at(ui, rect.center() + vec2(9.0, -8.0), SPARKLE, 9.0, p.accent);
        }
        if shuffle && !guest {
            dot(ui, -92.0, p.accent);
        }
        if ctl_at(ui, at(-48.0, 32.0), "prev", icons().prev, 16.0, p.text, &keys::hint("Previous", Hot::Prev)).clicked() {
            skip(false);
        }
        let play = at(0.0, 36.0);
        let resp = ui.interact(play, ui.scope_id().with("play"), Sense::click());
        let glyph = if loading { PlayGlyph::Loading } else if playing { PlayGlyph::Pause } else { PlayGlyph::Play };
        paint_play(ui, play, &resp, glyph);
        if hover(resp, &keys::hint(if playing { "Pause" } else { "Play" }, Hot::PlayPause)).clicked() {
            player.toggle();
        }
        if ctl_at(ui, at(48.0, 32.0), "next", icons().next, 16.0, p.text, &keys::hint("Next", Hot::Next)).clicked() {
            skip(true);
        }
        let (color, hint) = match repeat {
            Repeat::Off => (p.dim, "Repeat: off"),
            Repeat::All => (p.accent, "Repeat: all"),
            Repeat::Track => (p.accent, "Repeat: this song only"),
        };
        let guest = !party.can(crate::along::Action::Repeat);
        match repeat_after(repeat, guest) {
            // Greyed out, and nothing on a click: the guest's own repeat is kept for after.
            None => {
                let rect = at(92.0, 30.0);
                let resp = ui.interact(rect, ui.scope_id().with("repeat"), Sense::hover());
                icon_at(ui, rect.center(), icons().repeat, 14.0, p.dim.gamma_multiply(0.45));
                hover(resp, "The host controls repeat in this party");
            }
            Some(then) => {
                if ctl_at(ui, at(92.0, 30.0), "repeat", icons().repeat, 14.0, color, &keys::hint(hint, Hot::Repeat)).clicked() {
                    player.set_repeat(then);
                }
            }
        }
        if repeat != Repeat::Off && !guest {
            dot(ui, 92.0, p.accent);
        }
        if repeat == Repeat::Track && !guest {
            ui.painter().text(pos2(cx + 103.0, y - 8.0), Align2::CENTER_CENTER, "1", FontId::proportional(10.0), p.accent);
        }

        // Seek bar with the elapsed and total time either side.
        // Wide: between the side blocks as drawn, its times clear of both. Compact: the
        // whole line.
        let width = if compact { full.width() - 2.0 * 52.0 } else { seek_room(left_w, right_left).clamp(160.0, 640.0) };
        let track = Rect::from_center_size(pos2(cx, full.bottom() - 9.0), vec2(width, 16.0));
        let seek = ui.interact(track, ui.scope_id().with("seek"), Sense::click_and_drag());
        let frac = self.seeking.unwrap_or(if dur == 0 { 0.0 } else { pos as f32 / dur as f32 });
        // A video's chapters: a notch at each start after the first.
        let marks: Vec<f32> = if dur == 0 { Vec::new() } else { chapters.iter().skip(1).map(|(ms, _)| *ms as f32 / dur as f32).collect() };
        let picked = paint_bar(ui, track, &seek, frac, p.accent, &marks);
        if picked.is_some() && dur > 0 {
            // The jump is in the song the drag began on, not one that came on since.
            if self.seeking.is_none() {
                ui.data_mut(|d| d.insert_temp(seek.id, player.load_number()));
            }
            self.seeking = picked;
        }
        if seek.drag_stopped() || seek.clicked() {
            if let Some(f) = self.seeking.take() {
                let load = ui.data(|d| d.get_temp(seek.id)).unwrap_or_else(|| player.load_number());
                player.seek_in(load, (f * dur as f32) as u32);
            }
        }
        // The chapter's name under the pointer.
        if dur > 0 && !chapters.is_empty() {
            if let Some(at) = seek.hover_pos() {
                let ms = ((at.x - track.left()) / track.width()).clamp(0.0, 1.0) * dur as f32;
                if let Some((start, name)) = chapters.iter().rev().find(|(start, _)| *start as f32 <= ms) {
                    seek.clone().on_hover_text_at_pointer(format!("{name}  ·  {}", time(*start)));
                }
            }
        }
        let font = FontId::monospace(12.0);
        let elapsed = time((frac * dur as f32) as u32);
        ui.painter().text(track.left_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, elapsed, font.clone(), p.dim);
        ui.painter().text(track.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, time(dur), font, p.dim);

        if to_page {
            if matches!(self.nav, Some(Nav::NowPlaying)) { self.go_back(&ctx) } else { self.open(&ctx, Nav::NowPlaying) }
        }
        if let Some(nav) = open {
            self.open(&ctx, nav);
        }
        if let Some(error) = report {
            self.open_feedback(Some(&error));
        }
    }

    /// Right-hand tile: what is playing and what is next, or what was played recently.
    /// Switches the colour theme and redraws everything in it.
    pub(crate) fn set_theme(&mut self, ctx: &egui::Context, theme: u8) {
        // (The listener's accent goes with them to the new theme; colours picked
        // over the old one do not: see `ThemeOverrides::on_new_theme`.)
        config::update(|c| {
            if c.theme != theme {
                c.theme_colors = c.theme_colors.on_new_theme();
            }
            c.theme = theme;
        });
        self.settings.theme_changed();
        self.retheme(ctx);
    }

    /// Redraws everything in the theme and colours saved.
    pub(crate) fn retheme(&mut self, ctx: &egui::Context) {
        self.show_theme_colors(ctx, config::load().theme_colors);
    }

    /// Redraws everything in the saved theme with `colors` laid over it: the saved
    /// ones, or ones being picked in Settings and not saved yet. Asked for again
    /// before it is worked out (a colour dragged to), only the last is.
    pub(crate) fn show_theme_colors(&mut self, ctx: &egui::Context, colors: theme::ThemeOverrides) {
        static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let mine = ASKED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        self.art_for.clear(); // the cover backdrop is mixed with the theme's colours
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        crate::pool::spawn(move || {
            if let Some(rice) = if_newest(&ASKED, mine, || theme::compute_with(&colors)) {
                let _ = tx.send(crate::Msg::Rice(rice));
                ctx.request_repaint();
            }
        });
    }

    /// The round swatch in the title bar: click it for every theme one click away,
    /// or press Ctrl+T to step to the next one.
    fn theme_switcher(&mut self, ui: &mut Ui) {
        let p = pal();
        let now = config::load().theme;
        // A disc split between a theme's two accents, ringed in its background.
        let disc = |ui: &Ui, at: egui::Pos2, r: f32, theme: u8| {
            let (bg, a, b) = theme::swatch(theme);
            let painter = ui.painter();
            painter.circle_filled(at, r, bg);
            painter.with_clip_rect(Rect::from_min_max(pos2(at.x - r, at.y - r), pos2(at.x, at.y + r))).circle_filled(at, r - 2.0, a);
            painter.with_clip_rect(Rect::from_min_max(pos2(at.x, at.y - r), pos2(at.x + r, at.y + r))).circle_filled(at, r - 2.0, b);
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
        let resp = hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), &keys::hint("Theme", Hot::Theme));
        if resp.hovered() || popup_open_for(&resp) {
            ui.painter().rect_filled(rect, 6.0, p.hover);
        }
        disc(ui, rect.center(), 8.0, now);
        let mut pick = None;
        right_popover(&resp).show(|ui| {
            ui.set_min_width(170.0);
            for i in theme::LISTED {
                let t = theme::theme(i);
                let (row, hit) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::click());
                let mut hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                if let Some(why) = theme::unavailable(i) {
                    hit = hit.on_hover_text(why);
                }
                let on = now == i;
                if hit.hovered() || on {
                    ui.painter().rect_filled(row, 5.0, if on { p.accent.gamma_multiply(0.22) } else { p.hover });
                }
                disc(ui, pos2(row.left() + 17.0, row.center().y), 9.0, i);
                ui.painter().text(pos2(row.left() + 36.0, row.center().y), Align2::LEFT_CENTER, t.name, FontId::proportional(13.0), if on { p.accent } else { p.text });
                if hit.clicked() {
                    pick = Some(i);
                }
            }
        });
        if keys::hit(ui.ctx(), Hot::Theme) {
            pick = Some(theme::next(now));
        }
        if let Some(theme) = pick {
            let ctx = ui.ctx().clone();
            self.set_theme(&ctx, theme);
        }
    }

    /// The side panel (the queue, or the party's view) is on screen: asked for, and
    /// either beside the page or, on a narrow window, asked for there as its drawer.
    pub(crate) fn side_open(&self) -> bool {
        side_open(self.show_queue, self.queue_drawer, self.queue_narrow)
    }

    /// Opens or closes the side panel, as asked by the user: opened on a narrow window,
    /// it is the drawer that was asked for.
    fn set_side(&mut self, open: bool) {
        self.show_queue = open;
        self.queue_drawer = open && self.queue_narrow;
    }

    /// Closes the party's view of the side panel: back to the queue if it was open under
    /// the party, else the panel goes.
    fn close_party_view(&mut self) {
        if self.queue_under_party {
            self.side_party = false;
        } else {
            self.show_queue = false;
        }
        self.queue_under_party = false;
    }

    /// The side panel as the listening party: who is in it (the host first, then the
    /// others in the order they came), inviting someone and those asking to join; its
    /// menu (⋯) has what is beside the point (its settings, for its host, and leaving
    /// it to an heir), and its foot, always in sight under the list, ending it (its
    /// host's) or leaving it (a listener's). Outside a party, starting one.
    fn party_ui(&mut self, ui: &mut Ui) {
        use crate::stats_card::Did;
        let p = pal();
        crate::reactions::panel(ui.ctx(), ui.max_rect().intersect(ui.clip_rect()));
        let following = crate::along::following().is_some();
        let in_party = following || crate::along::started();
        let hosting = in_party && !following;
        let party = crate::along::party();
        // The settings are the host's, and only while there is a party.
        if party_shows("settings") && hosting {
            self.party_settings = true;
        }
        self.party_settings &= hosting;
        // The heading, the menu and the close button in one row, as the queue's tabs are.
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let close = Rect::from_center_size(pos2(row.right() - 11.0, row.center().y), vec2(22.0, 22.0));
        let hint = if self.queue_under_party { "Close the party view and go back to the queue. The party button in the player bar brings it back." } else { "Hide this panel. The party button in the player bar brings it back." };
        if ctl_at(ui, close, "side-close", "\u{f00d}", 13.0, p.dim, hint).clicked() {
            self.close_party_view();
        }
        if self.party_settings {
            let back = Rect::from_center_size(pos2(row.left() + 11.0, row.center().y), vec2(22.0, 22.0));
            if ctl_at(ui, back, "party-back", theme::icons().back, 13.0, p.dim, "Back to the party").clicked() {
                self.party_settings = false;
            }
            ui.painter().text(pos2(back.right() + 6.0, row.center().y), Align2::LEFT_CENTER, "Party settings", FontId::new(15.0, theme::bold()), p.text);
            ui.add_space(8.0);
            if let Some(text) = party_settings_ui(ui) {
                self.toast = Some((std::time::Instant::now(), text));
            }
            return;
        }
        // Headed by the party's own name, when it has one (see `along::room_name`).
        let heading = party.as_ref().and_then(|p| p.title.clone()).unwrap_or_else(|| "Listening party".to_owned());
        if in_party {
            // Its menu only when there is anything in it: a listener's has nothing.
            let items = party_menu(hosting, crate::along::heir().map(|h| h.name).as_deref());
            let more = Rect::from_center_size(pos2(close.left() - 15.0, row.center().y), vec2(22.0, 22.0));
            party_heading(ui, row, &heading, crate::along::party_size().min(10), if items.is_empty() { close.left() } else { more.left() });
            if !items.is_empty() {
                let menu = ctl_at(ui, more, "party-menu", crate::songs::MORE, 14.0, p.dim, if items.len() > 1 { "Party settings, leaving the party" } else { "Party settings" });
                if party_shows("menu") {
                    egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&menu));
                }
                let mut picked = None;
                egui::Popup::menu(&menu).align(egui::RectAlign::BOTTOM_END).show(|ui| {
                    ui.set_width(180.0);
                    for item in &items {
                        if party_menu_item(ui, item) {
                            picked = Some(item.does);
                            ui.close();
                        }
                    }
                });
                if let Some(does) = picked {
                    self.party_does(does);
                }
            }
        } else {
            line_in(ui, Rect::from_min_max(row.min, pos2(close.left() - 6.0, row.max.y)), &heading, FontId::new(15.0, theme::bold()), p.text);
        }
        ui.add_space(12.0);
        let mut said = None;
        if !in_party {
            if crate::along::knocking() {
                ui.label(RichText::new("Asking your friend to let you in. You join as soon as they accept.").color(p.dim));
                ui.add_space(10.0);
                if pill(ui, "Stop asking", false, "Don't wait for an answer") {
                    crate::along::stop_knocking();
                }
                return;
            }
            ui.label(RichText::new("Start a party").strong().family(theme::bold()).size(14.0));
            ui.add_space(4.0);
            ui.label(RichText::new("Friends you invite hear what you play, in time with you, and add songs to the queue. They need noobify; the invite offers it to them.").size(13.0).color(p.dim));
            ui.add_space(10.0);
            // A name for it, if they like (none needed to start one), and the button
            // that starts it. Offline (see `net`), no party starts: it needs the internet.
            if party_start_ui(ui, crate::net::up()) {
                said = Some(invite(ui.ctx(), true));
            }
            self.past_parties_ui(ui);
        } else {
            // (An older host doesn't say who is in its party: only how many.)
            let named = party.is_some();
            let party = party.unwrap_or_else(|| crate::along::Party { host: crate::along::Member { id: crate::along::HOST.into(), name: "Your friend".into(), ..Default::default() }, unnamed: crate::along::party_size().saturating_sub(1), ..Default::default() });
            // Its foot stays in sight, at the view's own foot: the list scrolls over it.
            let foot = party_foot(hosting);
            let foot_clicked = party_list_over_foot(ui, ("party", self.side_visit), &foot, |ui| {
                member_row(ui, &party.host, true, party.me == party.host.id, false);
                for m in &party.members {
                    member_row(ui, m, false, party.me == m.id, hosting);
                }
                // Older noobifys in the party, which don't say who they are.
                if party.unnamed > 0 {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                    let n = party.unnamed;
                    let words = if named { format!("+{n} on an older noobify") } else { format!("{n} listening along, you among them") };
                    text_in(ui, Rect::from_min_max(pos2(rect.left() + 47.0, rect.top()), rect.max), &words, 12.5, p.dim);
                }
                // Inviting reads as adding to the list.
                if crate::along::party_size() < 10 && invite_row(ui, "Invite someone") {
                    said = Some(invite(ui.ctx(), hosting));
                }
                // Those asking to join, for the host to let in or not.
                let asks = if hosting { crate::along::requests() } else { Vec::new() };
                if !asks.is_empty() {
                    ui.add_space(12.0);
                    ui.label(RichText::new("Asking to join").strong().family(theme::bold()));
                    ui.add_space(4.0);
                    for r in &asks {
                        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                        // (A knock's name is only what their noobify says: said so on hover.)
                        row.on_hover_text(r.who());
                        // A new one glows a moment, as its card over the player bar does.
                        let lit = ask_lit(ui.ctx(), r.seq);
                        if lit > 0.0 {
                            ui.painter().rect_filled(rect, 8.0, p.accent.gamma_multiply(0.22 * lit));
                        }
                        let mark = Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(32.0, 32.0));
                        avatar(ui, mark, &r.name);
                        let mut buttons = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(rect.left(), rect.top() + 8.0), pos2(rect.right(), rect.bottom() - 8.0))).layout(Layout::right_to_left(Align::Center)));
                        buttons.spacing_mut().item_spacing.x = 6.0;
                        // Round buttons, so the name has the row's width.
                        if pill(&mut buttons, "\u{f00d}", false, "Decline: they aren't told why") {
                            crate::along::answer(r, false);
                        }
                        if pill(&mut buttons, "\u{f00c}", true, "Accept: they hear what you play, and can add songs to the queue") {
                            crate::along::answer(r, true);
                        }
                        let text = Rect::from_min_max(pos2(mark.right() + 10.0, rect.top()), pos2(buttons.min_rect().left() - 6.0, rect.bottom()));
                        let mid = rect.center().y;
                        font_in(ui, Rect::from_min_max(pos2(text.left(), mid - 17.0), pos2(text.right(), mid - 1.0)), &r.name, FontId::new(14.0, theme::bold()), p.text);
                        text_in(ui, Rect::from_min_max(pos2(text.left(), mid + 1.0), pos2(text.right(), mid + 17.0)), if r.by_discord() { "asks on Discord" } else { "wants to join" }, 12.0, p.dim);
                    }
                }
                // Who steers it, for those it isn't theirs to change (its host has it in
                // the party's settings).
                if !hosting && !party.open {
                    ui.add_space(14.0);
                    ui.label(RichText::new("Everyone can add songs; the host skips, pauses and changes the order.").size(12.0).color(p.dim));
                }
            });
            if foot_clicked {
                self.party_does(foot.does);
            }
            // A member's stats card, if one is open, beside their row.
            match crate::member_stats::show(ui.ctx(), &party) {
                Some(Did::Go(nav)) => {
                    self.open(ui.ctx(), nav);
                }
                // A song of theirs played, their album opened: as on the Stats page.
                Some(Did::Play(song)) => self.play_named(ui.ctx(), song),
                Some(Did::Album(artist, album)) => self.open_album_named(ui.ctx(), artist, album),
                // Their songs and this listener's, blended, at the end of the queue.
                // (What goes, and what is said of it: see `member_stats::blend_to_queue`.)
                Some(Did::Blend(songs)) => {
                    if let Some(player) = &self.player {
                        let mut last = crate::member_stats::LAST_BLEND.lock().unwrap();
                        let (go, words) = crate::member_stats::blend_to_queue(songs, crate::along::host_takes_songs(), &mut last, std::time::Instant::now(), crate::along::can_ask);
                        drop(last);
                        if !go.is_empty() {
                            player.enqueue_all(go);
                        }
                        said = Some(words);
                    }
                }
                // (The rest is the card's own, done there: see `member_stats::show`.)
                Some(_) | None => {}
            }
        }
        if let Some(text) = said {
            self.toast = Some((std::time::Instant::now(), text));
        }
    }

    /// Does what a line of the party view's menu, or its foot, was clicked for.
    fn party_does(&mut self, does: PartyDoes) {
        match does {
            PartyDoes::Settings => self.party_settings = true,
            PartyDoes::HandOver => crate::along::hand_over(),
            PartyDoes::Leave => crate::along::leave(),
            // With others in it, asked first: it ends their listening too. Alone,
            // at once.
            PartyDoes::End if end_asks_first(crate::along::party_size()) => self.end_party_ask = true,
            PartyDoes::End => crate::along::end_party(),
        }
    }

    fn queue_ui(&mut self, ui: &mut Ui) {
        let Some(player) = self.player.clone() else { return };
        let p = pal();
        // The tabs and the close button in one row of a fixed height, each centred on
        // it (the button is taller than the tabs' text, and sat below it).
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let close = Rect::from_center_size(pos2(row.right() - 11.0, row.center().y), vec2(22.0, 22.0));
        if ctl_at(ui, close, "side-close", "\u{f00d}", 13.0, p.dim, "Hide this panel. The Queue button in the player bar brings it back.").clicked() {
            self.show_queue = false;
        }
        let tabs = Rect::from_min_max(row.min, pos2(close.left() - 4.0, row.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(tabs).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            for (recent, label) in [(0, "Queue"), (1, "For You"), (2, "Recent")] {
                let on = self.queue_tab == recent;
                let text = RichText::new(label).size(13.0).monospace().color(if on { p.accent } else { p.dim });
                let tab = ui.add(Label::new(text).selectable(false).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                if recent == 1 {
                    crate::tour::mark(ui, "for-you", tab.rect);
                }
                if on {
                    ui.painter().hline(tab.rect.x_range(), row.bottom() - 1.0, Stroke::new(2.0, p.accent));
                }
                if tab.clicked() {
                    self.queue_tab = recent;
                    self.side_visit += 1;
                }
            }
        });
        // Every tab's first heading starts at the same height below this.
        ui.add_space(10.0);

        if self.queue_tab == 1 {
            return self.suggested_ui(ui, &player);
        }
        if self.queue_tab == 2 {
            // What was played here, on either service, newest first and grouped by how
            // long ago: only what was played in noobify, from any of its services.
            // Each section folds shut from its heading, which says how many it holds.
            enum Row<'a> {
                Head(&'static str, usize),
                Song(&'a Track),
            }
            let now = crate::now_secs();
            let mut rows: Vec<Row> = Vec::new();
            let mut last = "";
            for (at, t) in &self.history {
                let head = recent_group(now, *at);
                if head != last {
                    rows.push(Row::Head(head, 0));
                    last = head;
                }
                if let Some(Row::Head(_, n)) = rows.iter_mut().rev().find(|r| matches!(r, Row::Head(..))) {
                    *n += 1;
                }
                if !self.recent_folded.contains(head) {
                    rows.push(Row::Song(&t.track));
                }
            }
            let mut fold = None;
            // Taken out of Recent: one song, or a whole section.
            let mut forget: Option<(std::collections::HashSet<String>, String)> = None;
            if rows.is_empty() {
                ui.label(RichText::new("Songs you play in noobify show up here, from Spotify, YouTube and SoundCloud alike, so you can find them again.").color(p.dim));
                return;
            }
            let mut play = None;
            let mut pick = None;
            // A heading is shorter than a song: the first sits right at the top, the
            // others leave a little room above. Only the rows in view are drawn.
            let heights: Vec<f32> = rows.iter().enumerate().map(|(i, r)| match r {
                Row::Head(..) if i == 0 => 24.0,
                Row::Head(..) => 38.0,
                Row::Song(_) => 50.0,
            }).collect();
            let total: f32 = heights.iter().sum();
            egui::ScrollArea::vertical().id_salt(("recent", self.side_visit)).auto_shrink([false, false]).show_viewport(ui, |ui, view| {
                let (origin, width) = (ui.max_rect().min, ui.available_width());
                ui.set_height(total);
                let mut y = 0.0;
                for (row, h) in rows.iter().zip(&heights) {
                    if y + h >= view.min.y && y <= view.max.y {
                        let rect = Rect::from_min_size(origin + vec2(0.0, y), vec2(width, *h));
                        match row {
                            Row::Head(text, n) => {
                                // Big enough to catch while scrolling past. The name starts
                                // where the songs' covers do; on the right, the fold
                                // chevron under the panel's close ×, and (on hover) a Clear
                                // beside it, as the queue's own Clear is written. The whole
                                // line folds it.
                                let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 26.0), rect.max);
                                let hit = ui.interact(line, ui.scope_id().with(("recent-head", *text)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                                let shut = self.recent_folded.contains(text);
                                let over = ui.rect_contains_pointer(line);
                                if over {
                                    ui.painter().rect_filled(line, 4.0, p.hover);
                                }
                                let mid_y = line.center().y;
                                let words = ui.painter().text(pos2(line.left() + 5.0, mid_y), Align2::LEFT_CENTER, *text, FontId::new(14.0, theme::bold()), p.accent2);
                                ui.painter().text(pos2(words.right() + 8.0, mid_y), Align2::LEFT_CENTER, n.to_string(), FontId::monospace(12.0), p.dim);
                                // A drawn chevron: down when open, right when shut.
                                let c = pos2(line.right() - 11.0, mid_y);
                                let pts = if shut { [c + vec2(-2.0, -4.5), c + vec2(2.5, 0.0), c + vec2(-2.0, 4.5)] } else { [c + vec2(-4.5, -2.0), c + vec2(0.0, 2.5), c + vec2(4.5, -2.0)] };
                                ui.painter().add(egui::Shape::line(pts.to_vec(), Stroke::new(1.6, if over { p.text } else { p.dim })));
                                let clear = over && {
                                    let font = FontId::monospace(12.0);
                                    let w = ui.painter().layout_no_wrap("Clear".into(), font.clone(), p.dim).size().x;
                                    let at = Rect::from_center_size(pos2(line.right() - 28.0 - w / 2.0, mid_y), vec2(w + 8.0, 20.0));
                                    let b = ui.interact(at, ui.scope_id().with(("recent-clear", *text)), Sense::click()).on_hover_text(format!("Clear {} from Recent", text.to_lowercase()));
                                    ui.painter().text(at.center(), Align2::CENTER_CENTER, "Clear", font, if b.hovered() { p.text } else { p.dim });
                                    b.clicked()
                                };
                                if clear {
                                    let now = crate::now_secs();
                                    let uris = self.history.iter().filter(|(at, _)| recent_group(now, *at) == *text).map(|(_, t)| t.uri.clone()).collect();
                                    forget = Some((uris, format!("Cleared {n} song{} from Recent", if *n == 1 { "" } else { "s" })));
                                } else if hit.clicked() {
                                    fold = Some(*text);
                                }
                            }
                            Row::Song(t) => {
                                let (liked, place) = (self.is_liked(&t.uri), Site::recent());
                                let playlists = &self.playlists;
                                let mut did = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                                    song_row(ui, t, liked, &[crate::songs::SongAction::RemoveFromRecent], &place, playlists)
                                }).inner;
                                if did.play {
                                    play = Some((*t).clone());
                                }
                                if let Some(a) = did.act(t, &place.place()) {
                                    pick = Some(a);
                                }
                            }
                        }
                    }
                    y += h;
                }
            });
            if let Some((uris, what)) = forget {
                self.forget_played(&uris, what);
            }
            if let Some(head) = fold {
                if !self.recent_folded.remove(head) {
                    self.recent_folded.insert(head);
                }
            }
            if let Some(act) = pick {
                self.song_act(&ui.ctx().clone(), act);
            }
            if let Some(t) = play {
                // That song alone, then songs like it: the queue fills up as a radio would.
                player.play_tracks(vec![t], 0);
                self.queue_tab = 0;
                self.side_visit += 1;
            }
            return;
        }

        // The song playing and its smart shuffle mark under one lock, as `State::rows`
        // reads the songs to come.
        let (upcoming, now, pos, auto) = {
            let s = player.state.locked();
            (s.upcoming().len(), s.now(), s.position_ms(), s.auto_only())
        };
        let Some((cur, picked)) = now else {
            ui.label(RichText::new("Nothing queued. Double-click a song to play it.").color(p.dim));
            return;
        };
        ui.label(RichText::new("Now playing").strong().family(theme::bold()));
        ui.add_space(6.0);
        // One compact row (the big picture is in the player bar and the song's page):
        // the queue is what this tab is for, and gets the room.
        let (row, row_resp) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::click());
        // In line with the queue's covers below (their rows are inset for the hover).
        let art = Rect::from_min_size(row.min + vec2(5.0, 2.0), vec2(56.0, 56.0));
        cover(ui, art, cur.art.as_deref().or(cur.art_big.as_deref()), 4.0, &cur.album, Kind::Album);
        // A smart shuffle pick keeps its sparkle while it plays.
        if picked {
            suggested_mark(ui, art);
        }
        // (Clear of the heart and the ⋯ at its right end, as each row below has them.)
        let text = Rect::from_min_max(pos2(art.right() + 10.0, row.top() + 10.0), pos2(row.right() - NOW_ROW_BUTTONS, row.bottom() - 10.0));
        let (top, mut bottom) = text.split_top_bottom_at_fraction(0.52);
        title_in(ui, top, &cur.name, FontId::proportional(15.0), p.accent);
        // In a party, a song a guest queued says who (the host's own say nothing).
        let by = crate::along::party().map(|party| (crate::along::picked_by(&cur.uri), party)).filter(|(by, party)| *by != party.host.id && *by != crate::along::HOST);
        if let Some((by, party)) = by {
            let pill = picker_pill(ui, pos2(bottom.right() - 4.0, bottom.center().y + 1.0), bottom.width() * 0.5, &picker(&by, &party), "now-picked");
            bottom.max.x = pill.left() - 6.0;
        }
        if let Some(nav) = credit_links(ui, bottom, &cur, 13.0, usize::MAX - 1) {
            self.open(&ui.ctx().clone(), nav);
        }
        let mut pick = None;
        let liked = self.is_liked(&cur.uri);
        let hot = ui.rect_contains_pointer(row) || row_resp.context_menu_opened() || crate::songs::more_open(ui, "queue-now");
        let [more, heart] = now_row_spots(row);
        // A click on the row opens the song's page, as the bar's cover and title do
        // (it took the click and did nothing).
        let row_resp = row_resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Open the song's page: cover, lyrics and video");
        if row_resp.clicked() && !matches!(self.nav, Some(Nav::NowPlaying)) {
            self.open(&ui.ctx().clone(), Nav::NowPlaying);
        }
        // Its heart, its ⋯ and its menu, as every song has them (see `song_chrome`).
        if let Some(a) = chrome(ui, &Site::on(Surface::Queue), &cur, liked, &self.playlists, "queue-now", Chrome { on: Some(&row_resp), heart: Some(heart), more: Some(more), hot: Some(hot), ..Default::default() }) {
            pick = Some(a);
        }
        if let Some(act) = pick.take() {
            self.song_act(&ui.ctx().clone(), act);
        }
        ui.add_space(14.0);

        // A video with chapters lists them here, with the one playing marked.
        let chapters = self.chapters_for(&ui.ctx().clone(), &cur);
        if !chapters.is_empty() {
            ui.label(RichText::new("Chapters").strong().family(theme::bold()));
            ui.add_space(4.0);
            let now = chapters.iter().rposition(|(ms, _)| *ms <= pos + 250);
            let follow = now.is_some_and(|i| i != self.chapter_at);
            let room = if upcoming == 0 { ui.available_height() } else { (ui.available_height() * 0.55).max(120.0) };
            let mut seek = None;
            egui::ScrollArea::vertical().id_salt("chapters").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, (ms, name)) in chapters.iter().enumerate() {
                    let resp = chapter_row(ui, *ms, name, now == Some(i), 13.0, p.text.gamma_multiply(0.85));
                    if now == Some(i) && follow {
                        resp.scroll_to_me(Some(Align::Center));
                    }
                    if resp.clicked() {
                        seek = Some(*ms);
                    }
                }
            });
            if let Some(i) = now {
                self.chapter_at = i;
            }
            if let Some(ms) = seek {
                player.seek(ms);
            }
            ui.add_space(14.0);
        }
        // Listening along, what comes next is the host's queue, not this PC's (which
        // the room's songs don't go through): songs added here join it.
        if let Some(room) = crate::along::room_queue() {
            let next = ui.label(RichText::new(format!("Up next in the party  \u{b7}  {}", room.len())).strong().family(theme::bold()));
            next.on_hover_text("Your friend's queue, which plays for everyone listening along. Songs you add to the queue join it.");
            ui.add_space(4.0);
            if room.is_empty() {
                ui.label(RichText::new("Nothing queued yet. Add a song and it plays next for everyone.").size(13.0).color(p.dim));
            }
            // Each with who added it; and, when the host lets everyone steer, taken out
            // or played next from here (asked of the host, as the room's songs are).
            let party = crate::along::party();
            let steer = party.as_ref().is_some_and(|p| p.open);
            let quick: &[crate::songs::SongAction] = if steer { &[crate::songs::SongAction::RemoveFromQueue] } else { &[] };
            let (mut pick, mut play) = (None, None);
            let playlists = &self.playlists;
            egui::ScrollArea::vertical().id_salt(("room-queue", self.side_visit)).auto_shrink([false, false]).show_rows(ui, 50.0, room.len(), |ui, rows| {
                for i in rows {
                    let (t, by) = &room[i];
                    let liked = self.is_liked(&t.uri);
                    let place = if steer { Site::queued(i, true) } else { Site::on(Surface::Queue) };
                    let picked = party.as_ref().map(|party| picker(by, party));
                    let mut did = song_row_picked(ui, t, liked, quick, &place, playlists, picked.as_ref());
                    if let Some(a) = did.act(t, &place.place()) {
                        pick = Some(a);
                    }
                    if did.play {
                        play = Some((i, t.clone()));
                    }
                }
            });
            if let Some(act) = pick {
                self.song_act(&ui.ctx().clone(), act);
            }
            // Played from here: skipped to, when this listener steers the party (moved
            // up to next, then on to it, both asked of the host); when only its host
            // does, picked as any song is, and they're asked about leaving to play it.
            if let Some((i, t)) = play {
                if crate::along::capability().outcome(crate::along::Action::QueueClick) != crate::along::Outcome::Party {
                    player.play_tracks(vec![t], 0);
                } else if i == 0 || crate::along::ask(crate::along::Ask::Move(t.uri.clone(), i, 0)) {
                    player.next();
                }
            }
            return;
        }
        if upcoming == 0 {
            return;
        }
        ui.horizontal(|ui| {
            // Songs noobify picked say so: queueing your own replaces them.
            let next = ui.label(RichText::new(if auto { "Picked for you".to_owned() } else { format!("Next up  ·  {upcoming}") }).strong().family(theme::bold()));
            if auto {
                next.on_hover_text("Songs like the one playing, so the music keeps going. Add songs to the queue and they take these songs' place; when yours run out, more are picked.");
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if text_action(ui, "Clear", "Take every song after this one out of the queue").clicked() {
                    let gone = player.clear_upcoming();
                    let n = gone.len();
                    self.say(format!("Cleared {n} song{} from the queue", if n == 1 { "" } else { "s" }), Some(crate::Undo::Queue(gone)));
                }
            });
        });
        ui.add_space(4.0);
        // A song far down was just played from here: back to the top, once (see below).
        let to_top = std::mem::take(&mut self.queue_to_top);
        let mut jump = None;
        let mut pick = None;
        let playlists = &self.playlists;
        let liked_of = |uri: &str| self.is_liked(uri);
        // Dragging a song: where it would land (a place among those to come), and
        // whether it was let go there.
        let mut drag = self.queue_drag;
        let mut land: Option<(usize, bool)> = None;
        // Hosting a party, each song says who in it added it.
        let party = crate::along::party().filter(|_| crate::along::hosting() > 0);
        let pointer = ui.ctx().pointer_interact_pos();
        let mut list = egui::ScrollArea::vertical().id_salt(("queue", self.side_visit)).auto_shrink([false, false]);
        if to_top {
            list = list.vertical_scroll_offset(0.0);
        }
        let area = list.show_rows(ui, 50.0, upcoming, |ui, rows| {
            // Copy just the visible slice so the engine is not blocked while painting:
            // places, songs and marks read under one lock (the queue may change between
            // locks, as smart shuffle mixes a song in).
            let first = rows.start;
            let visible = player.state.locked().rows(rows);
            let mut rects = Vec::new();
            for (r, i, t, suggested) in visible {
                // The picked-up highlight goes behind the row, not over its cover and words.
                let under = ui.painter().add(egui::Shape::Noop);
                // Held and moved, the row is picked up. The handle lies under the row
                // (its cover, Remove and Not interested take their clicks first) and
                // senses clicks too, so a press only becomes a drag once the pointer
                // has moved: egui picks up a drag-only handle the moment it's pressed,
                // and every click on the row's buttons started a drag instead.
                let slot = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 50.0));
                let grip = ui.interact(slot, ui.scope_id().with(("queue-grip", r)), Sense::click_and_drag());
                let liked = liked_of(&t.uri);
                let place = Site::queued(i, false);
                let picked = party.as_ref().map(|party| picker(&crate::along::added_by(&t.uri), party));
                let mut did = song_row_picked(ui, &t, liked, &[crate::songs::SongAction::RemoveFromQueue], &place, playlists, picked.as_ref());
                let row = did.resp.clone();
                rects.push((r, row.rect));
                if suggested {
                    // (`song_row`'s cover.)
                    suggested_mark(ui, Rect::from_min_size(row.rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0)));
                }
                if let Some(a) = did.act(&t, &place.place()) {
                    pick = Some(a);
                }
                if grip.drag_started() {
                    drag = Some(r);
                }
                if grip.dragged() || drag == Some(r) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                if drag == Some(r) {
                    ui.painter().set(under, egui::Shape::rect_filled(row.rect, 4.0, p.hover.lerp_to_gamma(p.accent, 0.12)));
                }
                if grip.drag_stopped() {
                    land = Some((r, true));
                }
                if did.play {
                    jump = Some((i, t.uri.clone()));
                }
            }
            // Where a dragged song would land: the gap nearest the pointer, marked.
            if let (Some(from), Some(at)) = (drag, pointer) {
                let to = rects.iter().find(|(_, rect)| at.y < rect.bottom()).map(|(r, _)| *r).unwrap_or_else(|| rects.last().map_or(first, |(r, _)| *r));
                if let Some((_, rect)) = rects.iter().find(|(r, _)| *r == to) {
                    let y = if to > from { rect.bottom() } else { rect.top() };
                    ui.painter().hline(rect.x_range(), y, Stroke::new(2.0, p.accent));
                }
                land = Some((to, land.is_some_and(|(_, done)| done)));
            }
        });
        // Near the top or bottom edge, the list scrolls to follow the dragged song.
        if let (Some(_), Some(at)) = (drag, pointer) {
            let view = area.inner_rect;
            let step = if at.y < view.top() + 24.0 { 8.0 } else if at.y > view.bottom() - 24.0 { -8.0 } else { 0.0 };
            if step != 0.0 {
                ui.scroll_with_delta(vec2(0.0, step));
                ui.ctx().request_repaint();
            }
        }
        match (drag, land) {
            (Some(from), Some((to, true))) => {
                player.move_upcoming(from, to);
                drag = None;
            }
            (Some(_), _) if !ui.input(|i| i.pointer.any_down()) => drag = None,
            _ => {}
        }
        self.queue_drag = drag;
        if let Some(act) = pick {
            self.song_act(&ui.ctx().clone(), act);
        }
        if let Some((i, uri)) = jump {
            player.jump(i, &uri);
            // The song played is now the one playing, above the list, and those after it
            // are the list's first: shown from its top at the next frame, not left
            // scrolled to where the song was. (Only here: not for a song taken out or
            // moved, nor for scrolling.)
            self.queue_to_top = true;
            ui.ctx().request_repaint();
        }
    }

    /// Side panel tab: songs like the one playing, each one click away from the queue.
    /// (What it says with none to list: see `NoSuggestions`.)
    fn suggested_ui(&mut self, ui: &mut Ui, player: &crate::player::PlayerHandle) {
        let p = pal();
        let cur = player.state.locked().current().cloned();
        let Some(cur) = cur else {
            ui.label(RichText::new("Play a song and suggestions based on it show up here.").color(p.dim));
            return;
        };
        // Songs like it are found online: off the internet none are asked for (what
        // was found before is still shown), and the panel says so rather than search
        // for ever or call it nothing.
        let online = crate::net::up();
        if online {
            self.want_suggestions(&ui.ctx().clone(), &cur);
        }
        let list = self.suggested.as_ref().filter(|(uri, _)| *uri == cur.uri).and_then(|(_, list)| list.clone());
        // Songs already waiting in the queue are not offered again: the party's, listening
        // along (this PC's own isn't what plays next then).
        let queued: std::collections::HashSet<String> = match crate::along::room_queue() {
            Some(room) => room.into_iter().map(|(t, _)| t.uri).collect(),
            None => player.state.locked().queue.iter().map(|t| t.uri.clone()).collect(),
        };
        let fresh: Vec<&Track> = list.iter().flatten().filter(|t| !queued.contains(&t.uri) && !crate::dig::unwanted(t)).collect();
        // What these are like, a fresh batch, and one button to queue them all.
        // A row of fixed size: the heading as the other tabs have theirs, the song's
        // name cut short to fit, and the new batch button on its right, centred on it.
        // (Laid out inside each other, the name asked for all the width there was and
        // widened the whole panel.)
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let again = Rect::from_center_size(pos2(row.right() - 11.0, row.center().y), vec2(22.0, 22.0));
        if list.is_some() && ctl_at(ui, again, "new-batch", "\u{f021}", 13.0, p.dim, "Find a different batch").clicked() {
            self.find_suggestions(&ui.ctx().clone(), &cur, true);
            self.side_visit += 1;
        }
        let words = Rect::from_min_max(row.min, pos2(again.left() - 6.0, row.max.y));
        ui.scope_builder(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(RichText::new("More like").strong().family(theme::bold()));
            ui.add(Label::new(RichText::new(&cur.name).color(p.accent)).truncate());
        });
        ui.add_space(8.0);
        let limited = crate::youtube::refused().then(|| crate::limits::words("YouTube", crate::youtube::refused_minutes()));
        if let Some(none) = NoSuggestions::of(online, crate::net::working_offline(), list.as_ref().map(Vec::len), limited) {
            let (heading, words) = none.words();
            if let Some(heading) = heading {
                ui.label(RichText::new(heading).strong().family(theme::bold()).color(p.text));
                ui.add_space(2.0);
            }
            ui.horizontal_wrapped(|ui| {
                if none == NoSuggestions::Finding {
                    ui.spinner();
                }
                ui.label(RichText::new(words).color(p.dim));
            });
            return;
        }
        if fresh.is_empty() {
            ui.label(RichText::new("All of these are in your queue.").color(p.dim));
            return;
        }
        let (mut play, mut pick, mut add_all) = (None, None, false);
        // A new batch starts at its top too.
        let batch = self.suggested.as_ref().map(|(uri, _)| uri.clone()).unwrap_or_default();
        egui::ScrollArea::vertical().id_salt(("for-you", self.side_visit, batch)).auto_shrink([false, false]).show_rows(ui, 50.0, fresh.len() + 1, |ui, rows| {
            for i in rows {
                // After the songs, one row to queue them all (kept out of the header,
                // which it crowded).
                if i == fresh.len() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if resp.hovered() {
                        ui.painter().rect_filled(rect, 4.0, p.hover);
                    }
                    let ink = if resp.hovered() { p.text } else { p.dim };
                    let disc = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
                    ui.painter().rect_stroke(disc, 3.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                    icon_at(ui, disc.center(), crate::songs::SongAction::AddToQueue.icon(), 15.0, ink);
                    ui.painter().text(pos2(disc.right() + 10.0, rect.center().y), Align2::LEFT_CENTER, format!("Add all {} to the queue", fresh.len()), FontId::proportional(13.0), ink);
                    add_all |= resp.clicked();
                    continue;
                }
                let t = fresh[i];
                let liked = self.is_liked(&t.uri);
                let place = Site::on(Surface::ForYou);
                let playlists = &self.playlists;
                // (Not interested only where the song's menu has it: not on a liked song,
                // nor a file of this PC's.)
                let quick: &[crate::songs::SongAction] = if for_you_passes(liked, crate::local::is_local(&t.uri)) { &[crate::songs::SongAction::NotInterested] } else { &[] };
                let mut did = song_row(ui, t, liked, quick, &place, playlists);
                if did.play {
                    play = Some(i);
                }
                if let Some(a) = did.act(t, &place.place()) {
                    pick = Some(a);
                }
            }
        });
        if add_all {
            // (In a party that takes only so many of theirs for now, as many as it takes:
            // see `along::room_to_add`; none, and the party says so itself.)
            let n = crate::along::room_to_add().map_or(fresh.len(), |room| room.min(fresh.len()));
            player.enqueue_all(fresh.iter().map(|t| (*t).clone()).collect());
            if n > 0 {
                self.toast = Some((std::time::Instant::now(), format!("Added {n} song{} to the queue", if n == 1 { "" } else { "s" })));
            }
        }
        if let Some(act) = pick {
            self.song_act(&ui.ctx().clone(), act);
        }
        if let Some(i) = play {
            if crate::along::capability().outcome(crate::along::Action::ForYou) == crate::along::Outcome::Leave {
                // In a party only its host steers, a song picked to play is theirs
                // alone: they're asked about leaving to play it, as anywhere else (not
                // added at the end of the party's queue, with a word that they can't skip).
                player.play_tracks(vec![fresh[i].clone()], 0);
            } else {
                // Plays it next and moves straight to it, keeping the rest of the queue.
                player.enqueue(fresh[i].clone(), true);
                player.next();
            }
        }
    }
}

/// Whether a song For You offers has Not interested a click away on its row: as its
/// menu does (see `songs::actions`), not a liked song, nor a file of this PC's.
fn for_you_passes(liked: bool, local: bool) -> bool {
    crate::entity_menu::quick_allowed(crate::songs::SongAction::NotInterested, liked, local)
}

/// Which of Recent's sections a song played at `at` is in.
fn recent_group(now: u64, at: u64) -> &'static str {
    match now.saturating_sub(at) / 3600 {
        0 => "Last hour",
        1..=23 => "Last 24 hours",
        24..=47 => "Yesterday",
        48..=167 => "This week",
        _ => "Earlier",
    }
}

/// A small word that does something (the queue's Clear, For You's Add all).
fn text_action(ui: &mut Ui, word: &str, hint: &str) -> egui::Response {
    let resp = ui.add(Label::new(RichText::new(word).size(12.0).monospace().color(pal().dim)).selectable(false).sense(Sense::click()));
    if resp.hovered() {
        ui.painter().text(resp.rect.left_top(), Align2::LEFT_TOP, word, FontId::monospace(12.0), pal().text);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint)
}

/// For an upload matched to its record, says on hover whose upload it plays from.
/// Shows `text` in full beside a widget that cut it off, after a short hover (a tenth
/// of egui's usual wait), so a long song title can be read without waiting.
fn full_soon(ui: &Ui, resp: &egui::Response, cut: bool, text: &str) {
    const SOON: f64 = 0.15;
    let id = resp.id.with("full_soon");
    let now = ui.input(|i| i.time);
    // (Not while its menu is open: that opens over the title, where this would show.)
    if !cut || !resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(resp)) {
        ui.ctx().data_mut(|d| d.remove::<f64>(id));
        return;
    }
    let since = ui.ctx().data_mut(|d| *d.get_temp_mut_or(id, now));
    if now - since >= SOON {
        // Over the text, from its left edge, so it reads as the same line in full and
        // stays clear of the pointer resting on it (below only where there's no room
        // above). A tooltip of its own: `Response::show_tooltip_text` shows in the area
        // the widget's menu uses (`Popup::default_response_id`), so with both up each
        // took the other's size, and the menu went off the window and this far away.
        let mut tip = egui::Tooltip::for_widget(resp);
        tip.popup = tip.popup.align(egui::RectAlign::TOP_START).align_alternatives(&[egui::RectAlign::BOTTOM_START]);
        tip.show(|ui| ui.label(text));
    } else {
        ui.ctx().request_repaint_after_secs((SOON - (now - since)) as f32);
    }
}

fn uploaded_by(resp: egui::Response, uploader: &str) -> egui::Response {
    if uploader.is_empty() { resp } else { resp.on_hover_text(format!("Uploaded by {uploader}")) }
}

/// The line under an album's name, with each of its artists a link to their page. The
/// names are the album's own ("A, B · 2019"), and each one's page is found among its
/// songs' credits: by id when a credit has one, else by name (see `crate::named_in`)
/// when a song is credited to exactly that name. A name is whatever stretch of the line
/// a credit spells, commas and all ("Tyler, The Creator" is one link, not two words),
/// the longest first; what no credit spells is plain text. Nothing when none of them
/// can be linked.
fn album_by(page: &crate::Page) -> Option<Vec<(String, Option<Nav>)>> {
    if page.label != "album" {
        return None;
    }
    let (names, rest) = page.sub.split_once(" · ").map_or((page.sub.as_str(), ""), |(a, b)| (a, b));
    let credits: Vec<(String, String)> = page.tracks.iter().flat_map(|t| t.credits.iter().chain(std::iter::once(&(t.artists.clone(), t.artist_id.clone())).filter(|_| t.credits.is_empty())).cloned().collect::<Vec<_>>()).collect();
    let page_of = |name: &str| {
        let want = crate::lyrics::norm(name);
        let named: Vec<&(String, String)> = credits.iter().filter(|(n, _)| !want.is_empty() && crate::lyrics::norm(n) == want).collect();
        let (n, id) = named.iter().find(|(_, id)| !id.is_empty()).or(named.first())?;
        Some(Nav::artist(Card { id: id.clone(), name: n.clone(), sub: "Artist".into(), ..Default::default() }))
    };
    let words: Vec<&str> = names.split(", ").collect();
    let mut parts = Vec::new();
    let mut at = 0;
    while at < words.len() {
        if at > 0 {
            parts.push((", ".to_owned(), None));
        }
        // The longest run of words from here that a credit spells; else one word, plain.
        let (end, nav) = (at + 1..=words.len()).rev().find_map(|end| page_of(&words[at..end].join(", ")).map(|nav| (end, Some(nav)))).unwrap_or((at + 1, None));
        parts.push((words[at..end].join(", "), nav));
        at = end;
    }
    if parts.iter().all(|p| p.1.is_none()) {
        return None;
    }
    if !rest.is_empty() {
        parts.push((format!(" · {rest}"), None));
    }
    Some(parts)
}

#[cfg(test)]
#[test]
fn an_albums_artists_are_links_whatever_commas_their_names_have() {
    let song = |artists: &str, credits: &[(&str, &str)]| Track { artists: artists.into(), credits: credits.iter().map(|(n, id)| (n.to_string(), id.to_string())).collect(), ..Default::default() };
    let album = |sub: &str, tracks: Vec<Track>| crate::Page { label: "album", sub: sub.into(), tracks, ..Default::default() };
    let links = |page: &crate::Page| -> Vec<(String, Option<String>)> {
        album_by(page).unwrap_or_default().into_iter().map(|(text, nav)| (text, nav.map(|n| match n { Nav::Artist(c) => c.into_card().id, _ => panic!("an artist's page") }))).collect()
    };
    let part = |text: &str, id: Option<&str>| (text.to_owned(), id.map(str::to_owned));
    // A comma in a name is not where one artist ends.
    let igor = album("Tyler, The Creator · 2019", vec![song("Tyler, The Creator", &[("Tyler, The Creator", "t1")])]);
    assert_eq!(links(&igor), [part("Tyler, The Creator", Some("t1")), part(" · 2019", None)]);
    // Two artists, one with a comma of their own, and one nobody credits.
    let both = album("Earth, Wind & Fire, The Emotions, Someone Else", vec![song("x", &[("Earth, Wind & Fire", "e1"), ("The Emotions", "m1")])]);
    assert_eq!(links(&both), [part("Earth, Wind & Fire", Some("e1")), part(", ", None), part("The Emotions", Some("m1")), part(", ", None), part("Someone Else", None)]);
    // A record whose songs know their artist by name only (Discogs', a file's): the
    // link opens them by name, where it was dead.
    let record = album("Rick Astley · UK · 1987", vec![song("Rick Astley", &[])]);
    assert_eq!(links(&record), [part("Rick Astley", Some("")), part(" · UK · 1987", None)]);
    // A line nobody on the record is credited as links nothing, nor does another page.
    assert!(album_by(&album("Various · UK", vec![song("Rick Astley", &[])])).is_none());
    assert!(album_by(&crate::Page { label: "playlist", ..igor }).is_none());
}

/// A line of text where some parts are links, underlined on hover. Gives the page
/// of the part clicked.
fn linked_line(ui: &mut Ui, parts: &[(String, Option<Nav>)], color: Color32) -> Option<Nav> {
    let mut open = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (text, nav) in parts {
            let Some(nav) = nav else {
                ui.label(RichText::new(text).color(color));
                continue;
            };
            let resp = ui.add(Label::new(RichText::new(text).color(color)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().hline(resp.rect.x_range(), resp.rect.bottom() - 1.0, Stroke::new(1.0, pal().text));
            }
            if resp.clicked() {
                open = Some(nav.clone());
            }
        }
    });
    open
}

/// The link an artist's page is shared by, for a page that is an artist's (see
/// `artists::link`).
fn artist_link(nav: &Nav, page_link: &str) -> Option<String> {
    match nav {
        Nav::Artist(r) => crate::artists::link(r, page_link),
        _ => None,
    }
}

/// Whether a song's line of artists is better as a link each (see `name_links`) than as
/// one link to the first: when more than one of them has a page of their own.
fn each_linked(credits: &[(String, String)]) -> bool {
    credits.iter().filter(|(_, id)| !id.is_empty()).count() > 1
}

/// The whole of `text` as a selection, from its end back to its start; none when empty.
fn whole(text: &str) -> Option<egui::text_selection::CCursorRange> {
    use egui::text::CCursor;
    (!text.is_empty()).then(|| egui::text_selection::CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count())))
}

/// Selects all of the text field `id`, which holds `text`: typing then replaces it.
fn select_whole(ctx: &egui::Context, id: egui::Id, text: &str) {
    let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(whole(text));
    state.store(ctx, id);
}

/// Whether an artist's page lists their five best known songs under "Popular": one
/// known by id (`artist`), but not one put together from this PC's songs (`here`: say
/// their own page could not load offline), which lists all of them as "On this PC".
fn top_five(artist: Option<&str>, here: bool) -> bool {
    !here && artist.is_some_and(|id| !id.is_empty())
}

/// What a card's line does wherever the card is (Home, a search, an artist's page,
/// the library): the whole of it into the queue, or its radio. None for the lines
/// only the library's rows and a list's page have (a name, a cover, a pin), which
/// each carries out its own way.
fn card_act(a: crate::cards::CardAction, kind: Kind, c: &Card) -> Option<Act> {
    use crate::cards::CardAction as Do;
    match a {
        Do::AddToQueue | Do::PlayNext => Some(Act::QueueCard(kind, c.clone(), a == Do::PlayNext)),
        Do::Radio(_) => crate::list_radio(kind, c, None).map(|r| Act::Open(Nav::Radio(r))),
        _ => None,
    }
}

/// The searches made last, in a list under the search box while it is typed in and
/// empty: a click searches for one again, its × forgets it, and the last line forgets
/// them all. Stays open while it is being clicked in; gone once anything is typed or
/// on a click elsewhere. Gives what was asked for.
fn recent_searches(ui: &Ui, search: &egui::Response, empty: bool) -> Option<crate::search::RecentDo> {
    use crate::search::RecentDo;
    let open_id = search.id.with("recent-open");
    let mut open: bool = ui.ctx().data(|d| d.get_temp(open_id)).unwrap_or(false);
    if !empty {
        open = false;
    } else if search.has_focus() {
        open = true;
    }
    let list = if open { config::load().recent_searches } else { Vec::new() };
    let mut asked = None;
    if open && !list.is_empty() {
        let p = pal();
        egui::Popup::from_response(search)
            .open_bool(&mut open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .align(egui::RectAlign::BOTTOM_START)
            .gap(6.0)
            .frame(popover_frame())
            .width(search.rect.width())
            .show(|ui| {
                ui.set_min_width(search.rect.width() - 16.0);
                ui.label(RichText::new("Recent searches").size(11.5).color(p.dim));
                for (i, q) in list.iter().enumerate() {
                    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(row, 4.0, p.hover);
                    }
                    let clear = Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), vec2(22.0, 22.0));
                    text_in(ui, Rect::from_min_max(row.min + vec2(8.0, 0.0), pos2(clear.left() - 4.0, row.bottom())), q, 13.5, p.text);
                    if ctl_at(ui, clear, &format!("recent-clear-{i}"), "\u{f00d}", 10.0, p.dim, "Forget this search").clicked() {
                        asked = Some(RecentDo::Forget(q.clone()));
                    } else if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        asked = Some(RecentDo::Search(q.clone()));
                    }
                }
                ui.separator();
                if ui.link(RichText::new("Clear recent searches").size(12.0)).clicked() {
                    asked = Some(RecentDo::ForgetAll);
                }
            });
    }
    // (Searched again or all forgotten: the list has done its work.)
    if matches!(asked, Some(RecentDo::Search(_) | RecentDo::ForgetAll)) {
        open = false;
    }
    ui.ctx().data_mut(|d| d.insert_temp(open_id, open));
    asked
}

/// An album's songs by disc, for a header over each: `shown` (places in `tracks`) cut
/// where the disc changes. Only when every song shown says its disc (see
/// `Track::disc`), there is more than one, and they come disc after disc (the album's
/// own order: sorted another way, or filtered down to one disc, it is one list).
fn disc_groups(tracks: &[Track], shown: &[usize]) -> Option<Vec<(u8, Vec<usize>)>> {
    let mut out: Vec<(u8, Vec<usize>)> = Vec::new();
    for &i in shown {
        let disc = tracks.get(i)?.disc?;
        match out.last_mut() {
            Some((last, of)) if *last == disc => of.push(i),
            Some((last, _)) if *last > disc => return None,
            _ => out.push((disc, vec![i])),
        }
    }
    (out.len() > 1).then_some(out)
}

/// A radio's line under its name ("Songs like Burial") with what it is of a link to
/// that page (see `crate::radio_seed`). None for any other page, or a line that does
/// not name what the radio is of: said as it is.
fn radio_line(nav: &Option<Nav>, sub: &str) -> Option<Vec<(String, Option<Nav>)>> {
    let Some(Nav::Radio(c)) = nav else { return None };
    let (name, to) = crate::radio_seed(c)?;
    let before = sub.strip_suffix(name.as_str()).filter(|_| !name.is_empty())?;
    Some(vec![(before.to_owned(), None), (name, Some(to))])
}

/// How wide the ⋯ of the song in the player bar is, in a left block `left_w` wide: none
/// only where it would leave the title no room.
fn bar_more(left_w: f32) -> f32 {
    if left_w >= 200.0 { 32.0 } else { 0.0 }
}

/// The page of a song's first artist (see `crate::artist_page`).
fn artist_nav(t: &Track) -> Nav {
    crate::artist_page(t)
}

fn icon_button(ui: &mut Ui, icon: &str, size: f32, color: Color32, hint: &str) -> bool {
    hover(ui.add(egui::Button::new(RichText::new(icon).size(size).color(color)).frame(false)), hint).clicked()
}

/// A cover image. YouTube thumbnails are wide, so only their middle square is shown.
/// A cover to be drawn filling `rect`, decoded at the size it is drawn (see `art`).
fn art_image(ui: &Ui, url: &str, rect: Rect) -> egui::Image<'static> {
    // Video stills are wide; covers show their middle square. The 4:3 sizes also
    // carry black bars above and below the picture, which are left out.
    let still = url.contains("ytimg.com");
    let bars = if still && (url.ends_with("/sddefault.jpg") || url.ends_with("/hqdefault.jpg")) { 0.125 } else { 0.0 };
    // Only part of a still is shown: enough of it is decoded for that part to fill the rect.
    let (part_w, part_h) = if still { (0.56, 1.0 - 2.0 * bars) } else { (1.0, 1.0) };
    let px = ui.pixels_per_point();
    let uri = crate::art::sized(url, (rect.width() * px / part_w).max(rect.height() * px / part_h));
    crate::art::touch(&uri);
    let image = egui::Image::new(uri);
    if !still {
        return image;
    }
    image.uv(Rect::from_min_max(pos2(0.22, bars), pos2(0.78, 1.0 - bars)))
}

/// An artist's picture at the head of their page. It is the largest Spotify has
/// (640 pixels and up) drawn far smaller: decoded at the size it is drawn, it keeps
/// its edges without the mipmaps it once needed.
fn portrait(ui: &Ui, rect: Rect, url: &str) {
    let rect = snap(ui, rect);
    art_image(ui, url, rect).corner_radius(rect.width() / 2.0).paint_at(ui, rect);
    ui.painter().circle_stroke(rect.center(), rect.width() / 2.0 - 0.5, Stroke::new(1.0, pal().text.gamma_multiply(0.14)));
}

/// The artists of a song, each one a link to that artist's page.
fn credit_links(ui: &Ui, rect: Rect, t: &Track, size: f32, row: usize) -> Option<Nav> {
    let p = pal();
    // A song its catalogue marks explicit says so before its artists, wherever its
    // line of them is: a row, the queue, the song's page.
    let rect = explicit_badge(ui, rect, t.explicit, size, row);
    if t.credits.iter().all(|(_, id)| id.is_empty()) {
        // No credits to split up: the whole line is the first artist's link (by name,
        // when the song does not know their page: see `artist_named`).
        if t.artists.is_empty() {
            text_in(ui, rect, &t.artists, size, p.dim);
            return None;
        }
        let galley = ui.painter().layout_no_wrap(t.artists.clone(), FontId::proportional(size), p.dim);
        let at = snap(ui, Rect::from_min_size(pos2(rect.left(), text_top(ui, &FontId::proportional(size), rect.center().y)), galley.size())).intersect(rect);
        let resp = ui.interact(at, ui.scope_id().with(("credit", row, usize::MAX)), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().with_clip_rect(rect).hline(at.x_range(), at.bottom() - 1.0, Stroke::new(1.0, p.text));
        }
        let (_, cut) = line_in(ui, rect, &t.artists, FontId::proportional(size), if resp.hovered() { p.text } else { p.dim });
        // Cut short, the hover has the whole line (and who uploaded it, said below it).
        full_on_hover(ui, at, cut, &with_uploader(&t.artists, &t.uploader));
        let resp = if cut { resp } else { uploaded_by(resp, &t.uploader) };
        return resp.clicked().then(|| artist_nav(t));
    }
    name_links(ui, rect, &t.credits, size, row, &t.uploader)
}

/// How much of a line of artists the Explicit badge takes at its start, with the gap
/// after it: nothing for a song not marked explicit.
fn explicit_room(explicit: bool, size: f32) -> f32 {
    if explicit { size + 1.0 + 5.0 } else { 0.0 }
}

/// The Explicit badge at the start of `rect` (a small square E, saying "Explicit"
/// when pointed at), for a song marked so by its catalogue (`Track::explicit`). Gives
/// what is left of `rect` for the artists.
fn explicit_badge(ui: &Ui, rect: Rect, explicit: bool, size: f32, row: usize) -> Rect {
    let room = explicit_room(explicit, size);
    if room == 0.0 || rect.width() < room * 2.0 {
        return rect;
    }
    let p = pal();
    let side = size + 1.0;
    let badge = snap(ui, Rect::from_min_size(pos2(rect.left(), rect.center().y - side / 2.0), vec2(side, side)));
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).rect_filled(badge, 2.0, p.dim);
    ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())).text(badge.center(), egui::Align2::CENTER_CENTER, "E", FontId::new(size - 3.0, theme::bold()), p.bg);
    ui.interact(badge.intersect(rect), ui.scope_id().with(("explicit", row)), Sense::hover()).on_hover_text("Explicit");
    rect.with_min_x(rect.left() + room)
}

/// Artists' names in a line, `names` as (name, id), each with a page a link to it.
/// `uploader`, when known, is said on hover. Gives the page of the one clicked. A line
/// too long for `rect` shows whole on hover (see `full_on_hover`), the uploader under it.
fn name_links(ui: &Ui, rect: Rect, names: &[(String, String)], size: f32, row: impl std::hash::Hash + Copy + std::fmt::Debug, uploader: &str) -> Option<Nav> {
    let p = pal();
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let whole = names.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(", ");
    let cut = painter.layout_no_wrap(whole.clone(), FontId::proportional(size), p.dim).size().x > rect.width() + 0.5;
    let (mut x, mut open) = (rect.left(), None);
    for (i, (name, id)) in names.iter().enumerate() {
        if x >= rect.right() {
            break;
        }
        let galley = painter.layout_no_wrap(name.clone(), FontId::proportional(size), p.dim);
        let at = snap(ui, Rect::from_min_size(pos2(x, text_top(ui, &FontId::proportional(size), rect.center().y)), galley.size()));
        let resp = ui.interact(at.intersect(rect), ui.scope_id().with(("credit", row, i)), Sense::click());
        let resp = if cut { resp } else { uploaded_by(resp, uploader) };
        if resp.hovered() && !id.is_empty() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            painter.hline(at.x_range(), at.bottom() - 1.0, Stroke::new(1.0, p.text));
        }
        x = at.right();
        painter.galley_with_override_text_color(at.min, galley, if resp.hovered() { p.text } else { p.dim });
        if resp.clicked() && !id.is_empty() {
            open = Some(Nav::artist(Card { id: id.clone(), name: name.clone(), sub: "Artist".into(), ..Default::default() }));
        }
        if i + 1 < names.len() {
            let comma = painter.layout_no_wrap(", ".to_owned(), FontId::proportional(size), p.dim);
            let w = comma.size().x;
            painter.galley(pos2(x, at.top()), comma, p.dim);
            x += w;
        }
    }
    // (After the names, so it is the one on top under the pointer.)
    full_on_hover(ui, rect, cut, &with_uploader(&whole, uploader));
    open
}

/// A cut-short line's whole text for its hover, with who uploaded the song, when known,
/// under it (as `uploaded_by` says it when the line is whole).
fn with_uploader(line: &str, uploader: &str) -> String {
    if uploader.is_empty() { line.to_owned() } else { format!("{line}\nUploaded by {uploader}") }
}

/// Aligns a rectangle to whole screen pixels, so fills and 1px borders stay crisp
/// on displays scaled to 125% or 150%.
fn snap(ui: &Ui, rect: Rect) -> Rect {
    use egui::emath::GuiRounding as _;
    rect.round_to_pixels(ui.pixels_per_point())
}

/// The logo mark (see `theme::logo`), drawn once per size and palette and then reused.
pub(crate) fn paint_logo(ui: &Ui, rect: Rect) {
    let p = pal();
    let rect = snap(ui, rect);
    let size = (rect.width() * ui.ctx().pixels_per_point()).round().max(8.0) as usize;
    let key = (size, p.accent, p.accent2, p.bg);
    let id = egui::Id::NULL.with("logo-texture");
    type Cached = ((usize, Color32, Color32, Color32), egui::TextureHandle);
    let cached: Option<Cached> = ui.ctx().data(|d| d.get_temp(id));
    let texture = match cached {
        Some((k, texture)) if k == key => texture,
        _ => {
            let image = egui::ColorImage::from_rgba_unmultiplied([size, size], &theme::logo(p, size));
            let texture = ui.ctx().load_texture("logo", image, egui::TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp::<Cached>(id, (key, texture.clone())));
            texture
        }
    };
    ui.painter().image(texture.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// The name, set in two tones.
pub(crate) fn wordmark(size: f32) -> egui::text::LayoutJob {
    let p = pal();
    let mut job = egui::text::LayoutJob::default();
    for (part, color) in [("noob", p.text), ("ify", p.accent)] {
        job.append(part, 0.0, egui::TextFormat { font_id: FontId::monospace(size), color, ..Default::default() });
    }
    job
}

/// Paints one line of text inside `rect`, ending in "…" when it does not fit.
pub(crate) fn text_in(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    font_in(ui, rect, text, FontId::proportional(size), color);
}

/// The same in the fixed-width face, used for times and small labels: figures line
/// up in columns and the app keeps its terminal flavour around the readable text.
fn mono_in(ui: &Ui, rect: Rect, text: &str, size: f32, color: Color32) {
    font_in(ui, rect, text, FontId::monospace(size), color);
}

pub(crate) fn font_in(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) {
    let _ = font_hover(ui, rect, text, font, color);
}

/// `font_in`, giving whether the text was cut short and its hover when there is one.
fn font_hover(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) -> (bool, Option<egui::Response>) {
    let (drawn, cut) = line_in(ui, rect, text, font, color);
    (cut, full_on_hover(ui, drawn, cut, text))
}

/// Paints `text` in one line inside `rect`, ending in "…" when it does not fit. Gives
/// where it was drawn and whether it was cut short.
pub(crate) fn line_in(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) -> (Rect, bool) {
    let top = text_top(ui, &font, rect.center().y);
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    let drawn = snap(ui, Rect::from_min_size(pos2(rect.left(), top), galley.size()));
    let cut = galley.elided;
    ui.painter().galley(drawn.min, galley, color);
    (drawn, cut)
}

/// How wide the whole of a cut-short line is laid out on hover before it wraps, so a
/// long upload's title reads as a few lines rather than across the window.
const FULL_TIP_WIDTH: f32 = 360.0;

/// The whole of a line drawn cut short (`cut`) at `drawn`, shown in a tooltip while
/// the pointer rests on the text itself: nothing when it was drawn whole. It only
/// senses hover, so the card or row under it is still the one clicked, and it waits
/// for the pointer to be on this layer, so nothing shows through a menu or a window
/// over it. Gives the hover when there is one (for tests).
pub(crate) fn full_on_hover(ui: &Ui, drawn: Rect, cut: bool, full: &str) -> Option<egui::Response> {
    if !cut || full.trim().is_empty() || !ui.rect_contains_pointer(drawn) {
        return None;
    }
    let id = egui::Id::NULL.with(("full-on-hover", ui.layer_id(), full, drawn.left().round() as i32, drawn.top().round() as i32));
    Some(ui.interact(drawn, id, Sense::hover()).on_hover_ui(|ui| {
        ui.set_max_width(FULL_TIP_WIDTH);
        ui.add(Label::new(full).wrap());
    }))
}

/// Paints a song title in one line inside `rect`, as `fit_title` shows it there. The
/// whole title shows on hover when that is not all of it.
pub(crate) fn title_in(ui: &Ui, rect: Rect, title: &str, font: FontId, color: Color32) {
    let _ = title_hover(ui, rect, title, font, color);
}

/// `title_in`, giving whether the title was not drawn whole and its hover when there is one.
fn title_hover(ui: &Ui, rect: Rect, title: &str, font: FontId, color: Color32) -> (bool, Option<egui::Response>) {
    let shown = fit_title(title, rect.width(), |s| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), color).size().x);
    let (drawn, cut) = line_in(ui, rect, &shown, font, color);
    let cut = cut || shown != title;
    (cut, full_on_hover(ui, drawn, cut, title))
}

/// A song title as it is shown in `room` (`width` measuring text as it is drawn): whole
/// when it fits; else without what is only about its upload ("(Official Music Video)",
/// "| HD": see `versions::without_upload_noise`); else that cut after its last whole
/// word, "…" in place of the rest, or mid-word when a whole word would leave more than
/// 30% of the room empty. Cut only between whole characters as they are seen, so an
/// emoji, a flag or an accent is never split. For showing only: the song keeps its name.
pub(crate) fn fit_title(title: &str, room: f32, width: impl Fn(&str) -> f32) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    if width(title) <= room {
        return title.to_owned();
    }
    let text = crate::versions::without_upload_noise(title);
    if width(&text) <= room {
        return text;
    }
    let with_dots = |end: &str| format!("{}…", end.trim_end());
    // The longest start that fits with its "…", between whole characters (from the
    // first one on: a start that fits only with more is not wanted).
    let ends: Vec<usize> = text.grapheme_indices(true).map(|(i, _)| i).skip(1).collect();
    let (mut lo, mut hi) = (0usize, ends.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        if width(&with_dots(&text[..ends[mid - 1]])) <= room { lo = mid } else { hi = mid - 1 }
    }
    if lo == 0 {
        return "…".to_owned();
    }
    let end = ends[lo - 1];
    let start = &text[..end];
    // Already at a word's end, or back to the last one's.
    if text[end..].starts_with(char::is_whitespace) {
        return with_dots(start);
    }
    let stray = |c: char| c.is_whitespace() || "-–—|:~_,;/&·•(".contains(c);
    if let Some(space) = start.rfind(char::is_whitespace) {
        let words = start[..space].trim_end_matches(stray);
        if !words.is_empty() && width(&with_dots(words)) >= room * 0.7 {
            return with_dots(words);
        }
    }
    with_dots(start)
}

/// Where a line of text in `font` goes so its letters sit centred on `y`: by the
/// height of its capitals (and figures), not its line box. Faces differ in the room
/// above and below their letters, so centred by the box, the album beside a time in
/// the fixed-width face sat a pixel or two off it, more at larger display scales.
pub(crate) fn text_top(ui: &Ui, font: &FontId, y: f32) -> f32 {
    let caps = ui.painter().layout_no_wrap("H".to_owned(), font.clone(), Color32::WHITE);
    let ink = caps.mesh_bounds;
    if ink.is_finite() && ink.height() > 0.0 { y - ink.center().y } else { y - caps.size().y / 2.0 }
}

/// What a cover with a picture to show paints, for how that picture stands.
#[derive(Debug, PartialEq)]
enum CoverShows {
    /// The picture: it is here.
    Picture,
    /// The card's own colour while the picture comes: not a spinning ring.
    Tint,
    /// The placeholder of a cover with no picture: this one could not be had.
    Placeholder,
}

fn cover_shows(picture: &Result<egui::load::TexturePoll, egui::load::LoadError>) -> CoverShows {
    match picture {
        Ok(egui::load::TexturePoll::Ready { .. }) => CoverShows::Picture,
        Ok(egui::load::TexturePoll::Pending { .. }) => CoverShows::Tint,
        Err(_) => CoverShows::Placeholder,
    }
}

/// A picture that could not be had (a link gone, a file that is no image) is shown as
/// a cover without one is, never as egui's red warning triangle; one still on its way,
/// as the card's own colour.
#[cfg(test)]
#[test]
fn a_cover_whose_picture_failed_shows_the_placeholder() {
    use egui::load::{LoadError, SizedTexture, TexturePoll};
    assert_eq!(cover_shows(&Ok(TexturePoll::Ready { texture: SizedTexture::new(egui::TextureId::default(), vec2(1.0, 1.0)) })), CoverShows::Picture);
    assert_eq!(cover_shows(&Ok(TexturePoll::Pending { size: None })), CoverShows::Tint);
    assert_eq!(cover_shows(&Err(LoadError::Loading("404".into()))), CoverShows::Placeholder);
    assert_eq!(cover_shows(&Err(LoadError::NotSupported)), CoverShows::Placeholder);
    // (And `cover` paints a picture only when it is there.)
    let src = include_str!("views.rs");
    let cover = &src[src.find("\npub(crate) fn cover(").unwrap()..];
    let cover = &cover[..cover.find("\n}\n").unwrap()];
    assert_eq!(cover.matches("paint_at(").count(), 1, "{cover}");
    assert!(cover.contains("CoverShows::Picture, image)), _) => image.paint_at(ui, rect)"), "{cover}");
}

/// Artwork, or a coloured placeholder with an icon when there is none.
pub(crate) fn cover(ui: &Ui, rect: Rect, art: Option<&str>, radius: f32, seed: &str, kind: Kind) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let rect = snap(ui, rect);
    let p = pal();
    // A hairline edge keeps covers crisp against the blurred backdrop.
    let edge = |ui: &Ui| {
        ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, p.text.gamma_multiply(0.14)), egui::StrokeKind::Inside);
    };
    // (A picture that failed is no picture: the placeholder, not egui's red triangle.)
    let picture = art.map(|url| {
        let image = art_image(ui, url, rect).corner_radius(radius).show_loading_spinner(false);
        (cover_shows(&image.load_for_size(ui.ctx(), rect.size())), image)
    });
    match (picture, kind) {
        (Some((CoverShows::Picture, image)), _) => image.paint_at(ui, rect),
        // While the picture comes: the card's own colour, not a spinning ring.
        (Some((CoverShows::Tint, _)), _) => {
            ui.painter().rect_filled(rect, radius, theme::tint(seed).gamma_multiply(0.7));
            // (A card's picture waits for it, see `poster::wait`.)
            crate::poster::wait();
        }
        (_, Kind::Liked) => {
            ui.painter().rect_filled(rect, radius, p.accent.gamma_multiply(0.85));
            icon_at(ui, rect.center(), crate::songs::HEART, rect.height() * 0.38, p.on_accent());
        }
        _ => {
            let icon = if kind == Kind::Artist { icons().user } else { icons().album };
            ui.painter().rect_filled(rect, radius, theme::tint(seed));
            icon_at(ui, rect.center(), icon, rect.height() * 0.34, p.text.gamma_multiply(0.55));
        }
    }
    edge(ui);
}

/// A card's cover: a crate's is its own (`crate_cover`), any other card's its picture.
fn card_cover(ui: &Ui, rect: Rect, c: &Card, radius: f32, kind: Kind) {
    match c.id.strip_prefix("crate:").and_then(crate::dig::by_name) {
        Some(cr) => crate_cover(ui, rect, cr, radius),
        None => cover(ui, rect, c.art.as_deref(), radius, &c.name, kind),
    }
}

/// A crate's cover. Once the crate has been opened: the covers of four of its songs,
/// two by two (`dig::collage`; the pictures its page fetched for its songs, which the
/// art cache keeps). Until then, and while those four are on their way: its sleeve
/// (`sleeve`), drawn here. Never a picture asked of YouTube for the crate itself: that
/// was a playlist search for every crate shown, for a still of somebody's video.
fn crate_cover(ui: &Ui, rect: Rect, cr: &crate::dig::Crate, radius: f32) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    let rect = snap(ui, rect);
    if let Some(four) = crate::dig::collage(cr.name) {
        let (r, c) = (radius.round() as u8, rect.center());
        let quarters = [
            (Rect::from_min_max(rect.min, c), egui::CornerRadius { nw: r, ne: 0, sw: 0, se: 0 }),
            (Rect::from_min_max(pos2(c.x, rect.top()), pos2(rect.right(), c.y)), egui::CornerRadius { nw: 0, ne: r, sw: 0, se: 0 }),
            (Rect::from_min_max(pos2(rect.left(), c.y), pos2(c.x, rect.bottom())), egui::CornerRadius { nw: 0, ne: 0, sw: r, se: 0 }),
            (Rect::from_min_max(c, rect.max), egui::CornerRadius { nw: 0, ne: 0, sw: 0, se: r }),
        ];
        let pictures: Vec<(CoverShows, egui::Image<'static>, Rect)> = four
            .iter()
            .zip(quarters)
            .map(|(url, (quarter, corners))| {
                let image = art_image(ui, url, quarter).corner_radius(corners).show_loading_spinner(false);
                (cover_shows(&image.load_for_size(ui.ctx(), quarter.size())), image, quarter)
            })
            .collect();
        // All four or none: a collage with a hole in it is no cover.
        if pictures.iter().all(|(shows, ..)| *shows == CoverShows::Picture) {
            for (_, image, quarter) in &pictures {
                image.paint_at(ui, *quarter);
            }
            let p = pal();
            let seam = Stroke::new(1.0, p.bg.gamma_multiply(0.55));
            ui.painter().hline(rect.x_range(), c.y, seam);
            ui.painter().vline(c.x, rect.y_range(), seam);
            ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, p.text.gamma_multiply(0.14)), egui::StrokeKind::Inside);
            return;
        }
        if pictures.iter().any(|(shows, ..)| *shows == CoverShows::Tint) {
            // (A card's picture waits for them, see `poster::wait`.)
            crate::poster::wait();
        }
    }
    sleeve(ui, rect, cr, radius);
}

/// The crates at the front of a shelf, by name, as shown: its first cards' (see
/// `dig::PREFILL_A_SHELF`), whichever of them are crates.
fn shelf_front(cards: &[(Kind, &Card)]) -> Vec<String> {
    cards.iter().take(crate::dig::PREFILL_A_SHELF).filter_map(|(_, c)| c.id.strip_prefix("crate:").map(str::to_owned)).collect()
}

/// The shelf in view on Your crates is a shelf of crates: a card that is no crate's
/// never stands for it (one above the crates' shelves would have named an empty shelf,
/// and no cover would be looked up ahead for the crates under it).
#[cfg(test)]
#[test]
fn the_shelf_in_view_is_named_by_a_crates_card_only() {
    let cards: Vec<Card> = crate::dig::CRATES.iter().take(12).map(|cr| crate::dig::card(cr, None)).collect();
    let other = Card { id: "https://www.youtube.com/playlist?list=PLshelf".into(), name: "Not a crate".into(), ..Default::default() };
    let shelf: Vec<(Kind, &Card)> = std::iter::once(&other).chain(&cards).map(|c| (Kind::YtList, c)).collect();
    let front = shelf_front(&shelf);
    assert_eq!(front, crate::dig::CRATES.iter().take(crate::dig::PREFILL_A_SHELF - 1).map(|c| c.name.to_owned()).collect::<Vec<_>>());
    assert!(shelf_front(&[(Kind::YtList, &other)]).is_empty());
    // (Read with its lines ended one way: a Windows checkout ends them "\r\n".)
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let set: Vec<&str> = src.lines().filter(|l| l.contains(&format!("{} = Some(", "shelf_in_view"))).collect();
    assert_eq!(set.len(), 1, "{set:?}");
    let at = src.find(set[0]).unwrap();
    let guard = src[..at].lines().last().unwrap();
    assert!(guard.contains("c.id.starts_with(\"crate:\")") && guard.contains("shelf_in_view.is_none()"), "{guard}");
}

/// What is written on a sleeve of colour `fill`: the theme's text colour where it
/// reads there, else whichever of white and black does, or reads best.
fn sleeve_ink(fill: Color32, text: Color32) -> Color32 {
    let inks = [text, Color32::WHITE, Color32::BLACK];
    let best = inks.into_iter().max_by(|a, b| theme::contrast(*a, fill).total_cmp(&theme::contrast(*b, fill))).unwrap_or(text);
    inks.into_iter().find(|c| theme::contrast(*c, fill) >= theme::TEXT_CONTRAST).unwrap_or(best)
}

/// What one crate's sleeve is made of: its card's colour and what is written on it,
/// its record's label (its sticker's colour too) and what is written on that, the
/// record itself, where the record sits (`motif`) and how the card is trimmed.
pub(crate) struct SleeveLook {
    pub fill: Color32,
    pub ink: Color32,
    pub label: Color32,
    pub label_ink: Color32,
    pub vinyl: Color32,
    pub motif: u8,
    pub trim: u8,
}

/// How many ways a record sits on its sleeve (`SleeveLook::motif`).
pub(crate) const SLEEVE_MOTIFS: u8 = 4;

/// A crate's own look, worked out from its name, when it is from and its part of the
/// world, the same every time. Every crate of one part of the world was that part's
/// one colour: sixteen hip-hop crates from North America made a wall of one green.
/// Now each has a hue of its own, its place on a colour wheel shared out evenly among
/// the crates of its part of the world (`dig::sleeve_turn`), and its record sits as
/// its place there says, so the crates nearest it in colour hold their record another
/// way. Its tone, its label's colour and its trim are drawn by lot from its name, time
/// and place. Deep on the dark themes and pastel on the light ones (as `theme::tint`),
/// and what is written reads on what it is written on (`sleeve_ink`).
pub(crate) fn sleeve_look(cr: &crate::dig::Crate, p: &theme::Palette) -> SleeveLook {
    let step = |h: u32, b: u8| (h ^ b as u32).wrapping_mul(0x01000193);
    let lot = crate::dig::era_stamp(cr).bytes().chain([0, cr.region]).fold(cr.name.bytes().fold(0x811c9dc5u32, step), step);
    // (A crate listed nowhere has a place by lot.)
    let (place, places) = crate::dig::sleeve_turn(cr).unwrap_or(((lot % 89) as usize, 89));
    let hue = (cr.region as f32 * 47.0 + place as f32 * 360.0 / places as f32) % 360.0;
    // Four ways round the wheel, so three places either side hold theirs another way
    // (and the last place, where the wheel closes on a place that would hold it alike).
    let motif = if place + 1 == places && place % SLEEVE_MOTIFS as usize == 0 && places > 2 { 2 } else { (place % SLEEVE_MOTIFS as usize) as u8 };
    let light = p.light();
    let tones: [(f32, f32); 3] = if light { [(0.40, 0.80), (0.48, 0.76), (0.34, 0.84)] } else { [(0.34, 0.24), (0.42, 0.20), (0.30, 0.27)] };
    let (s, l) = tones[(lot >> 12) as usize % 3];
    let of = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let fill = of(theme::hsl(hue, s, l));
    // Its label, from across the colour wheel or next to it: it stands out or it sits in.
    let label_hue = hue + [150.0, 180.0, 210.0, 38.0][(lot >> 16) as usize % 4];
    let label = of(if light { theme::hsl(label_hue, 0.55, 0.28) } else { theme::hsl(label_hue, 0.55, 0.72) });
    let vinyl = of(if light { theme::hsl(hue, 0.22, 0.17) } else { theme::hsl(hue, 0.25, 0.07) });
    SleeveLook { fill, ink: sleeve_ink(fill, p.text), label, label_ink: sleeve_ink(label, p.text), vinyl, motif, trim: ((lot >> 20) % 3) as u8 }
}

/// A crate's sleeve, drawn rather than fetched: a record sleeve of its own colours
/// (`sleeve_look`), its record coming out of it one of four ways, when it is from on
/// a sticker (`dig::era_stamp`) and its family of sound stamped beside it. Its name
/// and its place are not written on it: a card says both right under its cover, and
/// said them twice. A small one (a tile's, the rail's) is its colour, a record in its
/// corner and when it is from.
fn sleeve(ui: &Ui, rect: Rect, cr: &crate::dig::Crate, radius: f32) {
    let p = pal();
    let look = sleeve_look(cr, &p);
    let w = rect.width().min(rect.height());
    ui.painter().rect_filled(rect, radius, look.fill);
    let painter = ui.painter().with_clip_rect(rect.shrink(1.0));
    let small = w < 90.0;
    // How it is trimmed: a spine down its left edge, or two stripes across a corner.
    let band = mix(look.fill, look.label, 0.55);
    let spine = if !small && look.trim == 1 { (w * 0.055).round() } else { 0.0 };
    if spine > 0.0 {
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(spine, rect.height())), 0.0, band);
    }
    if !small && look.trim == 2 {
        for off in [0.0, 0.13] {
            let (a, b) = (w * (0.44 - off), w * (0.37 - off));
            painter.add(egui::Shape::convex_polygon(vec![pos2(rect.right() - a, rect.top()), pos2(rect.right() - b, rect.top()), pos2(rect.right(), rect.top() + b), pos2(rect.right(), rect.top() + a)], band, Stroke::NONE));
        }
    }
    // The record: out of the side, out of a corner, whole, or rising from below.
    let (centre, r) = match if small { 1 } else { look.motif } {
        0 => (pos2(rect.right() + w * 0.10, rect.top() + w * 0.58), w * 0.50),
        1 => (rect.right_bottom() + vec2(w * 0.06, w * 0.06), if small { w * 0.50 } else { w * 0.74 }),
        2 => (pos2(rect.left() + w * 0.5, rect.top() + w * 0.61), w * 0.33),
        _ => (pos2(rect.left() + w * 0.5, rect.bottom() + w * 0.05), w * 0.52),
    };
    painter.circle_filled(centre, r, look.vinyl);
    let step = (r * 0.09).max(2.5);
    let mut groove = r * 0.44;
    while groove < r * 0.97 {
        painter.circle_stroke(centre, groove, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.09)));
        groove += step;
    }
    painter.circle_stroke(centre, r, Stroke::new(1.0, look.ink.gamma_multiply(0.16)));
    painter.circle_filled(centre, r * 0.36, look.label);
    painter.circle_stroke(centre, r * 0.25, Stroke::new(1.0, look.label_ink.gamma_multiply(0.28)));
    painter.circle_filled(centre, (r * 0.055).max(1.5), look.fill);
    let stamp = crate::dig::era_stamp(cr);
    if small {
        painter.text(rect.center() - vec2(w * 0.08, w * 0.08), egui::Align2::CENTER_CENTER, stamp, FontId::new((w * 0.24).clamp(9.0, 15.0), theme::bold()), look.ink);
    } else {
        let pad = (w * 0.08).clamp(7.0, 14.0);
        // When it is from, on its label's colour, as a price sticker sits on a sleeve.
        let words = painter.layout_no_wrap(stamp, FontId::new((w * 0.075).clamp(10.0, 12.5), theme::bold()), look.label_ink);
        let sticker = Rect::from_min_size(rect.min + vec2(pad + spine, pad), words.size() + vec2(12.0, 6.0));
        painter.rect_filled(sticker, sticker.height() / 2.0, look.label);
        painter.galley(sticker.min + vec2(6.0, 3.0), words, look.label_ink);
        if w >= 130.0 {
            // Its family of sound, rubber-stamped: on a plate of the sleeve's own colour,
            // so it reads there whatever of the record or the trim lies under it.
            let family = crate::dig::FAMILIES[cr.family as usize % crate::dig::FAMILIES.len()].to_uppercase();
            let words = painter.layout_no_wrap(family, FontId::new((w * 0.056).clamp(9.0, 10.5), theme::bold()), look.ink);
            let plate = Rect::from_min_size(pos2(rect.right() - pad - words.size().x - 10.0, sticker.center().y - words.size().y / 2.0 - 3.0), words.size() + vec2(10.0, 6.0));
            // (Only where there is room for it beside the sticker.)
            if plate.left() >= sticker.right() + 6.0 {
                painter.rect_filled(plate, 3.0, look.fill);
                painter.rect_stroke(plate, 3.0, Stroke::new(1.0, look.ink.gamma_multiply(0.6)), egui::StrokeKind::Inside);
                painter.galley(plate.min + vec2(5.0, 3.0), words, look.ink);
            }
        }
    }
    ui.painter().rect_stroke(rect, radius, Stroke::new(1.0, p.text.gamma_multiply(0.14)), egui::StrokeKind::Inside);
}

/// Every crate's sleeve is drawn, at a card's size and at a tile's, from what noobify
/// has: no picture is asked for (a crate not opened has no collage, so `crate_cover`
/// draws its sleeve), and what is written on it reads on its colour. A crate's card
/// draws its cover through `card_cover`, wherever cards are drawn.
#[cfg(test)]
#[test]
fn every_crate_has_a_sleeve_drawn_in_code() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let mut drawn = 0;
    for _ in 0..2 {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            for (i, cr) in crate::dig::CRATES.iter().enumerate() {
                for (side, y) in [(180.0, 0.0), (120.0, 200.0), (44.0, 340.0)] {
                    let rect = Rect::from_min_size(pos2((i % 6) as f32 * 190.0, y), vec2(side, side));
                    let before = ui.painter().add(egui::Shape::Noop);
                    sleeve(ui, rect, cr, 4.0);
                    crate_cover(ui, rect, cr, 4.0);
                    card_cover(ui, rect, &crate::dig::card(cr, None), 4.0, Kind::YtList);
                    let after = ui.painter().add(egui::Shape::Noop);
                    assert!(after.0 > before.0 + 6, "{} at {side}: nothing drawn", cr.name);
                    drawn += 1;
                }
            }
        });
        out.textures_delta.clear();
    }
    assert_eq!(drawn, crate::dig::CRATES.len() * 3 * 2);
    // What is written reads on every colour a sleeve can be: the deep tints of the
    // dark themes and the pastels of the light one, with either theme's text.
    for (fill, text) in [(Color32::from_rgb(45, 66, 88), Color32::from_rgb(236, 236, 241)), (Color32::from_rgb(88, 58, 45), Color32::from_rgb(236, 236, 241)), (Color32::from_rgb(224, 185, 185), Color32::from_rgb(24, 24, 28)), (Color32::from_rgb(185, 224, 200), Color32::from_rgb(24, 24, 28)), (Color32::from_rgb(128, 128, 128), Color32::from_rgb(120, 120, 120))] {
        let ink = sleeve_ink(fill, text);
        assert!(theme::contrast(ink, fill) >= theme::TEXT_CONTRAST, "{ink:?} on {fill:?}: {}", theme::contrast(ink, fill));
    }
    // Drawn with what is here: no picture file, no new face.
    // (Read with its lines ended one way: a Windows checkout ends them "\r\n".)
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let from = src.find("\nfn sleeve(").unwrap();
    let body = &src[from..from + src[from..].find("\n}\n").unwrap()];
    for none in ["include_bytes", "art_image", "Image::", ".png", ".jpg", "FontFamily::Name"] {
        assert!(!body.contains(none), "a sleeve uses {none}");
    }
    assert!(body.contains("sleeve_look(") && body.contains("crate::dig::era_stamp(") && body.contains("theme::bold()"));
    // Neither its name nor its place: its card says both under it.
    for twice in ["cr.name", "cr.place"] {
        assert!(!body.contains(twice), "a sleeve writes {twice}");
    }
    assert!(src.matches(&format!("{}(ui, ", "card_cover")).count() >= 5, "cards draw their cover through it");
}

/// Every word in what was drawn, in the order drawn, with where each is.
#[cfg(test)]
fn words_drawn(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Pos2)> {
    fn of(shape: &egui::Shape, into: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(t) => into.push((t.galley.text().to_owned(), t.pos)),
            egui::Shape::Vec(all) => all.iter().for_each(|s| of(s, into)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    shapes.iter().for_each(|s| of(&s.shape, &mut found));
    found
}

/// A crate's sleeve writes when it is from and its family of sound, never the crate's
/// name or its place: its card says those right under its cover, and said them twice
/// (once in the square, once below it).
#[cfg(test)]
#[test]
fn a_sleeve_writes_neither_its_crates_name_nor_its_place() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    for cr in crate::dig::CRATES {
        for side in [212.0, 180.0, 132.0, 120.0, 44.0] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 400.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| sleeve(ui, Rect::from_min_size(pos2(20.0, 20.0), vec2(side, side)), cr, 4.0));
            out.textures_delta.clear();
            let words: Vec<String> = words_drawn(&out.shapes).into_iter().map(|(w, _)| w).collect();
            let family = crate::dig::FAMILIES[cr.family as usize].to_uppercase();
            let stamp = crate::dig::era_stamp(cr);
            assert!(words.contains(&stamp), "{} at {side}: no era on it, {words:?}", cr.name);
            for word in &words {
                assert!(*word == stamp || *word == family, "{} at {side} writes {word:?}", cr.name);
                assert!(word != cr.name && word != cr.place, "{} at {side} writes its {word:?} twice", cr.name);
            }
        }
    }
}

/// A crate's card is the same card whether its cover is its sleeve or its collage: as
/// large, in the same place, its name and its place written once each under the
/// cover at the same spots, so a collage arriving moves nothing.
#[cfg(test)]
#[test]
fn a_collage_arriving_moves_nothing_on_its_card() {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let cr = &crate::dig::CRATES[0];
    let tag = crate::limits::Tag { run: crate::dig::counts::new_run(), ..Default::default() };
    crate::limits::with_tag(tag, || {
        let shown = |art: Option<String>| {
            let mut rects = Vec::new();
            let mut words = Vec::new();
            // (Twice: a first frame lays out, the second is as it is seen.)
            for _ in 0..2 {
                rects.clear();
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1024.0, 680.0))), ..Default::default() };
                let mut out = ctx.run_ui(input, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
                        for c in [crate::dig::card(cr, art.clone()), crate::dig::card(&crate::dig::CRATES[1], None)] {
                            rects.push(card(ui, &c, Kind::YtList, 180.0).1.rect);
                        }
                    });
                });
                out.textures_delta.clear();
                words = words_drawn(&out.shapes);
            }
            let at = |what: &str| words.iter().filter(|(w, _)| w == what).map(|(_, at)| *at).collect::<Vec<_>>();
            (rects, at(cr.name), at(cr.place))
        };
        assert_eq!(crate::dig::collage(cr.name), None);
        let sleeved = shown(None);
        let songs: Vec<crate::api::Track> = (0..4).map(|n| crate::api::Track { uri: format!("youtube:CardStays{n:03}"), art: Some(format!("file:///nowhere/card-stays-{n}.jpg")), ..Default::default() }).collect();
        assert!(crate::dig::note_collage(cr, &songs));
        let collaged = shown(crate::dig::collage(cr.name).map(|[first, ..]| first));
        assert_eq!(sleeved.0, collaged.0, "the cards moved or changed size");
        assert_eq!(sleeved.0[0].size(), vec2(180.0, 180.0 + 46.0));
        // Its name and its place: once each, under the cover, where they were.
        assert_eq!((sleeved.1.len(), sleeved.2.len()), (1, 1), "written {:?} {:?}", sleeved.1, sleeved.2);
        assert_eq!((&sleeved.1, &sleeved.2), (&collaged.1, &collaged.2));
        assert!(sleeved.1[0].y >= sleeved.0[0].top() + 180.0 && sleeved.2[0].y > sleeved.1[0].y);
    });
    // And the room a card takes is its width alone: nothing of its cover says how tall.
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let from = src.find("\nfn card(ui: &mut Ui").unwrap();
    assert!(src[from..].contains("ui.allocate_exact_size(vec2(width, width + 46.0), Sense::click())"));
}

/// No two crates of one part of the world wear the same sleeve: each has a colour of
/// its own (they were all their part's one: North America's sixteen hip-hop crates a
/// wall of one green), crates listed together are far apart on the colour wheel, and
/// the ones nearest each other in colour hold their record another way. In the dark
/// themes and the light ones alike.
#[cfg(test)]
#[test]
fn neighbouring_crates_wear_different_sleeves() {
    let hue_of = |c: Color32| {
        let (r, g, b) = (c.r() as f32, c.g() as f32, c.b() as f32);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let h = if max == min { 0.0 } else if max == r { 60.0 * ((g - b) / (max - min)) } else if max == g { 60.0 * (2.0 + (b - r) / (max - min)) } else { 60.0 * (4.0 + (r - g) / (max - min)) };
        h.rem_euclid(360.0)
    };
    let apart = |a: f32, b: f32| ((a - b).abs() % 360.0).min(360.0 - (a - b).abs() % 360.0);
    let palettes: Vec<theme::Palette> = theme::THEMES.iter().filter_map(|t| t.palette).collect();
    assert!(palettes.iter().any(|p| p.light()) && palettes.iter().any(|p| !p.light()), "a dark theme and a light one");
    for p in &palettes {
        for region in 0..crate::dig::REGIONS.len() as u8 {
            let of: Vec<&crate::dig::Crate> = crate::dig::CRATES.iter().filter(|c| c.region == region).collect();
            let looks: Vec<SleeveLook> = of.iter().map(|cr| sleeve_look(cr, p)).collect();
            for i in 0..of.len() {
                for j in 0..i {
                    let (a, b) = (&looks[i], &looks[j]);
                    assert_ne!(a.fill, b.fill, "{} and {} are one colour", of[i].name, of[j].name);
                    let gap = apart(hue_of(a.fill), hue_of(b.fill));
                    assert!(gap >= 20.0 || a.motif != b.motif || (a.label, a.trim) != (b.label, b.trim), "{} and {} look alike: {gap} apart, record {} and {}", of[i].name, of[j].name, a.motif, b.motif);
                }
                // (Listed together, as a shelf of one scene's crates often shows them.)
                if i > 0 {
                    let gap = apart(hue_of(looks[i].fill), hue_of(looks[i - 1].fill));
                    assert!(gap >= 90.0, "{} and {} are {gap} apart", of[i].name, of[i - 1].name);
                }
            }
        }
        // North America's hip-hop, the wall of one green: sixteen crates, sixteen colours.
        let wall: Vec<Color32> = crate::dig::CRATES.iter().filter(|c| c.region == 8 && c.family == 4).map(|cr| sleeve_look(cr, p).fill).collect();
        assert!(wall.len() >= 12, "{}", wall.len());
        let mut hues: Vec<f32> = wall.iter().map(|c| hue_of(*c)).collect();
        hues.sort_by(f32::total_cmp);
        assert!(hues.windows(2).all(|w| w[1] - w[0] >= 4.0), "{hues:?}");
        assert!(hues.last().unwrap() - hues[0] >= 180.0, "they span the wheel: {hues:?}");
    }
    // The same every time, and from its name, its time and its place: another crate of
    // the same place is another colour, the same crate asked twice is the same.
    let p = palettes[0];
    let (a, b) = (&crate::dig::CRATES[0], &crate::dig::CRATES[1]);
    assert_eq!((sleeve_look(a, &p).fill, sleeve_look(a, &p).motif), (sleeve_look(a, &p).fill, sleeve_look(a, &p).motif));
    assert_ne!(sleeve_look(a, &p).fill, sleeve_look(b, &p).fill);
    assert!(crate::dig::CRATES.iter().map(|cr| sleeve_look(cr, &p).motif).collect::<std::collections::HashSet<u8>>().len() == SLEEVE_MOTIFS as usize);
}

/// Bytes as people read them: "640 MB", "1.7 GB".
fn gb(bytes: u64) -> String {
    if bytes < 1_000_000_000 { format!("{} MB", (bytes / 1_000_000).max(1)) } else { format!("{:.1} GB", bytes as f64 / 1e9) }
}

/// A pill-shaped toggle.
/// `count` values read evenly across `src`, blending between neighbours.
fn resample(src: &[f32], count: usize) -> Vec<f32> {
    if src.is_empty() || count == 0 {
        return vec![0.0; count];
    }
    (0..count)
        .map(|i| {
            let at = i as f32 * (src.len() - 1) as f32 / (count.max(2) - 1) as f32;
            let (a, k) = (at.floor() as usize, at.fract());
            src[a] * (1.0 - k) + src[(a + 1).min(src.len() - 1)] * k
        })
        .collect()
}

/// The spectrum laid out left to right with the bass in the middle: treble, bass, treble.
fn mirrored(src: &[f32], count: usize) -> Vec<f32> {
    let half = resample(src, count.max(4) / 2);
    half.iter().rev().chain(half.iter()).copied().collect()
}

fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
    let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * k.clamp(0.0, 1.0)) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

/// Colour for a point `k` (0 to 1) along the visualiser, from its centre to its
/// edges: the playing song's vibe (see `vibe`), or the theme's two accents with no
/// song or with the vibes turned off. As the song lifts, the colours climb from the
/// vibe's main colour into its bright one and its flare; in quiet stretches they sink
/// towards its deep end and dim a little.
fn spectrum_color(k: f32) -> Color32 {
    let p = pal();
    let k = k.clamp(0.0, 1.0);
    let vibe = crate::vibe::now().filter(|_| crate::vibe::ON.load(std::sync::atomic::Ordering::Relaxed));
    let Some(([deep, main, bright, flare], lift, loud)) = vibe else {
        return mix(p.accent, p.accent2, k);
    };
    let centre = main.lerp_to_gamma(bright, 0.3 + 0.7 * lift);
    // The edges: the deep end in quiet, the flare at a peak.
    let low_edge = main.lerp_to_gamma(deep, 0.25);
    let edge = if lift < 0.5 { low_edge.lerp_to_gamma(main, lift * 2.0) } else { main.lerp_to_gamma(flare, (lift - 0.5) * 1.6) };
    let color = mix(centre, edge, k);
    // Quiet passages are a little muted. (How it stands out on what it is drawn on,
    // pale or dark, is the ink's to see to: `theme::VizInk`.)
    let energy = (loud * 2.0).min(1.0);
    let shine = 0.86 + 0.14 * energy;
    let [r, g, b, _] = color.to_array();
    Color32::from_rgb((r as f32 * shine) as u8, (g as f32 * shine) as u8, (b as f32 * shine) as u8)
}

/// A smooth filled curve through `values`, rising from `floor`, as `ink` draws it.
/// `strength` scales how solid it is; `outline` adds a bright line along the top.
fn draw_wave(ui: &Ui, area: Rect, floor: f32, values: &[f32], strength: f32, outline: bool, ink: &theme::VizInk) {
    if values.len() < 2 {
        return;
    }
    // Two rounds of neighbour averaging turn the bands into a flowing line.
    let mut v = values.to_vec();
    for _ in 0..2 {
        let raw = v.clone();
        for i in 0..v.len() {
            v[i] = (raw[i.saturating_sub(1)] + raw[i] * 2.0 + raw[(i + 1).min(raw.len() - 1)]) / 4.0;
        }
    }
    let height = floor - area.top();
    let (mut mesh, mut line) = (egui::Mesh::default(), Vec::with_capacity(v.len()));
    let mut edge = None;
    for (i, h) in v.iter().enumerate() {
        let k = i as f32 / (v.len() - 1) as f32;
        let color = ink.color(spectrum_color((k - 0.5).abs() * 2.0));
        edge = edge.or(ink.edge(color));
        let top = pos2(area.left() + area.width() * k, floor - (h * height).max(1.0));
        mesh.colored_vertex(pos2(top.x, floor), color.gamma_multiply(ink.alpha(0.05 * strength)));
        mesh.colored_vertex(top, color.gamma_multiply(ink.alpha((0.25 + 0.5 * h) * strength)));
        if i > 0 {
            let n = (i * 2) as u32;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
        line.push(top);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if outline {
        let accent = ink.color(pal().accent);
        ui.painter().add(egui::Shape::line(line.clone(), Stroke::new(5.0, accent.gamma_multiply(ink.alpha(0.12)))));
        ui.painter().add(egui::Shape::line(line, Stroke::new(1.5, ink.toward_glint(accent, 0.35).gamma_multiply(0.9))));
    } else if let Some(edge) = edge {
        // Too close to what is under it to read on its own: a fine line along its top.
        ui.painter().add(egui::Shape::line(line, Stroke::new(1.0, edge.gamma_multiply(ink.alpha(0.6 * strength)))));
    }
}

/// `--bar-viz-lively`, a developer switch to try out: the player bar's wave (or bars)
/// livelier, as `livelier` makes it.
fn bar_viz_lively() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::args::all().any(|a| a == "--bar-viz-lively"))
}

/// The player bar's `values` (as `mirrored` lays them out, the bass in the middle)
/// livelier: spread further from their mean, so the shape moves more, and lifted in
/// the middle as a kick lands (`beat`, 1 as it lands down to 0).
fn livelier(values: &[f32], beat: f32) -> Vec<f32> {
    let n = values.len().max(1) as f32;
    let mean = values.iter().sum::<f32>() / n;
    let beat = beat.clamp(0.0, 1.0);
    values
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            let from_middle = ((i as f32 + 0.5) / n - 0.5).abs() * 2.0;
            (mean + (h - mean) * 1.7 + beat * 0.35 * (1.0 - from_middle).powi(2)).clamp(0.0, 1.0)
        })
        .collect()
}

/// Faint rounded bars along the bottom of the player bar, one per value, coloured
/// like the rest of the visualisers.
fn draw_bar_bars(ui: &Ui, area: Rect, values: &[f32], ink: &theme::VizInk) {
    if values.is_empty() {
        return;
    }
    let step = area.width() / values.len() as f32;
    let w = (step * 0.6).max(2.0);
    for (i, h) in values.iter().enumerate() {
        let k = i as f32 / (values.len().max(2) - 1) as f32;
        let color = ink.color(spectrum_color((k - 0.5).abs() * 2.0));
        let x = area.left() + step * (i as f32 + 0.5);
        let top = area.bottom() - (h * area.height()).max(2.0);
        let rect = snap(ui, Rect::from_min_max(pos2(x - w / 2.0, top), pos2(x + w / 2.0, area.bottom())));
        let round = egui::CornerRadius { nw: (w / 2.0) as u8, ne: (w / 2.0) as u8, sw: 0, se: 0 };
        let a = ink.alpha(0.18 + 0.3 * h);
        ui.painter().rect_filled(rect, round, color.gamma_multiply(a));
        if let Some(edge) = ink.edge(color) {
            ui.painter().rect_stroke(rect, round, Stroke::new(1.0, edge.gamma_multiply(a.max(0.4))), egui::StrokeKind::Inside);
        }
    }
}

/// The frame of a window asked over the app (a playlist's name, ending a party): in
/// the middle of it, solid, with a soft shadow.
pub(crate) fn dialog_frame() -> egui::Frame {
    let p = pal();
    egui::Frame::new()
        .fill(p.bg.to_opaque())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(14.0)
        .shadow(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if p.light() { 55 } else { 110 }) })
        .inner_margin(egui::Margin::same(18))
}

/// Shared elevated popover frame matching Settings V2 cards and `dialog_frame()`.
pub(crate) fn popover_frame() -> egui::Frame {
    let p = pal();
    egui::Frame::new()
        .fill(p.bg.to_opaque())
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(12.0)
        .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if p.light() { 45 } else { 110 }) })
        .inner_margin(egui::Margin::same(14))
}

/// Viewport-clamped width for centered dialogs and modals.
pub(crate) fn modal_width(viewport_w: f32, margin: f32, min_w: f32, max_w: f32) -> f32 {
    (viewport_w - margin).clamp(min_w, max_w)
}

/// Centered `egui::Modal` using the unified `dialog_frame()` chrome and dimmed backdrop.
fn centered_modal<R>(ctx: &egui::Context, id: &'static str, add: impl FnOnce(&mut Ui) -> R) -> egui::ModalResponse<R> {
    egui::Modal::new(egui::Id::unique(id))
        .frame(dialog_frame())
        .backdrop_color(Color32::from_black_alpha(120))
        .show(ctx, add)
}

/// Whether `local_edit_ui` allows saving: a non-blank title is required.
pub(crate) fn local_edit_can_save(title: &str) -> bool {
    !title.trim().is_empty()
}

/// App-owned overlay flags checked by `App::any_overlay_open`.
#[derive(Clone, Copy, Default)]
struct OverlayFlags {
    dialog: bool,
    end_party_ask: bool,
    local_edit: bool,
    versions: bool,
    news: bool,
    feedback: bool,
    save_to: bool,
    download_ask: bool,
    export_ask: bool,
    download_fails: bool,
    shortcuts: bool,
    video_full: bool,
    popup_was_open: bool,
}

fn overlay_is_open(f: OverlayFlags, ctx: &egui::Context, include_shortcuts: bool) -> bool {
    (include_shortcuts && f.shortcuts) || overlay_is_open_above_drawer(OverlayFlags { shortcuts: false, ..f }, ctx) || queue_drawer_shown(ctx)
}

/// Whether anything is open that's drawn over the queue drawer (or would take Escape
/// first): every overlay but the drawer itself, the shortcuts sheet included.
fn overlay_is_open_above_drawer(f: OverlayFlags, ctx: &egui::Context) -> bool {
    f.shortcuts
        || f.dialog
        || f.end_party_ask
        || f.local_edit
        || f.versions
        || f.news
        || f.feedback
        || f.save_to
        || f.download_ask
        || f.export_ask
        || f.download_fails
        || f.video_full
        || f.popup_was_open
        || crate::party_log::showing().is_some()
        || crate::member_stats::is_open(ctx)
        || crate::member_stats::own_is_open(ctx)
        || crate::web_card::is_open()
        || egui::Popup::is_any_open(ctx)
}

/// Whether a window is open over the app that keeps the keyboard to itself: a dialog
/// or a sheet (see `keys::hold`), one's own stats card over the window among them. Not
/// a menu, the queue's drawer, a floating card or the video filling the screen: Space
/// still pauses under those, as it did.
fn shortcuts_held(f: OverlayFlags, ctx: &egui::Context) -> bool {
    // (Every flag named: one added for a new window doesn't build until it is put
    // on one side or the other here.)
    let OverlayFlags { dialog, end_party_ask, local_edit, versions, news, feedback, save_to, download_ask, export_ask, download_fails, shortcuts, video_full: _, popup_was_open: _ } = f;
    shortcuts || dialog || end_party_ask || local_edit || versions || news || feedback || save_to || download_ask || export_ask || download_fails || crate::party_log::showing().is_some() || crate::member_stats::own_is_open(ctx) || crate::web_card::is_open()
}

/// Whether Escape this frame is the queue drawer's to close it: it's open, nothing is
/// over it, and no text box wants the key.
fn drawer_takes_escape(open: bool, f: OverlayFlags, ctx: &egui::Context) -> bool {
    open && !overlay_is_open_above_drawer(f, ctx) && !ctx.egui_wants_keyboard_input()
}

/// For how long full screen video's controls stay after the pointer last moved (s).
const VIDEO_HUD_HOLD: f64 = 2.5;

/// Whether full screen video's controls show, `still` seconds after the pointer last
/// moved.
fn video_hud_shows(still: f64) -> bool {
    (0.0..VIDEO_HUD_HOLD).contains(&still)
}

/// Where the queue (or the party's view) goes when it's asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum QueueAs {
    /// Not asked for.
    Hidden,
    /// Beside the page, a panel of its own.
    Side,
    /// Over the page, a drawer from the right: the window is too narrow for it beside.
    Drawer,
}

/// The queue as the app starts (`show_queue`, `queue_drawer`): wanted, beside the page
/// where there's room, and no drawer asked for.
pub(crate) const QUEUE_AT_START: (bool, bool) = (true, false);

/// The narrowest window the queue fits beside the page in: Now Playing, with no
/// library beside it, spares the room sooner.
fn queue_side_from(focus: bool) -> f32 {
    if focus { 760.0 } else { 1000.0 }
}

/// Where the queue goes for a window `window_w` wide (`focus`: on Now Playing). Too
/// narrow for it beside the page, it is a drawer over the page, and only when `drawer`:
/// asked for on a narrow window, never opened over the page on its own.
fn queue_as(show_queue: bool, drawer: bool, window_w: f32, focus: bool) -> QueueAs {
    match (show_queue, window_w >= queue_side_from(focus)) {
        (false, _) => QueueAs::Hidden,
        (true, true) => QueueAs::Side,
        (true, false) if drawer => QueueAs::Drawer,
        (true, false) => QueueAs::Hidden,
    }
}

/// The side panel is on screen (see `queue_as`), for a window that is `narrow`.
fn side_open(show_queue: bool, drawer: bool, narrow: bool) -> bool {
    show_queue && (drawer || !narrow)
}

/// How wide the queue's drawer is over a page `room_w` wide.
fn queue_drawer_width(room_w: f32) -> f32 {
    (room_w - 24.0).clamp(260.0, 340.0)
}

fn queue_drawer_id() -> egui::Id {
    egui::Id::unique("queue-drawer-open")
}

/// Says the queue's drawer is open this frame (for `queue_drawer_shown`).
fn mark_queue_drawer(ctx: &egui::Context) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(queue_drawer_id(), frame));
}

/// Whether the queue's drawer is open: drawn open this frame or the last.
fn queue_drawer_shown(ctx: &egui::Context) -> bool {
    let frame = ctx.cumulative_frame_nr();
    ctx.data(|d| d.get_temp::<u64>(queue_drawer_id())).is_some_and(|at| at + 1 >= frame)
}

/// How strongly Now Playing shows the song's cover behind itself: not on Midnight,
/// whose black no cover tints.
fn now_cover() -> f32 {
    if pal().black() { 0.0 } else { 0.42 }
}


/// How long the visualiser across the app takes between the pages and Now Playing,
/// and to fade in or out behind the pages (seconds).
const WIDE_EASE: f32 = 0.6;

/// Where the visualiser across the app is drawn in a frame: behind the tiles, before
/// them, or over the pages, after them (see `App::paint_wide_viz`).
#[derive(PartialEq, Clone, Copy)]
enum Depth {
    Behind,
    Front,
}

/// How near Now Playing the visualiser across the app is, `forward` of the way there
/// in time (see `App::viz_forward`): the one curve its place, its strength, its
/// depths, the tiles over it and Now Playing's cover and glow all move on.
fn wide_viz_near(forward: f32) -> f32 {
    egui::emath::easing::cubic_in_out(forward.clamp(0.0, 1.0))
}

/// How much of the visualiser across the app is drawn behind the tiles and how much
/// over the page, `forward` of the way to Now Playing (see `App::viz_forward`): it
/// passes from behind to over as near as it is (see `wide_viz_near`), and together
/// they are always the whole of it. With no place of its own on Now Playing
/// (`placed` false: Theater, a video, no visualiser there) it never comes over the
/// page: all of it stays behind the tiles, where it fades.
fn wide_viz_depths(forward: f32, placed: bool) -> (f32, f32) {
    if !placed {
        return (1.0, 0.0);
    }
    let front = wide_viz_near(forward);
    (1.0 - front, front)
}

/// How Now Playing's visualiser draws, on Now Playing's ground: the one across the
/// app draws the same, so its colours are Now Playing's wherever it is.
fn now_ink() -> theme::VizInk {
    theme::VizInk::on(theme::viz_ground(now_cover(), true))
}

/// Whether the party's head count, `count_w` wide and 10 points after the heading
/// ending at `words_right`, clears the menu button starting at `more_left`.
fn party_count_fits(words_right: f32, count_w: f32, more_left: f32) -> bool {
    words_right + 10.0 + count_w <= more_left - 6.0
}

/// How far in the party's heading starts, while in one: where its people's pictures
/// do, under it (see `member_row`: a picture 32 wide, its middle 21 in).
const PARTY_RAIL: f32 = 5.0;

/// A party's heading, in the `row` at the top of its view: its name on the rail its
/// people's pictures are on, in the bold face at 17 points, and after it how many of
/// the 10 it holds are in it (`n`), on a quiet capsule, where that fits before `ends`
/// (the menu button, or the close button when there is no menu).
fn party_heading(ui: &Ui, row: Rect, heading: &str, n: usize, ends: f32) {
    let p = pal();
    let room = Rect::from_min_max(pos2(row.left() + PARTY_RAIL, row.top()), pos2(ends - 6.0, row.bottom()));
    let (words, _) = line_in(ui, room, heading, FontId::new(17.0, theme::bold()), p.text);
    let font = FontId::monospace(11.5);
    let count = ui.painter().layout_no_wrap(format!("{n}/10"), font.clone(), p.dim);
    let badge = Rect::from_min_size(pos2(words.right() + 10.0, row.center().y - 9.0), vec2(count.size().x + 14.0, 18.0));
    if party_count_fits(words.right(), badge.width(), ends) {
        ui.painter().rect_filled(badge, 9.0, p.hover.gamma_multiply(0.55));
        ui.painter().galley(pos2(badge.center().x - count.size().x / 2.0, text_top(ui, &font, badge.center().y)), count, p.dim);
    }
}

/// Where Now Playing lays itself out in `room`, the room inside the page's tile.
fn now_full(room: Rect) -> Rect {
    room.shrink2(vec2(18.0, 6.0))
}

/// How tall Now Playing's visualiser is in `full_h` of room: shorter beside lyrics,
/// more room without them.
fn now_viz_height(full_h: f32, has_words: bool) -> f32 {
    if has_words { (full_h * 0.26).clamp(80.0, 190.0) } else { (full_h * 0.3).clamp(90.0, 230.0) }
}

/// Room above Now Playing's cover and lyrics for their switches.
const NOW_SWITCHES: f32 = 36.0;
/// The gap between Now Playing's visualiser and what is above it.
const NOW_VIZ_GAP: f32 = 18.0;
/// Shorter than this, Now Playing's visualiser is left out.
const NOW_VIZ_LEAST: f32 = 56.0;

/// The height of Now Playing's room in the usual window (1280 by 800 at the usual
/// size, library folded, queue shut).
const NOW_USUAL_H: f32 = 588.0;

/// How tall Now Playing's visualiser is in `full_h` of room when the cover (never
/// shorter than `least_art`) and the `text_h` of words under it come first: as
/// `now_viz_height`, less whatever they need in a short window, and none at all once
/// too little is left for it.
///
/// In a page shorter than the usual one (a larger interface size, a maximised window
/// on a small screen) it also gives way so the picture keeps the share of the page
/// it has in the usual window, at most half: no more than `most_art`, the tallest the
/// page's width lets the picture be (0 where it can't grow, stacked). From the usual
/// page up it is as tall as ever.
fn now_viz_fit(full_h: f32, has_words: bool, least_art: f32, text_h: f32, most_art: f32) -> f32 {
    let room = (full_h - NOW_SWITCHES - NOW_VIZ_GAP - (least_art + text_h)).max(0.0);
    let mut tall = now_viz_height(full_h, has_words).min(room);
    if full_h < NOW_USUAL_H {
        let usual = NOW_USUAL_H - NOW_SWITCHES - NOW_VIZ_GAP - now_viz_height(NOW_USUAL_H, has_words) - text_h;
        let keep = (full_h * (usual / NOW_USUAL_H).min(0.5)).min(most_art);
        tall = tall.min((full_h - NOW_SWITCHES - NOW_VIZ_GAP - text_h - keep).max(0.0));
    }
    if tall < NOW_VIZ_LEAST { 0.0 } else { tall }
}

/// The shortest Now Playing draws its cover (or video, `wide`) in each layout.
fn now_art_least(wide: bool, has_words: bool, stacked: bool) -> f32 {
    match (stacked, wide, has_words) {
        (true, _, _) => 70.0,
        (_, true, true) => 200.0 * 9.0 / 16.0,
        (_, true, false) => 160.0 * 9.0 / 16.0,
        (_, false, true) => 110.0,
        (_, false, false) => 90.0,
    }
}

/// How tall the words under Now Playing's cover are: title and artist, and outside
/// Theater the album and a line for each of `fact_lines`.
fn now_text_h(theater: bool, fact_lines: usize) -> f32 {
    if theater { 58.0 } else { 84.0 + fact_lines as f32 * 19.0 }
}

/// The lyrics' sizes, sung and not, for a text font whose letters are `advance_em`
/// wide on average (see `theme::text_advance_em`). Sized against JetBrains Mono's
/// 17 and 22 points, so a line takes about its width; a narrower face is let grow by
/// a quarter at most, keeping a few rows more on the page. A list of chapters is
/// smaller, in any font.
/// A Genius note on a lyric line (Settings → Lyric notes). Resting, a quiet dotted
/// underline in the line's own ink; pointed at (the line, or the note once it is open),
/// the note in a smoked-glass card just under the line, Genius named on it with a link
/// to the note there.
fn lyric_note(ui: &Ui, line: &egui::Response, note: &crate::genius::Note, ink: Color32, id: egui::Id) {
    let r = line.rect;
    let dot = ink.gamma_multiply(0.5);
    let mut x = r.left() + 1.0;
    while x < r.right() {
        ui.painter().circle_filled(pos2(x, r.bottom() + 1.5), 0.8, dot);
        x += 4.0;
    }
    let ctx = ui.ctx();
    let over_card = ctx.data(|d| d.get_temp::<Rect>(id)).is_some_and(|card| ctx.pointer_hover_pos().is_some_and(|at| card.expand(4.0).contains(at)));
    if !line.hovered() && !over_card {
        ctx.data_mut(|d| d.remove::<Rect>(id));
        return;
    }
    let light = pal().light();
    let body: String = if note.body.chars().count() > 600 { note.body.chars().take(600).chain(std::iter::once('…')).collect() } else { note.body.clone() };
    let card = egui::Area::new(id).order(egui::Order::Foreground).constrain(true).fixed_pos(pos2(r.left(), r.bottom() + 3.0)).show(ctx, |ui| {
        egui::Frame::new()
            .fill(Color32::from_black_alpha(if light { 205 } else { 220 }))
            .stroke(Stroke::new(1.0, Color32::from_white_alpha(30)))
            .corner_radius(10)
            .inner_margin(12)
            .shadow(egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: Color32::from_black_alpha(90) })
            .show(ui, |ui| {
                ui.set_max_width(340.0);
                ui.label(RichText::new(body).size(13.0).color(Color32::from_gray(232)));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Genius").size(11.0).strong().color(Color32::from_rgb(255, 255, 100)));
                    if ui.link(RichText::new("Open the note").size(11.0).color(Color32::from_gray(190))).on_hover_text(&note.url).clicked() {
                        crate::remote::open_url(&note.url);
                    }
                });
            });
    });
    ctx.data_mut(|d| d.insert_temp(id, card.response.rect));
}

fn lyric_sizes(listing: bool, advance_em: f32) -> (f32, f32) {
    if listing {
        return (18.0, 15.0);
    }
    // (To a hundredth of a point: JetBrains Mono's 0.6 comes out at exactly 17.)
    let plain = ((17.0 * 0.6 / advance_em * 100.0).round() / 100.0).clamp(17.0, 21.25);
    (plain * 22.0 / 17.0, plain)
}

/// Where Now Playing's boxes go (see `now_layout`).
#[derive(Clone, Copy, Debug, PartialEq)]
struct NowLayout {
    /// The picture's width: the cover's side, or the video's width.
    side: f32,
    /// The cover or video.
    art: Rect,
    /// The picture and the words under it (beside it, stacked).
    info: Rect,
    /// The title, artist and the lines under them.
    text: Rect,
    /// The lyrics' column (nothing without lyrics).
    lyrics: Rect,
    /// A narrow page: the cover above the lyrics instead of beside them.
    stacked: bool,
}

/// Where Now Playing puts its picture, the words under it and the lyrics in `top`,
/// the room under the switches: a cover, or a video (`wide`), with or without lyrics
/// (`has_words`), in Theater or not, the video taking `share` of the width beside
/// lyrics, and `fact_lines` more lines under the album. Only the page's geometry goes
/// in: the font can't change any of it.
#[cfg(test)]
fn now_layout(top: Rect, wide: bool, has_words: bool, theater: bool, share: f32, fact_lines: usize) -> NowLayout {
    now_layout_in(top, wide, has_words, theater, share, fact_lines, NOW_LYRICS_MOST)
}

/// `now_layout`, the lyrics beside the picture held to `measure` at the widest.
fn now_layout_in(top: Rect, wide: bool, has_words: bool, theater: bool, share: f32, fact_lines: usize, measure: f32) -> NowLayout {
    // Narrow windows stack the cover above the lyrics instead of beside them.
    let stacked = has_words && top.width() < 620.0;
    let text_h = now_text_h(theater, fact_lines);
    let side = if wide && !has_words {
        ((top.height() - text_h) * 16.0 / 9.0).min(top.width()).clamp(160.0, 3200.0)
    } else if wide && stacked {
        (top.height() * 0.34).clamp(70.0, 200.0) * 16.0 / 9.0
    } else if wide {
        ((top.height() - text_h) * 16.0 / 9.0).min(top.width() * share).clamp(200.0, 2400.0)
    } else if !has_words {
        (top.height() - text_h).min(top.width()).clamp(90.0, 460.0)
    } else if stacked {
        (top.height() * 0.34).clamp(70.0, 200.0)
    } else {
        (top.height() - text_h).min(top.width() * 0.42).clamp(110.0, 520.0)
    };
    let art_h = if wide { side * 9.0 / 16.0 } else { side };
    // Beside the lyrics the cover starts at the top, so the switches sit on the top
    // edge of the cover and lyrics.
    let info = if has_words && !stacked {
        // (Theater: level with the middle of the room, which the video now fills.)
        let down = if theater { ((top.height() - art_h - text_h) / 2.0).max(0.0) } else { 0.0 };
        Rect::from_min_size(top.min + vec2(0.0, down), vec2(side, art_h + text_h))
    } else if stacked {
        Rect::from_min_size(top.min, vec2(top.width(), art_h))
    } else {
        Rect::from_center_size(top.center(), vec2(top.width().min(side.max(420.0)), art_h + text_h))
    };
    let art = if stacked { Rect::from_min_size(info.min, vec2(side, art_h)) } else { Rect::from_min_size(pos2(info.center().x - side / 2.0, info.top()), vec2(side, art_h)) };
    let text = if stacked { Rect::from_min_max(pos2(art.right() + 16.0, art.top()), info.max) } else { Rect::from_min_max(pos2(info.left(), art.bottom() + 12.0), info.max) };
    // Beside the cover the lyrics start level with its top and end level with the
    // bottom of its title, so the sung line (held in the middle) is level with the
    // middle of the cover and its title.
    let lyrics = if !has_words {
        Rect::NOTHING
    } else if stacked {
        Rect::from_min_max(pos2(top.left(), info.bottom() + 14.0), top.max)
    } else {
        Rect::from_min_max(pos2(info.right() + 40.0, info.top()), pos2(top.right(), info.bottom()))
    };
    // On a wide page the lyrics are held to a measure that reads comfortably, and the
    // picture and lyrics together are centred in it, rather than lines lost at the left
    // of a column running to the far edge. (Not stacked, nor in Theater, where the
    // video fills the room.)
    if has_words && !stacked && !theater && lyrics.width() > measure {
        let by = vec2((lyrics.width() - measure) / 2.0, 0.0);
        let lyrics = Rect::from_min_size(lyrics.min + by, vec2(measure, lyrics.height()));
        return NowLayout { side, art: art.translate(by), info: info.translate(by), text: text.translate(by), lyrics, stacked };
    }
    NowLayout { side, art, info, text, lyrics, stacked }
}

/// The widest Now Playing's lyrics are beside the picture, in points: a sung line of
/// some 60 letters. Wider than they are in the usual window (1280 by 800, at most 823
/// points, with two lines of samples under the cover), so that one doesn't move.
const NOW_LYRICS_MOST: f32 = 840.0;


/// Whether tempo, key and samples are pinned under the title (`u8::MAX`: not read yet).
static INFO_PINNED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);

/// What Now Playing's video pill shows, clicked through in turn: Off, Video, Theater,
/// and Off again. Theater wants the video shown in full (`wide`, from `video::gate`:
/// it is shown, and the window allows it); without that it is Off and Video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VideoMode {
    Off,
    Video,
    Theater,
}

impl VideoMode {
    /// From the settings (`video`, `theater`): Theater stays set in a narrow window,
    /// where it shows as Video.
    fn of(video_on: bool, theater: bool, wide: bool) -> Self {
        match (video_on, theater && wide) {
            (false, _) => VideoMode::Off,
            (true, true) => VideoMode::Theater,
            (true, false) => VideoMode::Video,
        }
    }

    fn next(self, wide: bool) -> Self {
        match self {
            VideoMode::Off => VideoMode::Video,
            VideoMode::Video if wide => VideoMode::Theater,
            _ => VideoMode::Off,
        }
    }

    /// "Video" (dim while off) or "Theater".
    fn label(self) -> &'static str {
        if self == VideoMode::Theater { "Theater" } else { "Video" }
    }
}

/// Sync (audio source, timing, recovery) is offered while there is something to time:
/// a video showing, or lyrics that follow the song.
fn sync_shown(video_showing: bool, synced_lyrics: bool) -> bool {
    video_showing || synced_lyrics
}

/// Whether tempo, key and samples stay under the title rather than behind the pill:
/// `--pin-info` for a look, else Settings' "Pin track info" (or the pill's own Pin).
pub(crate) fn info_pinned() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let mut on = INFO_PINNED.load(Relaxed);
    if on == u8::MAX {
        on = (crate::args::all().any(|a| a == "--pin-info") || config::load().pin_track_info) as u8;
        INFO_PINNED.store(on, Relaxed);
    }
    on == 1
}

/// Pinned or not, in Settings or the pill.
pub(crate) fn set_info_pinned(on: bool) {
    INFO_PINNED.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Now Playing's visualiser, `tall`, along the bottom of `full` (see `now_full`).
fn now_viz_area(full: Rect, tall: f32) -> Rect {
    Rect::from_min_max(pos2(full.left(), full.bottom() - tall), full.max)
}

/// Visualiser look `style` (see `scenes::LOOKS`) in `area`, `scene` remembering it
/// between frames, coloured by `color` (as `spectrum_color`) as `ink` draws it on what
/// is under it; Off draws nothing.
fn draw_look(scene: &mut crate::scenes::Scene, ui: &Ui, area: Rect, style: u8, bars: &[f32], peaks: &[f32], beat: f32, color: impl Fn(f32) -> Color32, ink: &theme::VizInk) {
    let color = |k: f32| ink.color(color(k));
    match style {
        crate::scenes::OFF => {}
        crate::scenes::CLASSIC => draw_spectrum(ui, area, bars, peaks, color, ink),
        _ => scene.draw(ui, area, style, bars, peaks, beat, color, ink),
    }
}

/// Music made up for when none is heard: `count` bands on a bass-heavy slope, a kick
/// twice a second, and the kick itself (1 as it lands, down to 0). `lift` scales it,
/// 1 for screenshots, less for something that should only stir.
fn made_up_music(t: f32, count: usize, lift: f32) -> (Vec<f32>, f32) {
    let k = (-((t * 2.0).fract()) * 6.0).exp();
    let bars = (0..count)
        .map(|i| {
            let f = i as f32 / count as f32;
            let wobble = 0.5 + 0.5 * (t * 3.1 + f * 17.0).sin() * (t * 1.7 + f * 9.0).cos();
            (((1.0 - f).powf(1.3) * (0.35 + 0.4 * wobble) + k * (1.0 - f * 4.0).max(0.0) * 0.45) * lift).clamp(0.0, 1.0)
        })
        .collect();
    (bars, k * lift)
}

/// The Classic visualiser: rounded bars from bass to treble, left to right, each with a
/// falling peak marker and a faint reflection. `bars` and `peaks` run from bass to
/// treble, coloured by `spectrum_color` (or as it, already through `ink`). (The other
/// looks are the scenes in `scenes`.)
fn draw_spectrum(ui: &Ui, area: Rect, bars: &[f32], peaks: &[f32], spectrum_color: impl Fn(f32) -> Color32, ink: &theme::VizInk) {
    let p = pal();
    let a = |a: f32| ink.alpha(a);
    let floor = (area.top() + area.height() * 0.74).round(); // marks above, reflection below
    let (up, down) = (floor - area.top(), area.bottom() - floor);
    let painter = ui.painter();
    // Bars grow with the window so a wide one is not a thicket of hairlines.
    let bar = (area.width() / 120.0).clamp(6.0, 11.0).round();
    let gap = (bar * 0.5).round();
    let fit = ((area.width() + gap) / (bar + gap)).floor() as usize;
    let count = fit.clamp(8, 160);
    let (heights, tops) = (resample(bars, count), resample(peaks, count));
    let mut tips = Vec::new();
    let left = area.center().x - (count as f32 * (bar + gap) - gap) / 2.0;
    // Everything goes into one mesh so each mark can fade smoothly from base to tip.
    let mut mesh = egui::Mesh::default();
    let mut quad = |r: Rect, top: Color32, bottom: Color32| {
        let i = mesh.vertices.len() as u32;
        for (at, color) in [(r.left_bottom(), bottom), (r.right_bottom(), bottom), (r.right_top(), top), (r.left_top(), top)] {
            mesh.colored_vertex(at, color);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    };
    let (mut caps, mut edges) = (Vec::new(), Vec::new());
    for (i, (h, peak)) in heights.iter().zip(&tops).enumerate() {
        let k = i as f32 / (count - 1) as f32;
        let color = spectrum_color(k);
        let x = (left + i as f32 * (bar + gap)).round();
        let rect = Rect::from_min_max(pos2(x, (floor - (h * up).max(2.0)).round()), pos2(x + bar, floor));
        // A wide, faint halo behind each bar reads as glow.
        quad(rect.expand2(vec2(3.0, 0.0)).with_min_y(rect.top() - 6.0), Color32::TRANSPARENT, color.gamma_multiply(a(0.10 + 0.12 * h)));
        // Rounded tips: the body stops short and a rounded cap of its top colour finishes it.
        let tip = ink.toward_glint(color, 0.15 + 0.35 * h);
        let round = (bar / 2.0).min(rect.height() / 2.0);
        quad(rect.with_min_y(rect.top() + round), tip, color.gamma_multiply(a(0.42)));
        tips.push((Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + round + 0.5)), round, tip));
        quad(Rect::from_min_max(pos2(x, floor + 2.0), pos2(x + bar, floor + 2.0 + (h * down).max(1.0))), color.gamma_multiply(a(0.26)), Color32::TRANSPARENT);
        if let Some(edge) = ink.edge(color) {
            edges.push((rect, round, edge));
        }
        // The peak marker shows only once it has come away from its bar.
        let lift = peak * up - rect.height();
        if lift > 3.0 {
            let y = (floor - peak * up - 2.0).round();
            caps.push((Rect::from_min_max(pos2(x, y), pos2(x + bar, y + 2.0)), ink.toward_glint(color, 0.45).gamma_multiply(a((lift / 14.0).clamp(0.25, 0.9)))));
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    for (tip, round, color) in tips {
        let r = round as u8;
        painter.rect_filled(tip, egui::CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, color);
    }
    // Bars too close to what is under them to read on their own get a fine edge.
    for (rect, round, edge) in edges {
        let r = round as u8;
        painter.rect_stroke(rect, egui::CornerRadius { nw: r, ne: r, sw: 0, se: 0 }, Stroke::new(1.0, edge.gamma_multiply(0.8)), egui::StrokeKind::Inside);
    }
    for (cap, color) in caps {
        painter.rect_filled(cap, 1.0, color);
    }
    painter.hline(area.x_range(), floor + 1.0, Stroke::new(1.0, ink.color(p.accent).gamma_multiply(a(0.22))));
}

/// One clickable chapter: start time and name, with the playing one marked by a
/// tinted band and an accent bar down its left edge.
fn chapter_row(ui: &mut Ui, start: u32, name: &str, here: bool, size: f32, ink: Color32) -> egui::Response {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), size + 15.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let rect = snap(ui, rect);
    if here {
        ui.painter().rect_filled(rect, 5.0, p.accent.gamma_multiply(0.16));
        ui.painter().rect_filled(Rect::from_min_max(rect.left_top() + vec2(0.0, 5.0), pos2(rect.left() + 3.0, rect.bottom() - 5.0)), 1.5, p.accent);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 5.0, p.hover);
    }
    let (ink, faint) = if here { (p.accent, p.accent) } else if resp.hovered() { (p.text, p.dim) } else { (ink, ink.gamma_multiply(0.7)) };
    let split = rect.left() + 14.0 + size * 3.7;
    mono_in(ui, Rect::from_min_max(pos2(rect.left() + 14.0, rect.top()), pos2(split, rect.bottom())), &time(start), size - 2.0, faint);
    text_in(ui, Rect::from_min_max(pos2(split, rect.top()), pos2(rect.right() - 8.0, rect.bottom())), name, size, ink);
    resp
}

/// A named row of chips, broken into as many lines as it takes to end before `right`.
/// (Laid out by measure: beside a page's cover a wrapping layout has no edge to wrap
/// at, and one long row pushes the whole page wider.) Gives the chip clicked.
fn chip_rows(ui: &mut Ui, name: &str, right: f32, chips: &[(&str, bool)]) -> Option<usize> {
    const NAME_W: f32 = 52.0;
    let room = (right - ui.cursor().left() - NAME_W - 12.0).max(160.0);
    // A chip is its words in the 12-point fixed-width face (7.2 a letter) and its padding.
    let width = |label: &str| label.chars().count() as f32 * 7.2 + 18.0 + 6.0;
    let mut lines: Vec<Vec<usize>> = vec![Vec::new()];
    let mut used = 0.0;
    for (i, (label, _)) in chips.iter().enumerate() {
        if used + width(label) > room && used > 0.0 {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += width(label);
        lines.last_mut().unwrap().push(i);
    }
    let mut clicked = None;
    for (n, line) in lines.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add_sized(vec2(NAME_W, 22.0), Label::new(RichText::new(if n == 0 { name } else { "" }).size(11.5).color(pal().dim)).halign(Align::LEFT));
            for &i in line {
                if chip(ui, chips[i].0, chips[i].1) {
                    clicked = Some(i);
                }
            }
        });
    }
    clicked
}

/// What the dig is kept to, a row of chips for each: how it draws, the kinds of
/// music, the parts of the world, the times, and how far from the well-known. Gives
/// the filter when one of them was changed. A dig through Discogs has rows of its own
/// (`discogs_filters`).
/// The tabs of digging: the endless shuffle, then the crates four ways. A dedicated
/// bar across the page, each tab named and said in a line, the one open filled and
/// underlined; the listener's own crates are put forward with a lit icon. Gives the
/// page of the tab clicked, and whether the pointer is on the Dig's own tab.
fn dig_tabs(ui: &mut Ui, here: &str, right: f32) -> (Option<&'static str>, bool) {
    // (Each with a short name, for a tab too narrow for its own: see `dig::tab_name`.)
    const TABS: [(&str, &str, &str, &str, &str); 5] = [
        ("\u{f074}", crate::dig::SHUFFLE_TAB.0, crate::dig::SHUFFLE_TAB.1, crate::dig::SHUFFLE_TAB.2, "crates:dig"),
        ("\u{f005}", "Your crates", "Yours", "Picked for you", "crates:"),
        ("\u{f0e7}", "Right now", "Now", "New music now", "crates:now"),
        ("\u{f001}", "By sound", "Sound", "Crates by genre", "crates:sound"),
        ("\u{f0ac}", "By place", "Place", "Crates by region", "crates:place"),
    ];
    let p = pal();
    let width = (right - ui.cursor().left()).max(200.0);
    let tab_w = width / TABS.len() as f32;
    // Wide enough tabs say what they are in a line under the name; narrower ones
    // drop that line, then the icon, but always keep the name.
    let (said, iconed) = (tab_w >= 150.0, tab_w >= 132.0);
    let size = if tab_w >= 112.0 { 14.0 } else { 12.5 };
    let h = if said { 58.0 } else { 40.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let rect = snap(ui, rect);
    ui.painter().rect(rect, 10.0, p.hover.gamma_multiply(0.45), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let here_at = TABS.iter().position(|t| t.4 == here);
    let mut picked = None;
    let mut to_dig = false;
    for (i, (icon, name, short, line, to)) in TABS.iter().enumerate() {
        // Each tab a button of its own, set in from the bar's edge by the same 4px all
        // round, its corners following the bar's.
        let cell = snap(ui, Rect::from_min_size(pos2(rect.left() + i as f32 * tab_w, rect.top()), vec2(tab_w, h)).shrink2(vec2(2.0, 4.0)));
        let cell = if i == 0 { cell.with_min_x(rect.left() + 4.0) } else if i == TABS.len() - 1 { cell.with_max_x(rect.right() - 4.0) } else { cell };
        let on = here_at == Some(i);
        let resp = ui.interact(cell, ui.scope_id().with(("dig-tab", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        to_dig |= *to == "crates:dig" && resp.hovered();
        let painter = ui.painter().with_clip_rect(cell.expand(1.0));
        if on {
            painter.rect(cell, 7.0, p.accent.gamma_multiply(0.18), Stroke::new(1.0, p.accent.gamma_multiply(0.55)), egui::StrokeKind::Inside);
        } else if resp.hovered() {
            painter.rect_filled(cell, 7.0, p.hover);
        } else if i > 0 && here_at != Some(i - 1) && !ui.rect_contains_pointer(Rect::from_min_size(pos2(rect.left() + (i - 1) as f32 * tab_w, rect.top()), vec2(tab_w, h))) {
            // A hairline between two plain tabs marks where one ends.
            let x = rect.left() + i as f32 * tab_w;
            ui.painter().vline(x.round() + 0.5, (rect.top() + 14.0)..=(rect.bottom() - 14.0), Stroke::new(1.0, p.border.gamma_multiply(0.7)));
        }
        let lit = on || *to == "crates:";
        let y = if said { cell.top() + 16.0 } else { cell.center().y };
        let ink = p.text;
        let quiet = if on { mix(p.dim, p.accent, 0.35) } else { p.dim };
        // The name whole where the tab has room for it (beside its icon, or alone
        // with a little air either side), else its short one: never cut at the edge.
        let room = if iconed { cell.right() - (cell.left() + 33.0) - 6.0 } else { cell.width() - 8.0 };
        let name_w = ui.painter().layout_no_wrap((*name).to_owned(), FontId::new(size, theme::bold()), ink).size().x;
        let name = &crate::dig::tab_name(name, short, name_w, room);
        if iconed {
            let x = cell.left() + 12.0;
            painter.text(pos2(x + 6.0, y), egui::Align2::CENTER_CENTER, *icon, FontId::proportional(13.0), if lit { p.accent } else { p.dim });
            painter.text(pos2(x + 21.0, y), egui::Align2::LEFT_CENTER, *name, FontId::new(size, theme::bold()), ink);
            if said {
                painter.text(pos2(x, cell.top() + 35.0), egui::Align2::LEFT_CENTER, *line, FontId::proportional(11.5), quiet);
            }
        } else {
            // (Your crates keeps its colour without the icon.)
            painter.text(pos2(cell.center().x, y), egui::Align2::CENTER_CENTER, *name, FontId::new(size, theme::bold()), if lit && !on { mix(p.text, p.accent, 0.5) } else { ink });
        }
        if resp.clicked() && !on {
            picked = Some(*to);
        }
    }
    ui.add_space(6.0);
    (picked, to_dig)
}

/// How tall the filters' bar is: one line.
pub(crate) const FILTER_BAR_H: f32 = 32.0;

/// The filters of the crate shuffle (and of a dig through Discogs), folded into one
/// line: what the dig is kept to, said (`dig::filter_said`), and "Filters" with how
/// many are set. A click anywhere on it unfolds them under it, and folds them again.
/// Says whether it was clicked.
/// (They were always open: five rows of chips, nine for Discogs, between the tabs and
/// the songs, so in a window 680 high the page opened on its filters and the songs
/// began under the fold.)
fn filter_bar(ui: &mut Ui, right: f32, said: &str, on: usize, open: bool) -> bool {
    let p = pal();
    let width = (right - ui.cursor().left()).max(200.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, FILTER_BAR_H), Sense::click());
    let rect = snap(ui, rect);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { "Fold the filters away" } else { "Show the filters" });
    ui.painter().rect(rect, 8.0, p.hover.gamma_multiply(if resp.hovered() { 0.7 } else { 0.35 }), Stroke::new(1.0, p.border.gamma_multiply(if open { 1.0 } else { 0.6 })), egui::StrokeKind::Inside);
    let y = rect.center().y;
    // Right: "Filters", how many are set, and which way it goes.
    let label = if on > 0 { format!("Filters \u{b7} {on}") } else { "Filters".to_owned() };
    let ink = if on > 0 { mix(p.text, p.accent, 0.5) } else { p.text };
    ui.painter().text(pos2(rect.right() - 12.0, y), egui::Align2::RIGHT_CENTER, if open { "\u{f077}" } else { "\u{f078}" }, FontId::proportional(10.0), p.dim);
    let named = ui.painter().text(pos2(rect.right() - 28.0, y), egui::Align2::RIGHT_CENTER, label, FontId::new(12.5, theme::bold()), ink);
    // Left: what the dig is kept to, cut where "Filters" begins.
    ui.painter().text(pos2(rect.left() + 18.0, y), egui::Align2::CENTER_CENTER, "\u{f0b0}", FontId::proportional(11.0), if on > 0 { p.accent } else { p.dim });
    let room = Rect::from_min_max(pos2(rect.left() + 32.0, rect.top()), pos2(named.left() - 14.0, rect.bottom()));
    ui.painter().with_clip_rect(room).text(pos2(room.left(), y), egui::Align2::LEFT_CENTER, said, FontId::proportional(12.5), p.dim);
    resp.clicked()
}

/// The filters' bar (`filter_bar`) and, while `open`, the filters themselves in their
/// panel under it. Gives the filter when one of its rows was changed.
/// Folded, what Discogs said went wrong is still said under the bar: it is why a dig
/// through it brought nothing.
fn filter_drawer(ui: &mut Ui, right: f32, open: &mut bool) -> Option<crate::dig::Filter> {
    let cfg = config::load();
    if filter_bar(ui, right, &crate::dig::filter_said(&cfg.dig, &cfg.discogs), crate::dig::filters_on(&cfg.dig, &cfg.discogs), *open) {
        *open = !*open;
    }
    if !*open {
        if cfg.dig.mode == 4
            && let Some(why) = crate::discogs::trouble()
        {
            ui.colored_label(theme::danger(), crate::said::short(&why, "Discogs"));
        }
        return None;
    }
    ui.add_space(4.0);
    let filters = Frame::new().fill(pal().hover.gamma_multiply(0.35)).corner_radius(8).inner_margin(egui::Margin { left: 10, right: 10, top: 2, bottom: 8 });
    filters
        .show(ui, |ui| {
            ui.set_width(right - ui.cursor().left() - 10.0);
            dig_filters(ui, right - 10.0)
        })
        .inner
}

/// The filters fold into one line and unfold at a click: folded they take the bar's
/// height and no more, whatever the mode (Discogs has the most rows), and say what the
/// dig is kept to; unfolded, the rows of chips are under the bar as they were.
#[cfg(test)]
#[test]
fn the_filters_fold_into_a_line_and_unfold_at_a_click() {
    let _lock = crate::limits::tests::lock();
    let drawn = |open: bool, click: bool| {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let (mut open, mut height, mut top) = (open, 0.0, pos2(0.0, 0.0));
        for frame in 0..5 {
            let at = top + vec2(300.0, FILTER_BAR_H / 2.0);
            let events = match frame {
                1 if click => vec![egui::Event::PointerMoved(at)],
                2 | 3 if click => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: frame == 2, modifiers: Default::default() }],
                _ => vec![],
            };
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1024.0, 680.0))), time: Some(frame as f64 * 0.05), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                top = ui.cursor().min;
                let _ = filter_drawer(ui, 1000.0, &mut open);
                height = ui.min_rect().bottom() - top.y;
            });
            out.textures_delta.clear();
        }
        (open, height)
    };
    let (still_folded, folded) = drawn(false, false);
    assert!(!still_folded && folded <= FILTER_BAR_H + 2.0, "folded, the filters take {folded}");
    let (still_open, unfolded) = drawn(true, false);
    assert!(still_open && unfolded >= FILTER_BAR_H + 100.0, "unfolded, they take {unfolded}");
    assert!(drawn(false, true).0, "a click unfolds them");
    assert!(!drawn(true, true).0, "and another folds them");
    // (The page draws them through the drawer, and nowhere straight.)
    let src = include_str!("views.rs");
    // (Each named in two halves, so that these lines are not what is counted.)
    assert_eq!(src.matches(&format!("{}(ui, page_right, &mut self.dig_filters_open)", "filter_drawer")).count(), 1);
    assert_eq!(src.matches(&format!("{}(ui, ", "dig_filters")).count(), 1, "only the drawer draws the rows");
}

fn dig_filters(ui: &mut Ui, right: f32) -> Option<crate::dig::Filter> {
    use crate::dig::{DEPTHS, ERAS, FAMILIES, MODES, REGIONS};
    let was = config::load().dig;
    let mut now = was;
    ui.add_space(8.0);
    let modes: Vec<(&str, bool)> = MODES.iter().enumerate().map(|(i, name)| (*name, now.mode == i as u8)).collect();
    if let Some(i) = chip_rows(ui, "Mode", right, &modes) {
        now.mode = i as u8;
    }
    if now.mode == 3 {
        return (now != was).then_some(now);
    }
    if now.mode == 4 {
        // Asked again when its own rows change, as when this one does.
        let changed = discogs_filters(ui, right);
        return (now != was || changed).then_some(now);
    }
    now.sounds = chips_of_many(ui, "Sound", right, &FAMILIES, now.sounds as u32) as u8;
    now.places = chips_of_many(ui, "Place", right, &REGIONS, now.places as u32) as u16;
    // "Trending" is the scenes of today, whatever the time asked for.
    if now.mode != 2 {
        now.eras = chips_of_many(ui, "Time", right, &ERAS, now.eras as u32) as u8;
    }
    let depths: Vec<(&str, bool)> = DEPTHS.iter().enumerate().map(|(i, (name, _))| (*name, now.depth == i as u8)).collect();
    if let Some(i) = chip_rows(ui, "Depth", right, &depths) {
        now.depth = i as u8;
    }
    (now != was).then_some(now)
}

/// A row of chips of which several can be on at once: "All", then one for each of
/// `names`, bit `i` of `bits` saying whether `names[i]` is on. Gives the bits as they
/// are after a click.
fn chips_of_many(ui: &mut Ui, name: &str, right: f32, names: &[&str], bits: u32) -> u32 {
    let chips: Vec<(&str, bool)> = std::iter::once(("All", bits == 0)).chain(names.iter().enumerate().map(|(i, name)| (*name, bits & (1 << i) != 0))).collect();
    match chip_rows(ui, name, right, &chips) {
        Some(0) => 0,
        Some(i) => bits ^ (1 << (i - 1)),
        None => bits,
    }
}

/// A row of chips of which one is on: "All", then one for each of `names`, `chosen`
/// being the one that is on (empty for all). Gives the choice after a click; clicking
/// the one that is on takes it off again.
fn chips_of_one(ui: &mut Ui, name: &str, right: f32, names: &[&str], chosen: &str) -> Option<String> {
    let chips: Vec<(&str, bool)> = std::iter::once(("All", chosen.is_empty())).chain(names.iter().map(|name| (*name, *name == chosen))).collect();
    let i = chip_rows(ui, name, right, &chips)?;
    Some(if i == 0 || chips[i].1 { String::new() } else { names[i - 1].to_owned() })
}

/// What a dig through Discogs is kept to, a row of chips for each: the genre, a
/// style within it (once a genre is chosen), the country (a chip, or any other typed
/// in), the years, and how few owners a record may have. Saves a change and says
/// that there was one. Under them, why Discogs gave nothing when it did not.
fn discogs_filters(ui: &mut Ui, right: f32) -> bool {
    use crate::discogs::{COUNTRIES, GENRES, RARITIES, styles};
    let was = config::load().discogs;
    let mut now = was.clone();
    let genres: Vec<&str> = GENRES.iter().map(|g| g.0).collect();
    if let Some(genre) = chips_of_one(ui, "Genre", right, &genres, &now.genre) {
        // A style belongs to its genre.
        (now.genre, now.style) = (genre, String::new());
    }
    if !now.genre.is_empty() {
        if let Some(style) = chips_of_one(ui, "Style", right, styles(&now.genre), &now.style) {
            now.style = style;
        }
    }
    if let Some(country) = chips_of_one(ui, "Country", right, &COUNTRIES, &now.country) {
        now.country = country;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_sized(vec2(52.0, 22.0), Label::new(""));
        let typed = if COUNTRIES.contains(&now.country.as_str()) { "" } else { now.country.as_str() };
        if let Some(country) = crate::settings::field_of(ui, "discogs-country", typed, "or another country", false, 22.0).0 {
            now.country = country;
        }
    });
    now.eras = chips_of_many(ui, "Years", right, &crate::dig::ERAS, now.eras as u32) as u8;
    let rarities: Vec<(&str, bool)> = RARITIES.iter().enumerate().map(|(i, (name, _))| (*name, now.rarity == i as u8)).collect();
    if let Some(i) = chip_rows(ui, "Rarity", right, &rarities) {
        now.rarity = i as u8;
    }
    if let Some(why) = crate::discogs::trouble() {
        ui.colored_label(theme::danger(), crate::said::short(&why, "Discogs"));
    }
    let changed = now != was;
    if changed {
        config::update(|c| c.discogs = now);
    }
    changed
}

pub(crate) fn chip(ui: &mut Ui, label: &str, on: bool) -> bool {
    chip_response(ui, label, on).clicked()
}

/// What `make` makes, if `mine` is still the newest asked for both before it is made and
/// once it is: a slower making of something asked for earlier (a drag's earlier frame)
/// is dropped when it ends, not sent over the newer one.
pub(crate) fn if_newest<T>(asked: &std::sync::atomic::AtomicU64, mine: u64, make: impl FnOnce() -> T) -> Option<T> {
    let newest = || asked.load(std::sync::atomic::Ordering::Relaxed) == mine;
    if !newest() {
        return None;
    }
    let made = make();
    newest().then_some(made)
}

pub(crate) fn chip_response(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    chip_enabled(ui, label, on, true)
}

/// How tall a control of Settings is, its text boxes and its chips alike, so a box
/// and a chip side by side are one line (28 pt is whole pixels at every display scale
/// Windows offers up to 175%).
pub(crate) const CONTROL_HEIGHT: f32 = 28.0;

/// How round a control's corners are.
pub(crate) const CONTROL_RADIUS: u8 = 6;

/// A chip as Settings draws its own: `CONTROL_HEIGHT` tall, with a hairline edge, as
/// its text boxes are (see `settings::field`). (The chips of the other pages keep
/// their own, lower height: see `chip`.)
pub(crate) fn control_chip(ui: &mut Ui, label: &str, on: bool) -> egui::Response {
    chip_drawn(ui, label, on, true, true)
}

/// How wide `control_chip` comes out for `label`: its words, its padding and its edge.
pub(crate) fn control_chip_w(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), FontId::monospace(12.0), Color32::PLACEHOLDER).size().x + 2.0 * CHIP_PADDING.x + 2.0
}

/// The room between a chip's words and its edge.
const CHIP_PADDING: egui::Vec2 = vec2(9.0, 4.0);

/// A chip that can't be clicked for now (`enabled` false): greyed, as egui greys it.
fn chip_enabled(ui: &mut Ui, label: &str, on: bool, enabled: bool) -> egui::Response {
    chip_drawn(ui, label, on, enabled, false)
}

/// A chip; `control`: one of Settings' own (see `control_chip`).
fn chip_drawn(ui: &mut Ui, label: &str, on: bool, enabled: bool, control: bool) -> egui::Response {
    let p = pal();
    let text = RichText::new(label).size(12.0).monospace().color(if on { p.on_accent() } else { p.text });
    let fill = if on { p.accent } else { p.hover };
    // Its own padding, set and put back rather than in a scope: a scope takes all the
    // room left in the row, so a row of chips that wraps never wrapped (the last one
    // ran off the page instead, widening it for the list below).
    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding, CHIP_PADDING);
    let mut button = egui::Button::new(text).fill(fill).corner_radius(CONTROL_RADIUS).wrap_mode(egui::TextWrapMode::Extend);
    if control {
        button = button.min_size(vec2(0.0, CONTROL_HEIGHT)).stroke(Stroke::new(1.0, if on { fill } else { p.border }));
    }
    let resp = ui.add_enabled(enabled, button);
    ui.spacing_mut().button_padding = padding;
    resp
}

/// Whether the player bar offers "Download this song as a file" for the song `uri`:
/// not for a file of the listener's own (as a song's menu leaves Download out: see
/// `songs::menu`).
fn exports_as_file(uri: &str) -> bool {
    !crate::local::is_local(uri)
}

/// The bar's download button is there for what a song's menu offers Download for,
/// and for nothing else: on one of the listener's own files it opened the Save
/// dialog, then failed.
#[cfg(test)]
#[test]
fn the_bars_download_button_is_not_shown_for_a_local_file() {
    use crate::songs::{Entry, Song, SongAction};
    let local = Track { uri: "local:00000000000000aa".into(), ..Default::default() };
    let streamed = Track { uri: "spotify:track:x".into(), ..Default::default() };
    assert!(crate::local::is_local(&local.uri));
    for t in [&local, &streamed] {
        let in_menu = crate::songs::menu(&Song::of(t, false), &Place::default()).iter().any(|e| matches!(e, Entry::Do(SongAction::Download)));
        assert_eq!(exports_as_file(&t.uri), in_menu, "{}", t.uri);
    }
    assert!(!exports_as_file(&local.uri) && exports_as_file(&streamed.uri));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let button = code.find("let save = ctl(ui, \"\\u{f019}\", 14.0, theme::quiet(0.6), \"Download this song as a file\");").unwrap();
    assert!(code[..button].ends_with("if actions < 2.0 || !exports_as_file(&t.uri) {\n                        return;\n                    }\n                    // And out of noobify altogether, as a file.\n                    "));
}

/// An album whose release says which disc each song is on (a Discogs release of
/// several) is listed disc by disc, a header over each; any other album, or one
/// sorted out of its own order, is one list as before.
#[cfg(test)]
#[test]
fn an_album_of_several_discs_is_headed_disc_by_disc() {
    // Discogs' own way of writing a place on a release of several discs.
    use crate::discogs::disc_of;
    assert_eq!((disc_of("1-01"), disc_of("2-3"), disc_of("CD2-11"), disc_of("3.4"), disc_of(" 2-1 ")), (Some(1), Some(2), Some(2), Some(3), Some(2)));
    // A record's sides, a bare number, nothing: no disc is said, and none is made up.
    for none in ["A1", "B", "7", "", "A-1", "0-1", "1-", "Video 1"] {
        assert_eq!(disc_of(none), None, "{none}");
    }
    let album = |discs: &[Option<u8>]| discs.iter().enumerate().map(|(i, d)| Track { uri: format!("discogs:1-{i}"), disc: *d, ..Default::default() }).collect::<Vec<_>>();
    let all = |n: usize| (0..n).collect::<Vec<usize>>();
    let two = album(&[Some(1), Some(1), Some(2), Some(2), Some(2)]);
    assert_eq!(disc_groups(&two, &all(5)), Some(vec![(1, vec![0, 1]), (2, vec![2, 3, 4])]));
    // One disc, or no disc said (every other source), or said of only some: one list.
    assert_eq!(disc_groups(&album(&[Some(1), Some(1)]), &all(2)), None);
    assert_eq!(disc_groups(&album(&[None, None, None]), &all(3)), None);
    assert_eq!(disc_groups(&album(&[Some(1), None, Some(2)]), &all(3)), None);
    // Sorted out of the album's order, or filtered down to one disc: one list.
    assert_eq!(disc_groups(&two, &[4, 0, 2, 1, 3]), None);
    assert_eq!(disc_groups(&two, &[2, 3]), None);
    assert_eq!(disc_groups(&two, &[]), None);
    // Kept with a page as any of a song's details, and absent where there is none.
    let kept = serde_json::to_string(&two[2]).unwrap();
    assert!(kept.contains("\"disc\":2") && !serde_json::to_string(&Track::default()).unwrap().contains("disc"));
    assert_eq!(serde_json::from_str::<Track>(&kept).unwrap().disc, Some(2));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    assert!(code.contains("match disc_groups(&self.page.tracks, rows).filter(|_| one_album && mix.is_none() && !reorder) {"));
    assert!(code.contains("ui.label(RichText::new(format!(\"Disc {disc}\")).size(13.0).strong().color(pal().dim));"));
    assert!(code.contains("let info = RowInfo { headless: n > 0, ..info };"));
    // Only Discogs says a disc: nothing else fills it in.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for name in ["catalog.rs", "api.rs", "youtube.rs", "local.rs"] {
        let text = std::fs::read_to_string(dir.join(name)).unwrap();
        assert!(!text.contains("disc: Some(") && !text.contains("disc: s.disc"), "{name}");
    }
    assert!(include_str!("discogs.rs").contains("disc: disc_of(t[\"position\"].as_str().unwrap_or_default())"));
}

/// A song marked explicit by its catalogue says so with a badge before its artists,
/// in every row that lists them (`credit_links`); one not marked has none, and its
/// artists start where they did.
#[cfg(test)]
#[test]
fn an_explicit_song_says_so_before_its_artists() {
    assert_eq!(explicit_room(false, 12.0), 0.0);
    assert_eq!(explicit_room(true, 12.0), 18.0);
    let drawn = |explicit: bool, width: f32| {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let line = Rect::from_min_size(pos2(20.0, 20.0), vec2(width, 16.0));
        let mut left = None;
        let mut out = ctx.run_ui(Default::default(), |ui| left = Some(explicit_badge(ui, line, explicit, 12.0, 0)));
        out.textures_delta.clear();
        (left.unwrap(), line)
    };
    let (left, line) = drawn(true, 200.0);
    assert_eq!((left.left(), left.right()), (line.left() + 18.0, line.right()));
    let (left, line) = drawn(false, 200.0);
    assert_eq!(left, line);
    // (No room for both: the artists keep the line.)
    let (left, line) = drawn(true, 30.0);
    assert_eq!(left, line);
    let src = include_str!("views.rs");
    let at = src.find("\nfn credit_links(").unwrap();
    assert!(src[at..at + 600].contains("let rect = explicit_badge(ui, rect, t.explicit, size, row);"));
    // The rows, the queue's song and the song's page all list their artists by it.
    // (Four of them, and these words once more.)
    assert!(src.matches("if let Some(nav) = credit_links(").count() >= 5);
}

/// Home's quick tiles do what a card does: a play button while pointed at, which plays
/// it there, and the card's own menu on a right-click.
#[cfg(test)]
#[test]
fn a_quick_tile_plays_from_its_button_and_has_its_card_s_menu() {
    let album = Card { id: "al1".into(), name: "Untrue".into(), ..Default::default() };
    assert!(matches!(tile_click(true, Kind::Album, &album), Act::PlayCard(Kind::Album, c) if c.id == "al1"));
    assert!(matches!(tile_click(false, Kind::Album, &album), Act::Open(Nav::Album(id)) if id == "al1"));
    // What plays from a tile is what plays from a card's cover.
    assert!(plays_from_card(Kind::Album, &album) && plays_from_card(Kind::Playlist, &album) && plays_from_card(Kind::Artist, &album));
    assert!(!plays_from_card(Kind::Liked, &album) && !plays_from_card(Kind::Radio, &album));
    assert!(!plays_from_card(Kind::YtList, &Card { id: "crates:all".into(), ..Default::default() }));
    // The button is inside the tile, at its right end.
    let tile = Rect::from_min_size(pos2(40.0, 100.0), vec2(300.0, 58.0));
    let button = tile_play(tile);
    assert!(tile.contains_rect(button) && button.center().x > tile.center().x && button.center().y == tile.center().y);
    let src = include_str!("views.rs");
    let at = src.find("\nfn quick_tiles(").unwrap();
    let body = &src[at..at + src[at..].find("\n}\n").unwrap()];
    assert!(body.contains("let plays = plays_from_card(*kind, c) && (ui.rect_contains_pointer(rect) || resp.is_pointer_button_down_on());"));
    assert!(body.contains("let lines = crate::cards::menu(*kind, &crate::cards::Place { bare: bare(*kind, c), ..Default::default() });"));
    assert!(body.contains("crate::entity_menu::context(&resp, |ui| {") && body.contains("picked = card_act(a, *kind, c);"));
    assert!(body.contains("picked = Some(tile_click(over, *kind, c));"));
    // And a card's cover asks the same question.
    assert!(src.contains("    let playable = plays_from_card(kind, c);"));
}

/// A card's Add to queue and Play next queue the whole of what it stands for, the
/// same from every place a card is: Home and a page's shelves, a search, its top
/// result, the library's rows, and a list's own page (whose songs are at hand).
#[cfg(test)]
#[test]
fn a_card_s_queue_lines_queue_the_whole_of_it_wherever_it_is() {
    use crate::cards::CardAction as Do;
    let c = Card { id: "al1".into(), name: "Untrue".into(), ..Default::default() };
    assert!(matches!(card_act(Do::AddToQueue, Kind::Album, &c), Some(Act::QueueCard(Kind::Album, card, false)) if card.id == "al1"));
    assert!(matches!(card_act(Do::PlayNext, Kind::Playlist, &c), Some(Act::QueueCard(Kind::Playlist, _, true))));
    assert!(matches!(card_act(Do::Radio(crate::cards::RadioOf::Album), Kind::Album, &c), Some(Act::Open(Nav::Radio(r))) if r.name == "Untrue Radio"));
    assert!(card_act(Do::Pin, Kind::Album, &c).is_none() && card_act(Do::Rename, Kind::Playlist, &c).is_none());
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    // Shelves and grids, a search's shelves, its top result, Home's quick tiles.
    // (Counted over the whole file, and once more for these words themselves.)
    assert!(src.matches("act = card_act(a, ").count() >= 4);
    // The library: Liked Songs and every row.
    assert!(code.contains("match crate::cards::pick(ui, &menu).and_then(|a| card_act(a, Kind::Liked, &liked_card())) {"));
    assert!(code.contains("Do::AddToQueue | Do::PlayNext => queue = Some((kind, c.clone(), a == Do::PlayNext)),"));
    assert!(code.contains("self.queue_card(&ctx, kind, c, next);"));
    // A list's page: its own songs.
    assert!(code.contains("(Do::AddToQueue | Do::PlayNext, _, _) => act = Some(Act::QueueSongs(self.page.tracks.clone(), a == Do::PlayNext, self.page.title.clone())),"));
    assert!(code.contains("Some(Act::QueueCard(kind, c, next)) => self.queue_card(&ctx, kind, c, next),") && code.contains("Some(Act::QueueSongs(songs, next, name)) => self.queue_songs(songs, next, &name),"));
    // No card's menu is taken to be its radio alone any more.
    for lines in ["radio", "menu"] {
        assert!(!src.contains(&format!("crate::cards::pick(ui, &{lines}).is_some()")), "{lines}");
    }
}

/// A radio's page says what it is of, and that is a link to it: the artist, the
/// album, the list, a song's artist.
#[cfg(test)]
#[test]
fn a_radio_s_seed_is_a_link_to_what_it_is_of() {
    let line = |c: Card, sub: &str| radio_line(&Some(Nav::Radio(c)), sub);
    // An artist's: their page, by their own id.
    let of = line(crate::artist_radio("4tZwfgrHOc3mvqYlEYSvVi", "Burial", None), "Songs like Burial").unwrap();
    assert_eq!((of[0].0.as_str(), of[1].0.as_str()), ("Songs like ", "Burial"));
    assert!(of[0].1.is_none() && matches!(&of[1].1, Some(Nav::Artist(crate::ArtistRef::Spotify(c))) if c.id == "4tZwfgrHOc3mvqYlEYSvVi" && c.name == "Burial"));
    assert!(matches!(&line(crate::artist_radio("https://www.youtube.com/channel/UCabc", "Boiler Room", None), "Songs like Boiler Room").unwrap()[1].1, Some(Nav::Artist(crate::ArtistRef::Channel(c))) if c.id == "https://www.youtube.com/channel/UCabc"));
    // A list's: the list.
    let list = |kind: Kind, id: &str| crate::list_radio(kind, &Card { id: id.into(), name: "Untrue".into(), ..Default::default() }, None).unwrap();
    assert!(matches!(&line(list(Kind::Album, "al1"), "Songs like Untrue").unwrap()[1].1, Some(Nav::Album(id)) if id == "al1"));
    assert!(matches!(&line(list(Kind::Playlist, "pl1"), "Songs like Untrue").unwrap()[1].1, Some(Nav::Playlist(c)) if c.id == "pl1" && c.name == "Untrue"));
    assert!(matches!(&line(list(Kind::Liked, "x"), "Songs like Untrue").unwrap()[1].1, Some(Nav::Liked)));
    assert!(matches!(&line(list(Kind::YtList, "https://www.youtube.com/playlist?list=PL1"), "Songs like Untrue").unwrap()[1].1, Some(Nav::YouTube(id)) if id.ends_with("PL1")));
    // A song's: whoever it is by, as its line names them.
    let song = |artists: &str| Track { uri: format!("test:radio-seed:{artists}"), name: "Archangel".into(), artists: artists.into(), ..Default::default() };
    let by = line(crate::radio_card(&song("Burial")), "Songs like Burial").unwrap();
    assert!(by[1].0 == "Burial" && matches!(&by[1].1, Some(Nav::Artist(c)) if c.name == "Burial"));
    assert!(line(crate::radio_card(&song("")), "Songs like ").is_none());
    // A line that does not end in its name is said as it is; so is any other page's.
    assert!(line(crate::artist_radio("4tZwfgrHOc3mvqYlEYSvVi", "Burial", None), "Finding songs").is_none());
    assert!(radio_line(&Some(Nav::Liked), "Songs like Burial").is_none() && radio_line(&None, "Songs like Burial").is_none());
    let src = include_str!("views.rs");
    assert!(src[..src.find("#[cfg(test)]").unwrap()].contains("None => match radio_line(&self.nav, &self.page.sub) {"));
}

/// A song's card on Home that is liked has nothing to turn down: not the song (its own
/// menu, see `songs::menu`), and not whoever it is by either.
#[cfg(test)]
#[test]
fn a_liked_song_s_card_does_not_offer_to_turn_its_artist_down() {
    use crate::songs::SongAction::NotInterested;
    assert!(crate::entity_menu::quick_allowed(NotInterested, false, false));
    assert!(!crate::entity_menu::quick_allowed(NotInterested, true, false) && !crate::entity_menu::quick_allowed(NotInterested, false, true));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let line = code.find("if item_for(ui, NotInterested, &format!(\"Not interested in {}\", c.sub), \"Stops suggesting anything from them\").clicked() {").unwrap();
    assert!(code[..line].ends_with("if pass && !c.sub.is_empty() && crate::entity_menu::quick_allowed(NotInterested, liked, crate::local::is_local(&t.uri)) {\n                                    ui.separator();\n                                    "));
}

/// While a song's ⋯ has its menu open the row is still its row: the heart's outline
/// stays beside it though the pointer is in the menu.
#[cfg(test)]
#[test]
fn a_song_s_heart_stays_while_its_more_menu_is_open() {
    let src = include_str!("views.rs");
    let at = src.find("\npub(crate) fn song_chrome(").unwrap() + 1;
    let body = &src[at..at + src[at..].find("\n}\n").unwrap()];
    let hot = body.lines().find(|l| l.trim_start().starts_with("let hot = ")).unwrap();
    assert!(hot.contains("|| (at.more.is_some() && crate::songs::more_open(ui, id))"), "{hot}");
    // Both the ⋯ and the heart are drawn by it.
    assert!(body.contains("crate::songs::more(ui, more, id, hot,") && body.contains("crate::songs::heart(ui, heart, id, liked, hot, at.heart_size.unwrap_or(13.0), at.keys)"));
}

/// An artist's page that fell back to this PC's songs (offline, their own could not
/// load) is headed "On this PC" and lists them all, though the artist is known by id.
#[cfg(test)]
#[test]
fn an_artist_s_page_from_this_pc_lists_all_that_is_here() {
    assert!(top_five(Some("4tZwfgrHOc3mvqYlEYSvVi"), false));
    assert!(!top_five(Some("4tZwfgrHOc3mvqYlEYSvVi"), true));
    assert!(!top_five(Some(""), false) && !top_five(None, false));
    let pool: Vec<Track> = (0..7).map(|i| Track { uri: format!("local:{i}"), name: format!("Song {i}"), artists: "Burial".into(), ..Default::default() }).collect();
    for r in [crate::ArtistRef::Spotify(Card { id: "4tZwfgrHOc3mvqYlEYSvVi".into(), name: "Burial".into(), ..Default::default() }), crate::ArtistRef::Catalogue(Card { id: "deezer:artist:1".into(), name: "Burial".into(), ..Default::default() })] {
        let page = crate::artists::offline_page(&r, &pool, false).unwrap();
        assert!(page.here && page.tracks.len() == 7 && !top_five(Some(&r.id), page.here));
    }
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    assert!(code.contains("let top_five = top_five(artist.as_deref(), self.page.here);"));
    assert!(code.contains("if channel { \"Latest uploads\" } else if top_five { \"Popular\" } else { concat!(\"On \", crate::os::this_pc!()) }"));
}

/// For You with nothing to list says why. Off the internet that is the reason, by
/// chance or by choice, never a search that can't end nor "nothing similar"; what was
/// found before is still listed.
#[cfg(test)]
#[test]
fn for_you_offline_says_so_instead_of_nothing_similar() {
    use NoSuggestions as No;
    // Songs found: listed, online or off.
    for online in [true, false] {
        assert_eq!(No::of(online, false, Some(12), None), None);
        assert_eq!(No::of(online, true, Some(1), Some("YouTube is limiting noobify".into())), None);
    }
    // Offline with none: said, whether none were found or none were asked for.
    for found in [None, Some(0)] {
        assert_eq!(No::of(false, false, found, None), Some(No::Offline));
        assert_eq!(No::of(false, true, found, None), Some(No::WorkingOffline));
        // (Being offline is the reason even while YouTube is limiting.)
        assert_eq!(No::of(false, false, found, Some("x".into())), Some(No::Offline));
    }
    // Online: looked for, limited, or none found, as before.
    assert_eq!(No::of(true, false, None, None), Some(No::Finding));
    assert_eq!(No::of(true, false, Some(0), None), Some(No::None));
    assert_eq!(No::of(true, false, Some(0), Some("YouTube is limiting noobify for 12 minutes".into())), Some(No::Limited("YouTube is limiting noobify for 12 minutes".into())));
    let (head, words) = No::Offline.words();
    assert_eq!(head, Some("You're offline"));
    assert!(words.contains("found online") && words.contains("once the internet is back"), "{words}");
    let (head, words) = No::WorkingOffline.words();
    assert_eq!(head, Some("Working offline"));
    assert!(words.contains("Turn off Work offline in Settings"), "{words}");
    for off in [No::Offline, No::WorkingOffline] {
        let (_, words) = off.words();
        assert!(!words.contains("Nothing similar") && !words.contains("Finding"), "{words}");
    }
    assert_eq!(No::None.words(), (None, "Nothing similar was found for this one.".to_owned()));
    assert_eq!(No::Finding.words(), (None, "Finding songs like this…".to_owned()));
    assert_eq!(No::Limited("YouTube said wait".into()).words().1, "YouTube said wait, so there are no suggestions until then.");
    // The panel asks nothing while offline, and says what `of` gives.
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let code = &src[src.find("fn suggested_ui(").unwrap()..];
    let code = &code[..code.find("\n    }\n").unwrap()];
    assert!(code.contains("let online = crate::net::up();\n        if online {\n            self.want_suggestions("));
    assert!(code.contains("NoSuggestions::of(online, crate::net::working_offline(), list.as_ref().map(Vec::len), limited)"));
}

/// A search with nothing to show: offline it says only the songs here were searched,
/// and why; online it gives a hint to go on with.
#[cfg(test)]
#[test]
fn an_empty_search_says_why_offline_and_what_to_try_online() {
    let here = crate::os::words(crate::os::HERE).this;
    for by_choice in [false, true] {
        let (line, hint) = search_empty(false, by_choice, false);
        assert_eq!(line, format!("Nothing on {here} matches this search."));
        assert!(hint.contains("only your own files and downloaded songs are searched"), "{hint}");
        assert!(!line.contains("Nothing from here") && !hint.contains("spelling"));
        // SoundCloud wasn't asked: it isn't said to have nothing.
        assert_eq!(search_empty(false, by_choice, true), (line, hint));
    }
    assert!(search_empty(false, false, false).1.starts_with("You're offline") && search_empty(false, false, false).1.contains("comes back with the internet"));
    assert!(search_empty(false, true, false).1.starts_with("Working offline") && search_empty(false, true, false).1.contains("Turn off Work offline in Settings"));
    assert_eq!(search_empty(true, false, false), ("Nothing from here for this search.", "Try another spelling or fewer words. A pasted link works too."));
    assert_eq!(search_empty(true, false, true), ("SoundCloud has nothing for this search that plays without a subscription.", "Try All sources above, or another spelling."));
    // (Working offline is never "up": the first is what counts.)
    assert_eq!(search_empty(true, true, false), search_empty(true, false, false));
    // Every kind's empty list says it this way.
    let code = include_str!("views.rs").replace("\r\n", "\n");
    assert_eq!(code.matches(concat!("search_empty", "_ui(ui, ")).count(), 3);
    assert!(!code.contains(concat!("ui.label(RichText::new(", "\"Nothing from here for this search.\")")));
    assert!(code.contains(concat!("search_empty", "(crate::net::up(), crate::net::working_offline(), soundcloud)")));
}

/// What shows is spelled the American way: Favorites, colors, visualizer, Maximize.
/// (Names in the code, settings' hidden search words and saved fields are as they were.)
#[cfg(test)]
#[test]
fn what_is_shown_is_spelled_the_american_way() {
    assert_eq!(crate::dig::MODES[3], "Favorites");
    for (name, src) in [("views.rs", include_str!("views.rs")), ("tour.rs", include_str!("tour.rs")), ("dig.rs", include_str!("dig.rs"))] {
        let src = src.replace("\r\n", "\n");
        // (Spelled in halves here, so this list is not itself what it looks for.)
        let uk: Vec<String> = [("Favo", "urite"), ("favo", "urite"), ("colo", "ur"), ("Colo", "ur"), ("isuali", "ser"), ("aximi", "se"), ("inimi", "se")].iter().map(|(a, b)| format!("{a}{b}")).collect();
        for (n, line) in src.lines().enumerate() {
            // Comments aside, and what a test says when it fails, which nobody is shown.
            if line.trim_start().starts_with("//") || line.contains("assert") || line.contains(".expect(") {
                continue;
            }
            // What is between quotes on the line: the words that show.
            for said in line.split('"').skip(1).step_by(2) {
                for uk in &uk {
                    assert!(!said.contains(uk.as_str()), "{name}:{}: \u{201c}{said}\u{201d} shows \u{201c}{uk}\u{201d}", n + 1);
                }
            }
        }
    }
}

/// The search shortcut (`/` or Ctrl+K) goes to the search box with what is in it
/// selected, so the next search is typed over the last one.
#[cfg(test)]
#[test]
fn the_search_shortcut_selects_what_was_searched_for() {
    assert!(whole("").is_none());
    // (By letters, not bytes.)
    let all = whole("beyoncé").unwrap();
    assert!(all.secondary == egui::text::CCursor::new(0) && all.primary == egui::text::CCursor::new(7));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let hit = code.find("if keys::hit(ui.ctx(), Hot::Search) {").unwrap();
    let then = &code[hit..hit + 320];
    assert!(then.contains("search.request_focus();") && then.contains("select_whole(ui.ctx(), search.id, &self.search);"));
}

/// The song playing has its ⋯ in sight, in the player bar and on its page, with the same
/// menu as a right-click there; and a line of artists who each have a page is a link each.
#[cfg(test)]
#[test]
fn the_song_playing_has_its_more_button_in_sight() {
    // The bar: there at every width the title still has room beside it.
    assert_eq!((bar_more(368.0), bar_more(326.0), bar_more(200.0), bar_more(160.0)), (32.0, 32.0, 32.0, 0.0));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    for (surface, id) in [("MiniPlayer", "\"bar\""), ("NowPlaying", "\"now-playing\"")] {
        let drawn = format!("song_chrome(ui, &Site::on(Surface::{surface}), t, liked, &self.playlists, {id}, Chrome {{ more: Some(");
        let drawn_own = format!("song_chrome(&words_ui, &Site::on(Surface::{surface}), &t, liked, &self.playlists, {id}, Chrome {{ more: Some(");
        let at = code.find(&drawn).or_else(|| code.find(&drawn_own)).unwrap_or_else(|| panic!("{surface} has no ⋯"));
        // In sight without the pointer on it.
        assert!(code[at..].lines().next().unwrap().contains("always: true"), "{surface}");
    }
    // One link per artist only when more than one has a page: else the line is one link.
    let credit = |name: &str, id: &str| (name.to_owned(), id.to_owned());
    assert!(each_linked(&[credit("A", "1"), credit("B", "2")]));
    assert!(!each_linked(&[credit("A", "1"), credit("B", "")]));
    assert!(!each_linked(&[credit("A", "1")]));
    assert!(!each_linked(&[]));
    assert!(code.contains("if error.is_none() && slow.is_none() && each_linked(&t.credits) {"));
}

/// A chip for what has to be asked of the internet (an artist's radio): offline (see
/// `net`), greyed and saying so when pointed at, as a song's menu has its radio
/// (`songs::item`). Online, a chip like any other.
pub(crate) fn net_chip(ui: &mut Ui, label: &str) -> egui::Response {
    if crate::net::up() {
        return chip_response(ui, label, false);
    }
    let p = pal();
    let text = RichText::new(label).size(12.0).monospace().color(p.text);
    // (Its padding set and put back, not in a scope: see `chip_response`.)
    let padding = std::mem::replace(&mut ui.spacing_mut().button_padding, vec2(9.0, 4.0));
    let resp = ui.add_enabled(false, egui::Button::new(text).fill(p.hover).corner_radius(6).wrap_mode(egui::TextWrapMode::Extend)).on_disabled_hover_text(crate::net::NEEDS);
    ui.spacing_mut().button_padding = padding;
    resp
}

/// Offline, the Artist radio chip is greyed (it opened a station nothing could be
/// found for); online it is the chip it was, the same size either way.
#[cfg(test)]
#[test]
fn the_artist_radio_chip_is_greyed_while_offline() {
    let shown = || {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut got = None;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let resp = net_chip(ui, "Artist radio");
            got = Some((resp.enabled(), resp.rect.size()));
        });
        out.textures_delta.clear();
        got.unwrap()
    };
    let (on, size) = shown();
    assert!(on);
    // (On this test's thread only.)
    crate::net::offline_here();
    assert_eq!(shown(), (false, size));
    let src = include_str!("views.rs");
    assert!(src[..src.find("#[cfg(test)]").unwrap()].contains("if net_chip(ui, \"Artist radio\").clicked() {"));
}

/// The row of chips that keeps a list to some of its songs: where they're from (the
/// places it has, when it has more than one), downloaded, with a music video, not
/// played yet, and Clear while any is on. Gives what it's kept to, once changed.
fn list_chips(ui: &mut Ui, tracks: &[Track], only: &crate::arrange::Only) -> Option<crate::arrange::Only> {
    use crate::arrange::Place;
    let mut has = tracks.iter().fold(0u8, |bits, t| bits | Place::of(&t.uri).bit());
    if has.count_ones() < 2 {
        has = 0;
    }
    let mut out = *only;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let places: Vec<Place> = Place::ALL.into_iter().filter(|p| (has | only.places) & p.bit() != 0).collect();
        for place in &places {
            if chip_response(ui, place.name(), only.places & place.bit() != 0).on_hover_text(format!("Only songs from {}; with other places on, songs from any of them", place.name())).clicked() {
                out.places ^= place.bit();
            }
        }
        if !places.is_empty() {
            // (A gap between where songs are from and the rest.)
            ui.add_space(8.0);
        }
        let others: [(&str, bool, &str); 3] = [
            ("Downloaded", only.downloaded, concat!("Only songs downloaded to ", crate::os::this_pc!(), ": they start at once, and play offline")),
            ("Has music video", only.video, "Only songs with a music video. Known for songs whose video has been looked up"),
            ("Not played yet", only.unplayed, "Only songs you haven't played in noobify (nor in a Spotify history you brought in)"),
        ];
        for (n, (label, on, hint)) in others.into_iter().enumerate() {
            if chip_response(ui, label, on).on_hover_text(hint).clicked() {
                match n {
                    0 => out.downloaded = !on,
                    1 => out.video = !on,
                    _ => out.unplayed = !on,
                }
            }
        }
        if only.any() {
            ui.add_space(8.0);
            if chip_response(ui, "Clear", false).on_hover_text("Show every song again").clicked() {
                out = Default::default();
            }
        }
    });
    (out != *only).then_some(out)
}

/// The library's sort, an icon at `at` with the menu it opens. Gives the one picked.
fn library_sort_control(ui: &mut Ui, at: Rect, sort: crate::arrange::LibSort) -> Option<crate::arrange::LibSort> {
    use crate::arrange::LibSort;
    let p = pal();
    let resp = ui.interact(at, ui.scope_id().with("library-sort"), Sense::click());
    icon_at(ui, at.center(), "\u{f0dc}", 13.0, if resp.hovered() || popup_open_for(&resp) { p.text } else { p.dim });
    let resp = hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), &format!("Sort your library: {}", sort.name().to_lowercase()));
    let mut picked = None;
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(150.0);
        ui.label(RichText::new("Sort by").size(11.5).color(p.dim));
        for way in LibSort::ALL {
            if ui.add(egui::Button::selectable(way == sort, way.name())).clicked() {
                picked = Some(way);
            }
        }
    });
    picked.filter(|&way| way != sort)
}

/// How wide `sort_control` is drawn, with its words or as an icon.
fn sort_control_w(ui: &Ui, view: &crate::arrange::View, words: bool) -> f32 {
    if !words {
        return 24.0;
    }
    ui.painter().layout_no_wrap(view.sort.name().to_owned(), FontId::proportional(12.5), pal().dim).size().x + 16.0
}

/// Whether the filter's lower-cased copy of a list's words (`lowered`: the list's
/// `arrange::stamp` and the visit it was made on, then the words) is no longer that of
/// the list as it is: changed (`stamp`, `len`), or another page (`visit`).
fn lowered_is_stale(lowered: &(usize, u64, Vec<String>), stamp: usize, len: usize, visit: u64) -> bool {
    lowered.0 != stamp || lowered.1 != visit || lowered.2.len() != len
}

/// A page's row of buttons under its title, wrapping onto more rows inside the page
/// (`right`: its right edge) where they don't all fit on one. `tall`: its first row's
/// height. A plain row ran past the edge instead, and whatever is wider than the page
/// widens it: the list under the row then lost its last columns off the window.
fn actions_row(ui: &mut Ui, right: f32, tall: f32, add: impl FnOnce(&mut Ui)) -> Rect {
    let width = (right - ui.cursor().left()).max(0.0);
    ui.allocate_ui_with_layout(vec2(width, tall), Layout::left_to_right(Align::Center).with_main_wrap(true), add).response.rect
}

/// What a list's row says about the list itself (the filter box, the sort, the filter's
/// chips, the check for changes and the count), at the right of an `actions_row`:
/// beside its buttons when all of it fits in what the last row has left (`need`: its
/// width at its narrowest, see `list_tools_w`), else on a row of its own under them,
/// as wide as the page. Never squeezed out by the buttons, as it was on one row.
fn list_tools(ui: &mut Ui, need: f32, add: impl FnOnce(&mut Ui)) -> Rect {
    let (left, whole) = (ui.available_size_before_wrap().x, ui.max_rect().width());
    let width = if list_tools_beside(left, need) { left.max(0.0) } else { whole };
    ui.allocate_ui_with_layout(vec2(width, 28.0), Layout::right_to_left(Align::Center), add).response.rect
}

/// Whether `list_tools` goes beside the buttons: when the row has `need` left.
fn list_tools_beside(left: f32, need: f32) -> bool {
    left >= need
}

/// The room `list_tools` takes at its narrowest with everything in it, for a list of
/// `songs`: the filter box at its least (a list of more than 15), the sort as an icon
/// and the chips' icon (more than one song), the check for changes (`asks_spotify`)
/// and the count (`counted_w` wide), 10 between each.
fn list_tools_w(songs: usize, asks_spotify: bool, counted_w: f32) -> f32 {
    let parts = [if songs > 15 { 150.0 } else { 0.0 }, if songs > 1 { 24.0 + 10.0 + 24.0 } else { 0.0 }, if asks_spotify { 30.0 } else { 0.0 }, counted_w];
    parts.iter().filter(|w| **w > 0.0).map(|w| w + 10.0).sum::<f32>() - if parts.iter().any(|w| *w > 0.0) { 10.0 } else { 0.0 }
}

/// How long a list plays for, in words: "3 hr 12 min", "47 min", "1 hr", or "40 sec"
/// for one under a minute. Only songs whose length is known are counted (a local file
/// not read yet, or a song known by name alone, has none); `None` when none is, or
/// when they come to under a second (never "0 sec").
fn length_said(songs: &[Track]) -> Option<String> {
    let secs = songs.iter().map(|t| u64::from(t.duration_ms)).sum::<u64>() / 1000;
    let (hours, mins) = (secs / 3600, secs % 3600 / 60);
    match (hours, mins) {
        // (Under a second in all, as when no length is known: nothing worth saying.)
        _ if secs == 0 => None,
        (0, 0) => Some(format!("{secs} sec")),
        (0, _) => Some(format!("{mins} min")),
        (_, 0) => Some(format!("{hours} hr")),
        _ => Some(format!("{hours} hr {mins} min")),
    }
}

/// What the header says of how many songs a list has, in the `room` left on its row:
/// the count with the list's length (`timed`) where that fits, else the count alone,
/// else nothing. It never asks for more room than there is, so never widens the row.
fn counted_words<'a>(counted: &'a str, timed: Option<&'a str>, room: f32, width: impl Fn(&str) -> f32) -> Option<&'a str> {
    timed.into_iter().chain([counted]).find(|words| width(words) <= room)
}

/// "Save to library" on a page opened from a link: what it says, whether it can be
/// clicked, and why. Saved already (`kept`), it says so and does nothing more; while
/// the page's songs are still coming in (`loading`) it waits for all of them.
fn save_whole(kept: bool, loading: bool) -> (&'static str, bool, &'static str) {
    match (kept, loading) {
        (true, _) => ("In your library", false, "Saved as a playlist of your own"),
        (false, true) => ("Save to library", false, "Once all its songs are here"),
        (false, false) => ("Save to library", true, "Keeps all of it as a playlist of your own"),
    }
}

/// Whether an album's page says "Saved": it is among the library's albums, saved here
/// or on Spotify.
fn album_saved(albums: &[Card], id: &str) -> bool {
    albums.iter().any(|a| a.id == id)
}

/// How wide a chip saying `label` is (see `chip_response`).
fn chip_w(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_owned(), FontId::monospace(12.0), pal().text).size().x + 18.0
}

/// Whether a page has its row of buttons under its title: any list with songs in it,
/// and, empty, a playlist of the library's (its menu renames it, changes its cover,
/// pins and deletes it) or a list Spotify is asked about (the check for changes).
/// Without the row an emptied playlist could not be renamed or deleted from its page.
/// And, empty, a page with buttons `of_its_own` that need no songs: an artist's or a
/// channel's (Follow, Artist radio, its menu), a list from a link (Save to library),
/// one pinned or to pin. An artist with no songs listed could not be followed.
fn actions_row_shows(songs: usize, library_playlist: bool, asks_spotify: bool, of_its_own: bool) -> bool {
    songs > 0 || library_playlist || asks_spotify || of_its_own
}

/// What the list is sorted by, in words with a caret ("Custom order"), or where
/// there's no room for them an icon (lit while the list is sorted), and the menu it
/// opens: each way to sort, the one on turned the other way by picking it again.
/// Gives the view as changed.
fn sort_control(ui: &mut Ui, view: &crate::arrange::View, words: bool) -> Option<crate::arrange::View> {
    use crate::arrange::Sort;
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(sort_control_w(ui, view, words), 28.0), Sense::click());
    let ink = if resp.hovered() || popup_open_for(&resp) { p.text } else { p.dim };
    let hint = if words {
        let said = ui.painter().layout_no_wrap(view.sort.name().to_owned(), FontId::proportional(12.5), ink);
        let px = ui.pixels_per_point();
        let y = ((rect.center().y - said.size().y / 2.0) * px).round() / px;
        ui.painter().galley(pos2(rect.left(), y), said, ink);
        icon_at(ui, pos2(rect.right() - 5.0, rect.center().y), "\u{f0d7}", 10.0, ink);
        "Sort".to_owned()
    } else {
        icon_at(ui, rect.center(), "\u{f0dc}", 13.0, if view.sort != Sort::Own { p.accent } else { ink });
        if view.sort == Sort::Own { "Sort".to_owned() } else { format!("Sorted by {}, {}", view.sort.name().to_lowercase(), view.sort.way(view.desc)) }
    };
    let resp = hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), &hint);
    let mut changed = None;
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(170.0);
        ui.label(RichText::new("Sort by").size(11.5).color(p.dim));
        for sort in Sort::ALL {
            let on = view.sort == sort;
            let mut next = *view;
            next.picked(sort);
            // The whole row's width, the way it goes drawn in the button's own right
            // padding (`sort_caret_at`), never beside it.
            let pick = ui.add(egui::Button::selectable(on, sort.name()).min_size(vec2(ui.available_width(), 0.0)));
            if on && sort != Sort::Own {
                // The way it goes: up for its first way (A to Z, oldest first).
                icon_at(ui, sort_caret_at(pick.rect), if view.desc { "\u{f0d7}" } else { "\u{f0d8}" }, 11.0, p.accent);
            }
            let hint = if sort == Sort::Own { "As the list itself has them".to_owned() } else { format!("{}, {}", sort.name(), next.sort.way(next.desc)) };
            if pick.on_hover_text(hint).clicked() {
                changed = Some(next);
                ui.close();
            }
        }
        ui.separator();
        ui.label(RichText::new("View as").size(11.5).color(p.dim));
        for (compact, name, hint) in [(false, "List", "Each song with its cover, the artists under the title"), (true, "Compact", "Each song on one line, so more fit")] {
            if ui.add(egui::Button::selectable(view.compact == compact, name).min_size(vec2(ui.available_width(), 0.0))).on_hover_text(hint).clicked() {
                changed = Some(crate::arrange::View { compact, ..*view });
                ui.close();
            }
        }
    });
    changed
}

/// Where the sort menu's caret (which way the sort on goes) is centred: in the row's
/// own right padding, inside its rect.
fn sort_caret_at(row: Rect) -> egui::Pos2 {
    pos2(row.right() - 10.0, row.center().y)
}

/// A switch over Now Playing: a small pill, filled softly with the accent and ringed
/// with it while on, only outlined while off. True when clicked.
fn switch(ui: &mut Ui, label: &str, on: bool, hint: &str) -> bool {
    switch_response(ui, label, on, hint).clicked()
}

/// `switch`, giving its response (for a popover to open from).
/// Highlights while its attached `Popup::menu` is open and suppresses its hover tooltip while open.
fn switch_response(ui: &mut Ui, label: &str, on: bool, hint: &str) -> egui::Response {
    let p = pal();
    let measure = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.5), p.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(measure.size().x + 26.0, 24.0), Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let on = on || open;
    let rect = snap(ui, rect);
    let hot = resp.hovered();
    let (fill, ring) = if on { (p.accent.gamma_multiply(if hot { 0.32 } else { 0.22 }), p.accent.gamma_multiply(0.75)) } else { (if hot { p.hover } else { Color32::TRANSPARENT }, p.text.gamma_multiply(if hot { 0.35 } else { 0.2 })) };
    ui.painter().rect_filled(rect, 12.0, fill);
    ui.painter().rect_stroke(rect, 12.0, Stroke::new(1.0, ring), egui::StrokeKind::Inside);
    let color = if hot && !on { p.text } else if on { p.text } else { p.dim };
    let words = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.5), color);
    let ink = words.mesh_bounds;
    let px = ui.pixels_per_point();
    let y = if ink.is_finite() { rect.center().y - ink.center().y } else { rect.center().y - words.size().y / 2.0 };
    ui.painter().galley(pos2(((rect.center().x - words.size().x / 2.0) * px).round() / px, (y * px).round() / px), words, color);
    if open || hint.is_empty() {
        resp
    } else {
        resp.on_hover_text(hint)
    }
}

/// The strip over the page when there is an update to act on (see `update::banner`):
/// what is new in one line, the button for it, and "Later" for the rest of this run.
/// The top bar's button stays whatever is chosen here.
fn update_banner_ui(ui: &mut Ui) {
    use crate::update::Act;
    let Some(banner) = crate::update::banner() else { return };
    let p = pal();
    let (head, action) = match banner.act {
        Act::Restart => (format!("noobify {} is ready.", crate::update::label(&banner.version)), "Restart to update"),
        Act::Download => (format!("noobify {} is out.", crate::update::label(&banner.version)), "Update"),
        Act::Page => (format!("noobify {} is out.", crate::update::label(&banner.version)), "Open download"),
    };
    let words = if banner.summary.is_empty() { head } else { format!("{head} {}", banner.summary) };
    let (mut act, mut later) = (false, false);
    Frame::new().fill(p.hover.gamma_multiply(0.55)).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            // The buttons keep their room; the words take what is left and are cut
            // short (the whole line is in the hover) rather than overflow a narrow page.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                later = chip(ui, "Later", false);
                act = chip(ui, action, true);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(&words).size(13.0).color(p.text)).truncate());
                });
            });
        });
    });
    ui.add_space(6.0);
    if act {
        match banner.act {
            Act::Restart => crate::update::restart(),
            Act::Download => crate::update::download_now(),
            Act::Page => {
                if let crate::update::State::Available(m) = crate::update::state() {
                    crate::remote::open_url(&crate::update::page_of(&m));
                }
            }
        }
    }
    if later {
        crate::update::later(&banner.version);
    }
}
/// A small button in the top bar while there is an update to act on; nothing
/// otherwise. `Some(true)` when clicked to restart into a downloaded update,
/// `Some(false)` when clicked to read about one that is only announced.
fn update_notice(ui: &mut Ui) -> Option<bool> {
    use crate::update::State;
    let p = pal();
    let (ready, labels, hint) = match crate::update::state() {
        State::Ready(m) if crate::update::older(&m.version) => (true, ["Ready to go back: restart".to_owned(), "Go back".to_owned()], format!("noobify {} is downloaded. Click to restart and go back to it.", m.version)),
        State::Ready(m) => (true, ["Update ready: restart".to_owned(), "Update ready".to_owned()], format!("noobify {} is downloaded. Click to restart and install it.", m.version)),
        State::Available(m) => (false, [format!("noobify {} is out", m.version), "Update".to_owned()], "A newer noobify is out. Click to see it in Settings.".to_owned()),
        State::Blocked(m) => (false, [format!("noobify {} blocked by Windows", m.version), "Blocked".to_owned()], "Windows' Smart App Control won't run unsigned updates, even by hand. This version keeps working. Click for more in Settings.".to_owned()),
        State::NotInstalled(m) => (false, [format!("noobify {} didn't install", m.version), "Update".to_owned()], "The update didn't finish installing; this version works as before. Click to see how to install it in Settings.".to_owned()),
        _ => return None,
    };
    // The longest wording the bar has room for beside the search box; an icon when
    // it has room for neither.
    let room = ui.available_width() - 30.0;
    let words = |label: &str| RichText::new(label).size(12.0).monospace().color(p.accent);
    let fits = |label: &String| egui::WidgetText::from(words(label)).into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button).size().x <= room;
    let text = labels.iter().find(|label| fits(label)).map_or_else(|| RichText::new("\u{f021}").size(12.0).color(p.accent), |label| words(label));
    let clicked = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = vec2(9.0, 4.0);
            ui.add(egui::Button::new(text).fill(p.hover).corner_radius(6).wrap_mode(egui::TextWrapMode::Extend)).on_hover_text(hint).clicked()
        })
        .inner;
    clicked.then_some(ready)
}

/// Home, back and forward in one rounded group. Returns which was clicked (0, 1, 2).
/// Makes `rect` behave like a window title bar: drag to move, double-click to maximise.
pub(crate) fn title_drag(ui: &mut Ui, rect: Rect) {
    // (A window pinned in place stays put.)
    if crate::pin::locked() {
        return;
    }
    let bar = ui.interact(rect, ui.scope_id().with("title-drag"), Sense::click_and_drag());
    if bar.double_clicked() {
        let maxed = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
    } else if bar.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Minimise, maximise and close, for a right-to-left row.
pub(crate) fn window_buttons(ui: &mut Ui) {
    let p = pal();
    let maxed = ui.input(|i| i.viewport().maximized.unwrap_or(false));
    ui.spacing_mut().item_spacing.x = 2.0;
    let locked = crate::pin::locked();
    for (kind, tip) in [(2, "Close"), (1, if maxed { "Restore" } else { "Maximize" }), (0, "Minimize")] {
        // (A window pinned in place keeps its size.)
        if kind == 1 && locked {
            continue;
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 28.0), Sense::click());
        let resp = resp.on_hover_text(tip);
        let hot = resp.hovered();
        if hot {
            ui.painter().rect_filled(rect, 7.0, if kind == 2 { Color32::from_rgb(196, 43, 28) } else { p.text.gamma_multiply(0.12) });
        }
        let line = Stroke::new(1.2, if hot { if kind == 2 { Color32::WHITE } else { p.text } } else { p.dim });
        let (c, r) = (rect.center(), 4.5);
        match kind {
            0 => {
                ui.painter().line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], line);
            }
            1 if maxed => {
                ui.painter().rect_stroke(Rect::from_center_size(c + vec2(-1.0, 1.0), vec2(7.5, 7.5)), 1.5, line, egui::StrokeKind::Middle);
                ui.painter().line_segment([pos2(c.x - 2.0, c.y - 4.5), pos2(c.x + 4.5, c.y - 4.5)], line);
                ui.painter().line_segment([pos2(c.x + 4.5, c.y - 4.5), pos2(c.x + 4.5, c.y + 2.0)], line);
            }
            1 => {
                ui.painter().rect_stroke(Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r)), 1.5, line, egui::StrokeKind::Middle);
            }
            _ => {
                ui.painter().line_segment([c + vec2(-r, -r), c + vec2(r, r)], line);
                ui.painter().line_segment([c + vec2(-r, r), c + vec2(r, -r)], line);
            }
        }
        if resp.clicked() {
            ui.ctx().send_viewport_cmd(match kind {
                0 => egui::ViewportCommand::Minimized(true),
                1 => egui::ViewportCommand::Maximized(!maxed),
                _ => egui::ViewportCommand::Close,
            });
        }
    }
    let (rect, _) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::hover());
    crate::pin::button(ui, rect, false);
}

/// Without the system frame the window edges are ours to make resizable.
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as C, viewport::ResizeDirection as D};
    let (maxed, pos, pressed) = ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let (Some(pos), false, false) = (pos, maxed, crate::pin::locked()) else { return };
    let area = ctx.content_rect();
    const EDGE: f32 = 5.0;
    let (l, r, t, b) = (pos.x < area.left() + EDGE, pos.x > area.right() - EDGE, pos.y < area.top() + EDGE, pos.y > area.bottom() - EDGE);
    let (dir, cursor) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, C::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, C::ResizeNeSw),
        (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
        (true, ..) => (D::West, C::ResizeHorizontal),
        (_, true, ..) => (D::East, C::ResizeHorizontal),
        (_, _, true, _) => (D::North, C::ResizeVertical),
        (_, _, _, true) => (D::South, C::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

/// The way about, at the left of the top bar: back and forward as two quiet arrows,
/// then the two places to start from, Home and Dig, as one pair of named tabs with the
/// one being looked at filled in; in a narrow window (`named` false) the tabs are their
/// pictures alone. Gives what was clicked: 0 Home, 1 back, 2 forward, 3 Dig; and
/// whether the pointer is on the Dig's tab.
fn nav_pill(ui: &mut Ui, at: Option<usize>, can_back: bool, can_forward: bool, named: bool) -> (Option<usize>, bool) {
    const H: f32 = 34.0;
    let p = pal();
    let mut clicked = None;
    let mut to_dig = false;

    let (arrows, _) = ui.allocate_exact_size(vec2(60.0, H), Sense::hover());
    let arrows = snap(ui, arrows);
    for (i, icon, enabled, what, act) in [(1, icons().back, can_back, "Back", Hot::PageBack), (2, icons().forward, can_forward, "Forward", Hot::PageForward)] {
        let cell = Rect::from_min_size(pos2(arrows.left() + (i - 1) as f32 * 30.0, arrows.top()), vec2(30.0, H));
        let color = if enabled { p.text } else { p.dim.gamma_multiply(0.45) };
        if ctl_at(ui, cell.shrink2(vec2(1.0, 3.0)), what, icon, 12.0, color, &keys::hint(what, act)).clicked() && enabled {
            clicked = Some(i);
        }
    }
    ui.add_space(6.0);

    // Each tab is as wide as its name, with its little picture before it.
    let font = FontId::new(13.5, theme::bold());
    let tabs = [(0, "Home", "Home"), (3, crate::dig::PLACE, crate::dig::PLACE_HINT)];
    let widths: Vec<f32> = tabs.iter().map(|(_, name, _)| ui.painter().layout_no_wrap((*name).to_owned(), font.clone(), p.text).size().x + 50.0).map(|w| if named { w } else { 42.0 }).collect();
    let (rect, _) = ui.allocate_exact_size(vec2(widths.iter().sum::<f32>() + 6.0, H), Sense::hover());
    let rect = snap(ui, rect);
    ui.painter().rect_filled(rect, H / 2.0, p.hover);
    ui.painter().rect_stroke(rect, H / 2.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let mut left = rect.left() + 3.0;
    for ((which, name, hint), width) in tabs.into_iter().zip(widths) {
        let tab = Rect::from_min_size(pos2(left, rect.top() + 3.0), vec2(width, H - 6.0));
        left += width;
        let resp = ui.interact(tab, ui.scope_id().with(("nav-tab", which)), Sense::click());
        if which == 3 {
            crate::tour::mark(ui, "dig", tab);
            to_dig = resp.hovered();
        }
        let here = at == Some(which);
        if here {
            ui.painter().rect_filled(tab, tab.height() / 2.0, p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(tab, tab.height() / 2.0, p.accent.gamma_multiply(0.22));
        }
        let ink = if here { p.on_accent() } else { p.text };
        let c = pos2(tab.left() + 21.0, tab.center().y);
        if which == 0 {
            // A little house: roof, two walls and a lintel, leaving the doorway open.
            let s = 6.5;
            let eaves = (c.y - s * 0.1).round();
            ui.painter().add(egui::Shape::convex_polygon(vec![pos2(c.x - s * 1.1, eaves), pos2(c.x, c.y - s * 1.05), pos2(c.x + s * 1.1, eaves)], ink, Stroke::NONE));
            let (floor, door) = ((c.y + s * 0.9).round(), s * 0.24);
            for wall in [Rect::from_min_max(pos2(c.x - s * 0.76, eaves), pos2(c.x - door, floor)), Rect::from_min_max(pos2(c.x + door, eaves), pos2(c.x + s * 0.76, floor)), Rect::from_min_max(pos2(c.x - door, eaves), pos2(c.x + door, eaves + s * 0.5))] {
                ui.painter().rect_filled(wall, 0.0, ink);
            }
        } else {
            // A record: the disc, one groove, and the hole in its label.
            let fill = if here { p.accent } else { p.bg };
            ui.painter().circle_filled(c, 7.5, ink);
            ui.painter().circle_stroke(c, 5.0, Stroke::new(1.0, fill));
            ui.painter().circle_filled(c, 2.4, fill);
        }
        if named {
            ui.painter().text(pos2(tab.left() + 35.0, tab.center().y), Align2::LEFT_CENTER, name, font.clone(), ink);
        }
        // Offline (see `net`), the Dig waits: its crates come from the internet.
        if which == 3 && !here && !crate::net::up() {
            ui.painter().rect_filled(tab, tab.height() / 2.0, p.bg.gamma_multiply(0.6));
            resp.on_hover_text(crate::net::NEEDS);
            continue;
        }
        if hover(resp, &keys::hint(hint, if which == 0 { Hot::Home } else { Hot::Dig })).clicked() {
            clicked = Some(which);
        }
    }
    (clicked, to_dig)
}

/// Where a library row dragged to `y` would go among the pinned rows `pins` (top to
/// bottom), and the height to mark it at: before the first whose middle is below the
/// pointer, else after the last. One not pinned goes there only when let go among them
/// (or just under the last): anywhere further down it stays as it is.
fn drop_spot(pins: &[(Rect, Pin)], dragged: &Pin, y: f32) -> Option<(Spot, f32)> {
    let (last, rect) = pins.last().map(|(r, p)| (p, *r))?;
    let gap = 1.0;
    match pins.iter().find(|(r, _)| y < r.center().y) {
        Some((r, p)) => Some((Spot::Before(p.clone()), r.top() - gap)),
        None if pins.iter().any(|(_, p)| p == dragged) || y < rect.bottom() + rect.height() / 2.0 => Some((Spot::After(last.clone()), rect.bottom() + gap)),
        None => None,
    }
}

/// One library entry in the sidebar (artwork, name and what kind of thing it is); the answer says whether it was clicked, and takes a
/// right-click menu. `pinned` is whether it is pinned, for one that can be: that one
/// can also be dragged (among the pins, see `sidebar`).
fn lib_row_at(ui: &mut Ui, kind: Kind, c: &Card, here: bool, pinned: Option<bool>) -> egui::Response {
    let p = pal();
    let sense = if pinned.is_some() { Sense::click_and_drag() } else { Sense::click() };
    let caption = match kind {
        Kind::Playlist if !c.sub.is_empty() => format!("Playlist · {}", c.sub),
        Kind::Playlist | Kind::Liked => "Playlist".to_owned(),
        Kind::Album => format!("Album · {}", c.sub),
        Kind::Artist => "Artist".to_owned(),
        _ => c.sub.clone(),
    };
    // In the folded rail: the cover alone, its name on hover beside it, and the one
    // open marked by a bar at its side as well as the highlight.
    if ui.available_width() < RAIL_W {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        // The square the cover sits in, on the rail's centre line, is what's hovered.
        let rect = snap(ui, Rect::from_center_size(row.center(), vec2(52.0, 52.0)));
        let resp = ui.interact(rect, ui.next_auto_id().with(&c.id), sense);
        if ui.is_rect_visible(rect) {
            if resp.hovered() || here {
                ui.painter().rect_filled(rect, 8.0, p.hover);
            }
            let art = Rect::from_center_size(rect.center(), vec2(44.0, 44.0));
            let round = if kind == Kind::Artist { 22.0 } else { 5.0 };
            card_cover(ui, art, c, round, kind);
            if here {
                // The one open: ringed in the accent.
                ui.painter().rect_stroke(art.expand(2.5), round + 2.5, Stroke::new(1.5, p.accent), egui::StrokeKind::Middle);
            }
        }
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        return resp.on_hover_ui_at_pointer(|ui| {
            ui.label(RichText::new(&c.name).size(13.5).strong().color(if here { p.accent } else { p.text }));
            ui.label(RichText::new(&caption).size(12.0).color(p.dim));
        });
    }
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), sense);
    let rect = snap(ui, rect);
    if !ui.is_rect_visible(rect) {
        return resp;
    }
    if resp.hovered() || here {
        ui.painter().rect_filled(rect, 4.0, p.hover);
    }
    let art = Rect::from_min_size(rect.min + vec2(6.0, 6.0), vec2(42.0, 42.0));
    card_cover(ui, art, c, if kind == Kind::Artist { 21.0 } else { 3.0 }, kind);
    let text = Rect::from_min_max(pos2(art.right() + 10.0, rect.top() + 7.0), pos2(rect.right() - 6.0, rect.bottom() - 7.0));
    let (top, mut bottom) = text.split_top_bottom_at_fraction(0.54);
    text_in(ui, top, &c.name, 14.0, if here { p.accent } else { p.text });
    if pinned == Some(true) {
        // A small pin ahead of what it is, as quiet as the words.
        icon_at(ui, pos2(bottom.left() + 4.5, bottom.center().y), "\u{f08d}", 10.0, p.dim);
        bottom.min.x += 14.0;
    }
    text_in(ui, bottom, &caption, 12.0, p.dim);
    resp
}

/// What was done on a compact song row (see `song_row`).
struct RowDid {
    /// Play it: a double-click anywhere, or a click on its cover.
    play: bool,
    /// One of the row's own buttons.
    quick: Option<crate::songs::SongAction>,
    /// What was picked from its heart, its ⋯ or its menu (see `song_chrome`).
    picked: Option<Act>,
    resp: egui::Response,
}

/// A compact song row: cover, title and artist on two lines, as the side panel's lists
/// have them. The cover shows a play button while the row is hovered. At its right end,
/// as in every song list: the row's own buttons (`quick`, while hovered), the heart and
/// the ⋯ of the song's menu, which a right-click opens too.
fn song_row(ui: &mut Ui, t: &Track, liked: bool, quick: &[crate::songs::SongAction], site: &Site, playlists: &[Card]) -> RowDid {
    song_row_picked(ui, t, liked, quick, site, playlists, None)
}

/// `song_row`, in a party's queue: who picked it (`picked`, see `Picker`) on a pill at the
/// end of its second line.
fn song_row_picked(ui: &mut Ui, t: &Track, liked: bool, quick: &[crate::songs::SongAction], site: &Site, playlists: &[Card], picked: Option<&Picker>) -> RowDid {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
    let rect = snap(ui, rect);
    let id = resp.id;
    // Whatever the list asks for, a row's own button is only what the song's menu has
    // (see `entity_menu::quick_allowed`): no Not interested on a liked song or a file.
    let local = crate::local::is_local(&t.uri);
    let quick: Vec<crate::songs::SongAction> = quick.iter().copied().filter(|a| crate::entity_menu::quick_allowed(*a, liked, local)).collect();
    let hot = ui.rect_contains_pointer(rect) || crate::songs::more_open(ui, id) || resp.context_menu_opened();
    if hot {
        ui.painter().rect_filled(rect, 4.0, p.hover);
    }
    let art = Rect::from_min_size(rect.min + vec2(5.0, 5.0), vec2(40.0, 40.0));
    cover(ui, art, t.art.as_deref(), 3.0, &t.album, Kind::Album);
    let button = ui.interact(art, id.with("play"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if hot {
        ui.painter().rect_filled(art, 3.0, Color32::from_black_alpha(150));
        let c = art.center();
        let tri = vec![pos2(c.x - 5.0, c.y - 7.0), pos2(c.x + 7.0, c.y), pos2(c.x - 5.0, c.y + 7.0)];
        ui.painter().add(egui::Shape::convex_polygon(tri, if button.hovered() { p.accent } else { Color32::WHITE }, Stroke::NONE));
    }
    // From the right end: the ⋯, the heart, then the row's own.
    let spot = |i: usize| Rect::from_center_size(pos2(rect.right() - 17.0 - 26.0 * i as f32, rect.center().y), vec2(26.0, 26.0));
    let mut pressed = None;
    if hot {
        for (i, a) in quick.iter().enumerate() {
            if crate::songs::quick(ui, spot(2 + i), (id, i), *a).clicked() {
                pressed = Some(*a);
            }
        }
    }
    let used = if hot { 2 + quick.len() } else if liked { 2 } else { 0 };
    let right = if used == 0 { rect.right() - 6.0 } else { spot(used - 1).left() - 4.0 };
    let text = Rect::from_min_max(pos2(art.right() + 10.0, rect.top() + 6.0), pos2(right, rect.bottom() - 6.0));
    let (top, mut bottom) = text.split_top_bottom_at_fraction(0.54);
    title_in(ui, top, &t.name, FontId::proportional(14.0), p.text);
    if let Some(picker) = picked {
        // (Never more than half the line: the artist keeps the rest.)
        let pill = picker_pill(ui, pos2(bottom.right(), bottom.center().y + 1.0), bottom.width() * 0.5, picker, ("picked", rect.min.y as i32));
        bottom.max.x = pill.left() - 6.0;
    }
    text_in(ui, bottom, &t.artists, 12.0, p.dim);
    let did = chrome(ui, site, t, liked, playlists, id, Chrome { on: Some(&resp), heart: Some(spot(1)), more: Some(spot(0)), hot: Some(hot), ..Default::default() });
    RowDid { play: resp.double_clicked() || button.clicked(), quick: pressed, picked: did, resp }
}

impl RowDid {
    /// What its heart or its own buttons come to (playing it is the list's own to say).
    fn act(&mut self, t: &Track, place: &Place) -> Option<Act> {
        self.picked.take().or_else(|| self.quick.and_then(|a| song_do(a, t, place)))
    }
}

impl crate::App {
    /// A search's head: what kind of thing to show (All, Songs, Artists, Albums,
    /// Playlists, Library) and from where (All, Spotify, YouTube, SoundCloud, Local), the
    /// one filter applying to the songs, the top result and every shelf alike. On All:
    /// the top result beside the first songs from everywhere (see `search::top_result`
    /// and `search::blend_top_songs`), then a row each of artists, albums, playlists, the
    /// listener's own and SoundCloud's and YouTube's uploads, always in that order
    /// whenever each arrives. `shown`: the songs as the Songs tab lists them.
    fn search_head(&mut self, ui: &mut Ui, shown: &[usize], by_source: &[usize; 5], records_from: &str, playing: Option<&str>) -> Option<Act> {
        use crate::arrange::Place;
        use crate::search::{card_place, source_shows};
        let p = pal();
        let Some(Nav::Search(q)) = self.nav.clone() else { return None };
        let (ty, src) = (self.search_tab.1, self.search_tab.2);
        let mut act = None;
        // Each shelf's cards and songs, kept to the source picked.
        let slot = |n: u8| self.page.sections.iter().find(|s| s.slot == n);
        let cards_of = |n: u8, f: u8| -> Vec<(Kind, Card)> { slot(n).map(|s| s.cards.iter().enumerate().filter(|(_, c)| source_shows(f, card_place(&c.id))).map(|(i, c)| (s.kind_of(i), c.clone())).collect()).unwrap_or_default() };
        let songs_of = |n: u8, f: u8| -> Vec<Track> { slot(n).map(|s| s.tracks.iter().filter(|t| source_shows(f, Place::of(&t.uri))).cloned().collect()).unwrap_or_default() };
        let own_lists = |f: u8| -> Vec<(Kind, Card)> { cards_of(crate::SLOT_PLAYLISTS, f).into_iter().filter(|(_, c)| card_place(&c.id) == Place::Local).collect() };
        // What each source has, anywhere on the page (a source with nothing is left out).
        let hits = |f: u8| by_source[f as usize] + (1..=6).map(|n| cards_of(n, f).len() + songs_of(n, f).len()).sum::<usize>();
        let records = if records_from == "Spotify" { "Spotify" } else { "Catalogue" };
        // The kinds, each with how many it has.
        let counts = [0, shown.len(), cards_of(crate::SLOT_ARTISTS, src).len(), cards_of(crate::SLOT_ALBUMS, src).len(), cards_of(crate::SLOT_PLAYLISTS, src).len(), songs_of(crate::SLOT_LIBRARY, src).len() + own_lists(src).len()];
        let kinds: Vec<(u8, String, &str)> = [(0u8, "All", "Everything found, the best of each kind first"), (1, "Songs", "Every song found, records first, then uploads"), (2, "Artists", "Artists"), (3, "Albums", "Albums and singles"), (4, "Playlists", "Your playlists, then Spotify's"), (5, "Library", concat!("Your own: songs on ", crate::os::this_pc!(), ", liked and kept, and your playlists"))]
            .into_iter()
            .filter(|(n, _, _)| *n <= 1 || counts[*n as usize] > 0 || ty == *n)
            .map(|(n, label, hint)| (n, if n == 0 { label.to_owned() } else { format!("{label}  {}", counts[n as usize]) }, hint))
            .collect();
        let sc_waiting = self.loading && hits(3) == 0;
        let sources: Vec<(u8, String, &str)> = [(0u8, "All", "Every source"), (1, records, "Records from Spotify, or the open catalogue without it"), (2, "YouTube", "Uploads on YouTube"), (3, "SoundCloud", "Tracks on SoundCloud that play without a subscription"), (4, "Local", concat!("Yours: files on ", crate::os::this_pc!(), " and your playlists"))]
            .into_iter()
            .filter(|(n, _, _)| *n == 0 || *n == src || hits(*n) > 0 || (*n == 3 && sc_waiting))
            .map(|(n, label, hint)| (n, if n == 3 && sc_waiting { format!("{label} \u{2026}") } else { label.to_owned() }, hint))
            .collect();
        let pills = |ui: &mut Ui, items: &[(u8, String, &str)], on: u8| -> Option<u8> {
            let mut picked = None;
            for (n, label, hint) in items {
                if chip_response(ui, label, *n == on).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(*hint).clicked() {
                    picked = Some(*n);
                }
            }
            picked
        };
        let (mut new_ty, mut new_src) = (None, None);
        if ui.available_width() >= 820.0 {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                new_ty = pills(ui, &kinds, ty);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let rev: Vec<(u8, String, &str)> = sources.iter().rev().cloned().collect();
                    new_src = pills(ui, &rev, src);
                    ui.label(RichText::new("Source").size(12.0).color(p.dim));
                });
            });
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                new_ty = pills(ui, &kinds, ty);
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.label(RichText::new("Source").size(12.0).color(p.dim));
                new_src = pills(ui, &sources, src);
            });
        }
        ui.add_space(12.0);
        // (A chip picked takes effect next frame: this one's songs were kept to the
        // source picked before, and are shown with it.)
        if let Some(n) = new_ty {
            act = Some(Act::SearchKind(n));
        }
        if let Some(n) = new_src {
            act = Some(Act::SearchSource(n));
        }
        let width = ui.available_width();
        let fit = (((width + CARD_GAP) / (SHELF_CARD_MIN + CARD_GAP)).floor() as usize).max(1);
        let card_w = ((width - (fit - 1) as f32 * CARD_GAP) / fit as f32).floor();
        match ty {
            0 => {
                // The top result, kept to the source picked.
                let hero = self.page.hero.clone().filter(|h| {
                    let place = match (&h.track, h.kind) {
                        (Some(t), _) => Place::of(&t.uri),
                        (None, _) => card_place(&h.card.id),
                    };
                    source_shows(src, place)
                });
                // The songs beside it, worked out again only when what they're made from changed.
                let library = songs_of(crate::SLOT_LIBRARY, src);
                let named = self.page.tiles.iter().find(|t| t.0 == Kind::Artist).map(|t| t.1.name.clone());
                let from = shown.iter().take(SEARCH_TOP_FROM).map(|&i| &self.page.tracks[i]);
                let key = crate::search::top_songs_key(self.visit, &q, src, named.as_deref(), from, &library);
                if self.search_top.0 != key {
                    let tracks: Vec<Track> = shown.iter().take(SEARCH_TOP_FROM).map(|&i| self.page.tracks[i].clone()).collect();
                    let top = crate::search::blend_top_songs(&q, &tracks, &library, named.as_deref(), SEARCH_TOP_SONGS);
                    self.search_top = (key, top);
                }
                let top = self.search_top.1.clone();
                if hero.is_none() && top.is_empty() && !self.loading && (1..=6).all(|n| cards_of(n, src).is_empty() && songs_of(n, src).is_empty()) {
                    search_empty_ui(ui, false);
                }
                let wide = width >= 720.0;
                let bare = hero.as_ref().is_some_and(|h| self.radio_bare(h.kind, &h.card));
                let hero_w = if wide { (width * 0.36).clamp(260.0, 380.0) } else { width };
                let column = |ui: &mut Ui, act: &mut Option<Act>| {
                    if top.is_empty() {
                        return;
                    }
                    ui.label(RichText::new("Songs").size(19.0).strong().family(theme::bold()));
                    ui.add_space(4.0);
                    if let Some(a) = top_song_rows(ui, &top, playing, &|u: &str| self.is_liked(u), &self.playlists) {
                        *act = Some(a);
                    }
                    ui.add_space(4.0);
                    if shown.len() > top.len() && ui.add(Label::new(RichText::new("See all songs \u{2192}").size(12.0).monospace().color(p.dim)).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        *act = Some(Act::SearchKind(1));
                    }
                };
                if wide {
                    ui.horizontal_top(|ui| {
                        if let Some(h) = &hero {
                            ui.allocate_ui_with_layout(vec2(hero_w, 0.0), Layout::top_down(Align::Min), |ui| {
                                // (Headed as the songs beside it are, so the two line up.)
                                ui.label(RichText::new("Top result").size(19.0).strong().family(theme::bold()));
                                ui.add_space(4.0);
                                if let Some(a) = hero_card(ui, h, hero_w, bare, &|u: &str| self.is_liked(u), &self.playlists) {
                                    act = Some(a);
                                }
                            });
                            ui.add_space(24.0);
                        }
                        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), Layout::top_down(Align::Min), |ui| column(ui, &mut act));
                    });
                } else {
                    if let Some(h) = &hero {
                        ui.label(RichText::new("Top result").size(19.0).strong().family(theme::bold()));
                        ui.add_space(4.0);
                        if let Some(a) = hero_card(ui, h, hero_w, bare, &|u: &str| self.is_liked(u), &self.playlists) {
                            act = Some(a);
                        }
                        ui.add_space(16.0);
                    }
                    column(ui, &mut act);
                }
                ui.add_space(24.0);
                // Then the shelves, in their order however they arrived: YouTube's and
                // SoundCloud's each their own, without the songs already beside the top
                // result (a shelf left with none isn't shown).
                for n in [crate::SLOT_ARTISTS, crate::SLOT_ALBUMS, crate::SLOT_YOUTUBE, crate::SLOT_SOUNDCLOUD, crate::SLOT_PLAYLISTS, crate::SLOT_LIBRARY] {
                    let Some(s) = slot(n) else { continue };
                    let (cards, mut songs) = (cards_of(n, src), songs_of(n, src));
                    let uploads = matches!(n, crate::SLOT_YOUTUBE | crate::SLOT_SOUNDCLOUD);
                    if uploads {
                        songs.retain(|t| !top.iter().any(|o| crate::search::one_song(o, t)));
                    }
                    if cards.is_empty() && songs.is_empty() {
                        continue;
                    }
                    // (Show all: the kind's tab; for YouTube's and SoundCloud's, every
                    // song kept to that source, whenever the search has more of them
                    // than the row shows.)
                    let (to, more) = match n {
                        crate::SLOT_ARTISTS => ((2, src), false),
                        crate::SLOT_ALBUMS => ((3, src), false),
                        crate::SLOT_PLAYLISTS => ((4, src), false),
                        crate::SLOT_LIBRARY => ((5, src), false),
                        crate::SLOT_YOUTUBE => ((1, 2), by_source[2] > songs.len().min(fit)),
                        _ => ((1, 3), by_source[3] > songs.len().min(fit)),
                    };
                    if shelf_heading(ui, &s.title, cards.len() + songs.len() > fit || more).1.is_some_and(|all| all.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()) {
                        act = Some(if uploads { Act::SearchView(to.0, to.1) } else { Act::SearchKind(to.0) });
                    }
                    ui.add_space(6.0);
                    if let Some(a) = self.shelf_cards(ui, &cards[..cards.len().min(fit)], card_w) {
                        act = Some(a);
                    }
                    if let Some(a) = song_tiles(ui, Surface::Search, &songs[..songs.len().min(fit)], card_w, true, &|u: &str| self.is_liked(u), &self.playlists) {
                        act = Some(a);
                    }
                    ui.add_space(24.0);
                }
            }
            1 => {
                if shown.is_empty() && !(self.loading && src == 3) {
                    search_empty_ui(ui, src == 3);
                }
            }
            2..=4 => {
                let n = match ty {
                    2 => crate::SLOT_ARTISTS,
                    3 => crate::SLOT_ALBUMS,
                    _ => crate::SLOT_PLAYLISTS,
                };
                let cards = cards_of(n, src);
                if cards.is_empty() {
                    search_empty_ui(ui, false);
                }
                if let Some(a) = self.shelf_cards(ui, &cards, card_w) {
                    act = Some(a);
                }
            }
            _ => {
                let (songs, lists) = (songs_of(crate::SLOT_LIBRARY, src), own_lists(src));
                if songs.is_empty() && lists.is_empty() {
                    ui.label(RichText::new("Nothing of yours matches this search.").size(13.0).color(p.dim));
                }
                if !lists.is_empty() {
                    ui.label(RichText::new("Your playlists").size(19.0).strong().family(theme::bold()));
                    ui.add_space(6.0);
                    if let Some(a) = self.shelf_cards(ui, &lists, card_w) {
                        act = Some(a);
                    }
                    ui.add_space(18.0);
                }
                if !songs.is_empty() {
                    ui.label(RichText::new("Songs").size(19.0).strong().family(theme::bold()));
                    ui.add_space(6.0);
                    if let Some(a) = song_tiles(ui, Surface::Search, &songs, card_w, true, &|u: &str| self.is_liked(u), &self.playlists) {
                        act = Some(a);
                    }
                }
            }
        }
        act
    }

    /// A search's cards, a row (or rows) of them: each opens its page, plays from its
    /// cover, and offers its radio on a right click as cards do everywhere.
    fn shelf_cards(&self, ui: &mut Ui, cards: &[(Kind, Card)], card_w: f32) -> Option<Act> {
        if cards.is_empty() {
            return None;
        }
        let mut act = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
            for (kind, c) in cards {
                let (clicked, resp, to_artist) = card(ui, c, *kind, card_w);
                match (clicked, to_artist) {
                    (_, Some(nav)) => act = Some(Act::Open(nav)),
                    (Some(true), _) => act = Some(Act::PlayCard(*kind, c.clone())),
                    (Some(false), _) => act = Some(Act::Open(nav_for(*kind, c))),
                    _ => {}
                }
                if resp.hovered() && matches!(kind, Kind::Album | Kind::Artist) && act.is_none() {
                    act = Some(Act::Warm(nav_for(*kind, c)));
                }
                let radio = crate::cards::menu(*kind, &crate::cards::Place { bare: self.radio_bare(*kind, c), ..Default::default() });
                // A song's card has the song's menu (a search's Videos and the like).
                if let Some(t) = crate::entity_menu::song_of_card(*kind, c) {
                    let liked = self.is_liked(&t.uri);
                    crate::entity_menu::context(&resp, |ui| entity_menu(ui, &Site::on(Surface::Search), EntityRef::Card(*kind, c), liked, &self.playlists, &mut act));
                } else if !radio.is_empty() {
                    crate::entity_menu::context(&resp, |ui| {
                        if let Some(a) = crate::cards::pick(ui, &radio) {
                            act = card_act(a, *kind, c);
                        }
                    });
                }
            }
        });
        ui.add_space(6.0);
        act
    }
}

/// The top result card's padding, picture, play button and height: the picture, then
/// the name, then a row with what it is, whose and where from beside the play button,
/// all inside the padding.
const HERO_PAD: f32 = 20.0;
const HERO_ART: f32 = 96.0;
const HERO_PLAY_D: f32 = 44.0;
const HERO_TITLE_H: f32 = 32.0;
const HERO_HEIGHT: f32 = 2.0 * HERO_PAD + HERO_ART + 14.0 + HERO_TITLE_H + 6.0 + HERO_PLAY_D;

/// Where each part of the top result card goes (see `hero_layout`).
#[derive(Clone, Copy, Debug)]
struct HeroLayout {
    art: Rect,
    title: Rect,
    meta: Rect,
    play: Rect,
}

/// The top result card's parts in `rect` (`HERO_HEIGHT` tall): the picture at the top
/// left, the name under it across the card, then the play button at the bottom right
/// with the row of what it is to its left, clear of it. Pure, so the tests hold every
/// part inside the card's padding at any width.
fn hero_layout(rect: Rect) -> HeroLayout {
    let inner = rect.shrink(HERO_PAD);
    let art = Rect::from_min_size(inner.min, vec2(HERO_ART, HERO_ART));
    let title = Rect::from_min_size(pos2(inner.left(), art.bottom() + 14.0), vec2(inner.width(), HERO_TITLE_H));
    let play = Rect::from_min_size(pos2(inner.right() - HERO_PLAY_D, title.bottom() + 6.0), vec2(HERO_PLAY_D, HERO_PLAY_D));
    let meta = Rect::from_min_max(pos2(inner.left(), play.center().y - 12.0), pos2((inner.right() - HERO_PLAY_D - 14.0).max(inner.left()), play.center().y + 12.0));
    HeroLayout { art, title, meta, play }
}

/// A search's top result, large: its picture, its name, a row with what it is, whose
/// and where it is from, and a round play button. A click on the button plays it; a
/// click anywhere else opens its page (a song plays). Right-click: its radio.
/// `bare`: the radio isn't offered for it (see `App::radio_bare`).
fn hero_card(ui: &mut Ui, h: &crate::Hero, width: f32, bare: bool, is_liked: &dyn Fn(&str) -> bool, playlists: &[Card]) -> Option<Act> {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(width, HERO_HEIGHT), Sense::click());
    let rect = snap(ui, rect);
    let l = hero_layout(rect);
    let hovered = resp.hovered();
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 10.0, if hovered { p.accent.gamma_multiply(0.14) } else { p.hover });
    // (Its edges in a colour that shows on the card in every theme: white alone
    // was nothing on Light's paper.)
    let edge = theme::card_edge();
    painter.rect_stroke(rect, 10.0, Stroke::new(1.0, if hovered { p.accent.gamma_multiply(0.42) } else { edge }), egui::StrokeKind::Inside);
    // The picture, ringed so a dark one doesn't melt into the card.
    let round = if h.kind == Kind::Artist { HERO_ART / 2.0 } else { 6.0 };
    match (&h.card.art, h.kind) {
        (None, Kind::Artist) => initial_disc(ui, l.art, &h.card.name),
        (_, kind) => card_cover(ui, l.art, &h.card, round, kind),
    }
    if hovered {
        painter.rect_filled(l.art, round, p.lift());
    }
    painter.rect_stroke(l.art, round, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    font_in(ui, l.title, &h.card.name, FontId::new(25.0, theme::bold()), p.text);
    // What it is (a pill), whose, and where from, left to right, kept clear of the button.
    let what = match h.kind {
        Kind::Artist => "Artist",
        Kind::Album => "Album",
        Kind::Playlist => "Playlist",
        _ => "Song",
    };
    let cy = l.meta.center().y;
    let g = painter.layout_no_wrap(what.to_owned(), FontId::proportional(11.5), p.text);
    let pill = Rect::from_min_size(pos2(l.meta.left(), cy - 10.0), vec2(g.size().x + 16.0, 20.0));
    if pill.right() <= l.meta.right() {
        painter.rect_filled(pill, 10.0, edge);
        painter.galley(pos2(pill.left() + 8.0, cy - g.size().y / 2.0), g, p.text);
    }
    let mut x = pill.right() + 8.0;
    let colour = theme::place_colour(&h.place);
    let place_w = if h.place.is_empty() { 0.0 } else { 11.0 + painter.layout_no_wrap(h.place.clone(), FontId::proportional(11.5), colour).size().x };
    let sub = h.card.sub.trim();
    if !(sub.is_empty() || sub == what || h.kind == Kind::Artist) {
        let line = format!("\u{b7} {sub}");
        let natural = painter.layout_no_wrap(line.clone(), FontId::proportional(12.5), p.dim).size().x;
        let room = (l.meta.right() - x - if place_w > 0.0 { place_w + 10.0 } else { 0.0 }).max(0.0);
        let w = natural.min(room);
        if w > 0.0 {
            text_in(ui, Rect::from_min_size(pos2(x, l.meta.top()), vec2(w, l.meta.height())), &line, 12.5, p.dim);
            x += w + 10.0;
        }
    }
    if place_w > 0.0 && x + 11.0 < l.meta.right() {
        painter.circle_filled(pos2(x + 2.5, cy), 2.5, colour);
        text_in(ui, Rect::from_min_max(pos2(x + 11.0, l.meta.top()), pos2(l.meta.right(), l.meta.bottom())), &h.place, 11.5, colour);
    }
    // The round play button, as on every card (see `card`), for what has songs to play.
    let playable = h.track.is_some() || (!matches!(h.kind, Kind::Liked | Kind::Radio) && !h.card.id.starts_with("crates:"));
    let offline = (h.kind == Kind::Radio || crate::dig::card_needs_net(&h.card.id)) && !crate::net::up();
    let mut act = None;
    if playable && !offline {
        let over = ui.rect_contains_pointer(l.play);
        let c0 = l.play.center();
        let r = HERO_PLAY_D / 2.0;
        // A soft halo of faint rings (egui has no blur): no hard dark crescent under it.
        let halo = c0 + vec2(0.0, 1.0);
        for (grow, alpha) in [(3.5, 14), (2.0, 24), (0.8, 34)] {
            painter.circle_filled(halo, r + grow, Color32::from_black_alpha(alpha));
        }
        let fill_r = if over { r } else { r - 1.0 };
        painter.circle_filled(c0, fill_r, if over { p.accent } else { p.accent.gamma_multiply(0.94) });
        painter.circle_stroke(c0, fill_r - 0.5, Stroke::new(1.0, Color32::from_white_alpha(if over { 48 } else { 28 })));
        // The triangle's weight sits left of its box's middle: nudged right to look centred.
        let c = c0 + vec2(1.5, 0.0);
        let tip = [c + vec2(-7.0, -9.5), c + vec2(-7.0, 9.5), c + vec2(9.5, 0.0)];
        painter.add(egui::Shape::convex_polygon(tip.to_vec(), p.on_accent(), Stroke::NONE));
        if over {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                act = Some(match &h.track {
                    Some(t) => Act::PlaySongs(vec![t.clone()], 0),
                    None => Act::PlayCard(h.kind, h.card.clone()),
                });
            }
        }
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if act.is_none() && resp.clicked() {
        act = Some(match &h.track {
            Some(t) => Act::PlaySongs(vec![t.clone()], 0),
            None => Act::Open(nav_for(h.kind, &h.card)),
        });
    }
    if act.is_none() && hovered && matches!(h.kind, Kind::Album | Kind::Artist) && h.track.is_none() {
        act = Some(Act::Warm(nav_for(h.kind, &h.card)));
    }
    // A song has its menu, as every song's row has it (see `top_song_rows` beside it).
    if let Some(t) = &h.track {
        if let Some(a) = chrome(ui, &Site::on(Surface::Search), t, is_liked(&t.uri), playlists, ("top-result", &t.uri), Chrome { on: Some(&resp), ..Default::default() }) {
            act = Some(a);
        }
    } else {
        let radio = crate::cards::menu(h.kind, &crate::cards::Place { bare, ..Default::default() });
        if !radio.is_empty() {
            crate::entity_menu::context(&resp, |ui| {
                if let Some(a) = crate::cards::pick(ui, &radio) {
                    act = card_act(a, h.kind, &h.card);
                }
            });
        }
    }
    act
}

/// A search's top result that is a song has the song's menu on a right-click, as the
/// rows beside it have (it had none: only an artist's, album's or playlist's card had
/// one, their radio).
#[cfg(test)]
#[test]
fn a_top_result_that_is_a_song_has_the_songs_menu() {
    let song = Track { uri: "spotify:track:x".into(), name: "Passionfruit".into(), artists: "Drake".into(), ..Default::default() };
    let right_clicked = |h: &crate::Hero| {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let mut top = pos2(0.0, 0.0);
        for frame in 0..5 {
            // (On the card's title, clear of its play button.)
            let at = top + vec2(40.0, 30.0);
            let events = match frame {
                1 => vec![egui::Event::PointerMoved(at)],
                2 | 3 => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: frame == 2, modifiers: Default::default() }],
                _ => vec![],
            };
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))), time: Some(frame as f64 * 0.05), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                top = ui.cursor().min;
                assert!(hero_card(ui, h, 380.0, true, &|_| false, &[]).is_none(), "a right-click plays nothing");
            });
            out.textures_delta.clear();
        }
        egui::Popup::is_any_open(&ctx)
    };
    let card = Card { id: "x".into(), name: "Passionfruit".into(), ..Default::default() };
    assert!(right_clicked(&crate::Hero { kind: Kind::YtVideo, card: card.clone(), track: Some(song), place: "Spotify".into() }), "the song's menu opens");
    // (A card with no menu of its own, a list no radio starts from, still has none.)
    assert!(!right_clicked(&crate::Hero { kind: Kind::Playlist, card, track: None, place: String::new() }));
}

/// The few songs beside a search's top result: each with its cover, title, artist,
/// where it is from and its length. A click plays that song alone, as a search's songs
/// play (what comes next is songs like it). The heart and a right-click's menu as every
/// song row has them (see `song_row`).
fn top_song_rows(ui: &mut Ui, songs: &[Track], playing: Option<&str>, is_liked: &dyn Fn(&str) -> bool, playlists: &[Card]) -> Option<Act> {
    let p = pal();
    const H: f32 = 48.0;
    let mut act = None;
    let width = ui.available_width();
    for (i, t) in songs.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(width, H), Sense::click());
        let rect = snap(ui, rect);
        if !ui.is_rect_visible(rect) {
            continue;
        }
        // (Pointed at, the heart over the row takes the hover from it: still the row's.)
        let hot = ui.rect_contains_pointer(rect) || resp.context_menu_opened() || crate::songs::more_open(ui, ("top-song", &t.uri));
        if hot {
            ui.painter().rect_filled(rect, 4.0, p.hover);
        }
        let art = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(H - 8.0, H - 8.0));
        cover(ui, art, t.art.as_deref(), 3.0, &t.name, Kind::Album);
        let (place, colour) = source_of(t);
        let place = if place == "Release" { "Catalogue" } else { place };
        // The ⋯ at the row's end, as every song's row has it (see `track_rows`), there
        // while the row is pointed at; the rest sits left of its room.
        let l = top_song_spots(rect);
        // (Room for the heart left of where it is from, kept whether shown or not.)
        let right = l.text_right;
        let left = art.right() + 10.0;
        let current = playing == Some(t.uri.as_str());
        let mid = rect.center().y;
        text_in(ui, Rect::from_min_max(pos2(left, rect.top() + 6.0), pos2((rect.right() - right).max(left), mid + 1.0)), &t.name, 14.0, if current { p.accent } else { p.text });
        // The artists are links to their pages, as in any list of songs. (Its own run
        // of row numbers, apart from a list's on the same page.)
        if let Some(nav) = credit_links(ui, Rect::from_min_max(pos2(left, mid + 1.0), pos2((rect.right() - right).max(left), rect.bottom() - 4.0)), t, 12.0, usize::MAX / 2 + i) {
            act = Some(Act::Open(nav));
        }
        ui.painter().text(pos2(l.place_right, mid), Align2::RIGHT_CENTER, place, FontId::proportional(11.0), colour);
        if t.duration_ms > 0 {
            let secs = t.duration_ms / 1000;
            ui.painter().text(pos2(l.time_right, mid), Align2::RIGHT_CENTER, format!("{}:{:02}", secs / 60, secs % 60), FontId::monospace(11.0), p.dim);
        }
        let liked = is_liked(&t.uri);
        let heart = l.heart;
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        // Its heart, its ⋯ and its menu (see `song_chrome`); a click anywhere else on
        // the row plays it.
        match chrome(ui, &Site::on(Surface::Search), t, liked, playlists, ("top-song", &t.uri), Chrome { on: Some(&resp), heart: Some(heart), more: Some(l.more), hot: Some(hot), ..Default::default() }) {
            Some(a) => act = Some(a),
            None if resp.clicked() => act = Some(Act::PlaySongs(vec![t.clone()], 0)),
            None => {}
        }
    }
    act
}

/// Whether a row of the library's artists is one followed in noobify only: followed
/// here, and none of the artist's accounts (`pages`, the row's own among them: see
/// `kinship::pages_of`) is one Spotify lists. An artist of several accounts is one
/// row, and taking it out stops every follow of theirs: with a Spotify account among
/// them that one is hidden, so the row has Spotify's wording, whichever account's
/// card it shows.
fn followed_here_only(follows_here: bool, pages: &[String], spotify: &[Card]) -> bool {
    follows_here && !crate::kinship::followed(pages, spotify)
}

#[cfg(test)]
#[test]
fn an_artist_with_an_account_spotify_lists_is_not_followed_here_only() {
    let card = |id: &str| Card { id: id.into(), ..Default::default() };
    let spotify = [card("3TVXtAsR1Inumwj472S9r4")];
    let channel = "https://www.youtube.com/@drake".to_owned();
    // A channel followed here, nobody Spotify lists: here only.
    assert!(followed_here_only(true, std::slice::from_ref(&channel), &spotify));
    // The same row once the channel is known as an account of an artist Spotify
    // lists: not here only (it had the local wording, by the row's own id alone).
    assert!(!followed_here_only(true, &[channel.clone(), "3TVXtAsR1Inumwj472S9r4".to_owned()], &spotify));
    // Spotify's own, and one not followed here at all.
    assert!(!followed_here_only(true, &["3TVXtAsR1Inumwj472S9r4".to_owned()], &spotify));
    assert!(!followed_here_only(false, std::slice::from_ref(&channel), &spotify));
    // (An artist's accounts always include the one asked by.)
    assert!(crate::kinship::pages_of(&channel).contains(&channel));
}

/// What a library tab says when pointed at: how many it lists, "1 playlist" for one
/// (it said "1 playlists").
fn tab_count(n: usize, label: &str) -> String {
    let what = label.to_lowercase();
    format!("{n} {}", if n == 1 { what.strip_suffix('s').unwrap_or(&what) } else { &what })
}

#[cfg(test)]
#[test]
fn a_library_tab_counts_one_in_the_singular() {
    assert_eq!([tab_count(1, "Playlists"), tab_count(1, "Albums"), tab_count(1, "Artists")], ["1 playlist", "1 album", "1 artist"]);
    assert_eq!([tab_count(0, "Playlists"), tab_count(2, "Albums"), tab_count(31, "Artists")], ["0 playlists", "2 albums", "31 artists"]);
    let src = include_str!("views.rs");
    assert!(src[..src.find("#[cfg(test)]").unwrap()].contains("Some(n) => tab.on_hover_text(tab_count(n, label)),"));
}

/// Whether the page is a search on its All tab (the first), which shows the best of
/// each kind and no list of songs: Download and the sort ("Custom order") are left
/// out of its row of buttons, as they have nothing there to act on.
fn search_all_tab(searching: bool, tab: u8) -> bool {
    searching && tab == 0
}

#[cfg(test)]
#[test]
fn a_searchs_all_tab_has_no_download_and_no_sort() {
    assert!(search_all_tab(true, 0));
    // Its Songs tab lists them, and any other page is not a search.
    assert!(!search_all_tab(true, 1) && !search_all_tab(false, 0) && !search_all_tab(false, 1));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    assert!(code.contains("let search_all = search_all_tab(searching, self.search_tab.1);"));
    assert!(code.contains("if has_songs && !search_all && self.download_button(ui) {"));
    assert!(code.contains("let sorts = n > 1 && !search_all && room >= sort_w;"));
    // (The sort and the filter's chips are drawn only under `sorts`.)
    let tools = &code[code.find("let sorts = n > 1 && !search_all && room >= sort_w;").unwrap()..];
    assert!(tools.find("if sorts {").unwrap() < tools.find("sort_control(ui, &view, words)").unwrap());
}

/// Where a top song's row has what is at its right end: the heart, where the song is
/// from and its length (each written up to its right edge), then the ⋯; and how much
/// of the row's right the title and the artists keep clear of.
struct TopSongSpots {
    text_right: f32,
    heart: Rect,
    place_right: f32,
    time_right: f32,
    more: Rect,
}

/// The ⋯'s room at the end of a top song's row.
const TOP_SONG_MORE: f32 = 26.0;

fn top_song_spots(row: Rect) -> TopSongSpots {
    let (end, mid) = (row.right() - TOP_SONG_MORE, row.center().y);
    TopSongSpots {
        text_right: 160.0 + TOP_SONG_MORE,
        heart: Rect::from_center_size(pos2(end - 144.0, mid), vec2(26.0, 26.0)),
        place_right: end - 56.0,
        time_right: end - 6.0,
        more: Rect::from_center_size(pos2(row.right() - 15.0, mid), vec2(26.0, 26.0)),
    }
}

/// The room the heart and the ⋯ take at the right end of the queue's Now playing row,
/// and where they are: the ⋯ last, the heart before it, as on the rows under it.
const NOW_ROW_BUTTONS: f32 = 60.0;

fn now_row_spots(row: Rect) -> [Rect; 2] {
    [0.0, 1.0].map(|i| Rect::from_center_size(pos2(row.right() - 17.0 - 26.0 * i, row.center().y), vec2(26.0, 26.0)))
}

/// A top song's row has the ⋯ of every song's row at its end while pointed at (it had
/// the menu on a right-click only), and nothing at its right end lies on anything
/// else. So with the queue's Now playing row, which had neither heart nor ⋯.
#[cfg(test)]
#[test]
fn a_top_songs_row_and_the_queues_now_playing_row_have_their_buttons() {
    for width in [300.0, 420.0, 800.0] {
        let row = Rect::from_min_size(pos2(20.0, 100.0), vec2(width, 48.0));
        let l = top_song_spots(row);
        // Left to right: the words, the heart, where it is from, its length, the ⋯.
        assert!(row.right() - l.text_right <= l.heart.left() + 1.0, "{width}");
        assert!(l.heart.right() < l.place_right && l.place_right < l.time_right, "{width}");
        // (A length is some 30 wide, written up to its right edge.)
        assert!(l.time_right <= l.more.left() + 4.0 && l.more.right() <= row.right(), "{width}");
        assert!(!l.heart.intersects(l.more) && row.contains_rect(l.more) && row.contains_rect(l.heart));
        let now = Rect::from_min_size(pos2(20.0, 100.0), vec2(width, 60.0));
        let [more, heart] = now_row_spots(now);
        assert!(now.contains_rect(more) && now.contains_rect(heart) && !more.intersects(heart.shrink(0.5)));
        assert!(heart.left() >= now.right() - NOW_ROW_BUTTONS, "the title ends short of the heart");
    }
    // The ⋯ shows on a row pointed at, and its menu is the song's.
    let song = Track { uri: "spotify:track:x".into(), name: "Passionfruit".into(), artists: "Drake".into(), ..Default::default() };
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let (mut top, mut did) = (pos2(0.0, 0.0), None);
    for frame in 0..6 {
        let row = Rect::from_min_size(top, vec2(800.0, 48.0));
        let at = top_song_spots(row).more.center();
        let events = match frame {
            1 | 2 => vec![egui::Event::PointerMoved(at)],
            3 | 4 => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: frame == 3, modifiers: Default::default() }],
            _ => vec![],
        };
        let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 600.0))), time: Some(frame as f64 * 0.05), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            top = ui.cursor().min;
            did = top_song_rows(ui, std::slice::from_ref(&song), None, &|_| false, &[]).or(did.take());
        });
        out.textures_delta.clear();
    }
    assert!(did.is_none(), "a click on the ⋯ doesn't play the song");
    assert!(egui::Popup::is_any_open(&ctx), "it opens the song's menu");
    // The queue's row: its heart, its ⋯, and a click that opens the song's page.
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let now = &code[code.find("ui.label(RichText::new(\"Now playing\").strong().family(theme::bold()));").unwrap()..];
    let now = &now[..now.find("// A video with chapters lists them here").unwrap()];
    for part in ["let [more, heart] = now_row_spots(row);", "chrome(ui, &Site::on(Surface::Queue), &cur, liked, &self.playlists, \"queue-now\", Chrome { on: Some(&row_resp), heart: Some(heart), more: Some(more), hot: Some(hot), ..Default::default() })", "self.open(&ui.ctx().clone(), Nav::NowPlaying);"] {
        assert!(now.contains(part), "{part}");
    }
}

/// In a search's top songs the artist's name is a link to their page, where it was
/// plain text and a click on it played the song; the rest of the row still plays it.
#[cfg(test)]
#[test]
fn a_top_songs_artist_is_a_link_and_the_rest_of_its_row_plays_it() {
    let song = Track { uri: "spotify:track:x".into(), name: "Passionfruit".into(), artists: "Drake".into(), artist_id: "3TVXtAsR1Inumwj472S9r4".into(), credits: vec![("Drake".into(), "3TVXtAsR1Inumwj472S9r4".into())], ..Default::default() };
    let clicked = |dx: f32, dy: f32| {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let (mut top, mut did) = (pos2(0.0, 0.0), None);
        for frame in 0..5 {
            let at = top + vec2(dx, dy);
            let events = match frame {
                1 => vec![egui::Event::PointerMoved(at)],
                2 | 3 => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: frame == 2, modifiers: Default::default() }],
                _ => vec![],
            };
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 400.0))), time: Some(frame as f64 * 0.05), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                top = ui.cursor().min;
                did = top_song_rows(ui, std::slice::from_ref(&song), None, &|_| false, &[]).or(did.take());
            });
            out.textures_delta.clear();
        }
        did
    };
    // On the artist's name (the lower line, just right of the cover): their page.
    assert!(matches!(clicked(60.0, 34.0), Some(Act::Open(Nav::Artist(c))) if c.id == "3TVXtAsR1Inumwj472S9r4"));
    // On the title, or past the name's end: the song plays, as before.
    assert!(matches!(clicked(60.0, 14.0), Some(Act::PlaySongs(songs, 0)) if songs.len() == 1));
    assert!(matches!(clicked(400.0, 34.0), Some(Act::PlaySongs(..))));
}

/// Songs as cards, a row (or rows) of them, each saying where it is from. A click plays
/// it: alone (`single`, a search's: what comes next is songs like it), else the row from it.
/// A right-click opens the song's menu, as on its row.
fn song_tiles(ui: &mut Ui, surface: Surface, songs: &[Track], card_w: f32, single: bool, is_liked: &dyn Fn(&str) -> bool, playlists: &[Card]) -> Option<Act> {
    if songs.is_empty() {
        return None;
    }
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(CARD_GAP, CARD_GAP);
        for (i, t) in songs.iter().enumerate() {
            let place = match source_name(t) {
                "Release" => "Catalogue",
                other => other,
            };
            let c = Card { id: t.uri.clone(), name: t.name.clone(), sub: if t.artists.is_empty() { place.to_owned() } else { format!("{} \u{b7} {place}", t.artists) }, art: t.art.clone(), ..Default::default() };
            let (clicked, resp, to_artist) = card(ui, &c, Kind::YtVideo, card_w);
            match (clicked, to_artist) {
                (_, Some(nav)) => act = Some(Act::Open(nav)),
                (Some(_), _) => act = Some(if single { Act::PlaySongs(vec![t.clone()], 0) } else { Act::PlaySongs(songs.to_vec(), i) }),
                _ => {}
            }
            let liked = is_liked(&t.uri);
            if let Some(a) = chrome(ui, &Site::on(surface), t, liked, playlists, ("tile", i), Chrome { on: Some(&resp), ..Default::default() }) {
                act = Some(a);
            }
        }
    });
    ui.add_space(6.0);
    act
}

/// The gap kept between a shelf's title and its "Show all".
const SHELF_TITLE_GAP: f32 = 12.0;

/// How wide a shelf's title may be written in a row `width` wide: all of the row, less
/// its "Show all" (`link` wide, when it has one) and the gap before it.
fn shelf_title_room(width: f32, link: Option<f32>) -> f32 {
    (width - link.map_or(0.0, |link| link + SHELF_TITLE_GAP)).max(0.0)
}

/// A shelf's heading: its title, and "Show all" at the row's right end when there is
/// `more`. A title longer than the room left of the link ends in "…" (all of it is
/// said when pointed at): written out whole, Home's "Popular this month around what
/// you play" ran under "Show all" in a narrow pane and made the page wider than it.
/// Gives the title's response and the link's.
fn shelf_heading(ui: &mut Ui, title: &str, more: bool) -> (egui::Response, Option<egui::Response>) {
    let p = pal();
    let link = more.then(|| ui.painter().layout_no_wrap("Show all".to_owned(), FontId::monospace(12.0), p.dim).size().x);
    let room = shelf_title_room(ui.available_width(), link);
    ui.horizontal(|ui| {
        let title = ui
            .scope(|ui| {
                ui.set_max_width(room);
                ui.add(Label::new(RichText::new(title).size(19.0).strong().family(theme::bold())).truncate())
            })
            .inner;
        let all = more.then(|| ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.add(Label::new(RichText::new("Show all").size(12.0).monospace().color(p.dim)).sense(Sense::click()))).inner);
        (title, all)
    })
    .inner
}

/// A shelf's title and its "Show all" each keep their own room, however long the
/// title and however narrow the pane; a title that fits is written whole, as before.
#[cfg(test)]
#[test]
fn a_shelfs_long_title_is_cut_short_of_show_all() {
    assert_eq!(shelf_title_room(400.0, None), 400.0);
    assert_eq!(shelf_title_room(400.0, Some(58.0)), 400.0 - 58.0 - SHELF_TITLE_GAP);
    assert_eq!(shelf_title_room(40.0, Some(58.0)), 0.0);
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    const LONG: &str = "Popular this month around what you play";
    let lay = |title: &str, width: f32, more: bool| {
        let mut seen = None;
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            ui.scope(|ui| {
                ui.set_max_width(width);
                let row = ui.max_rect();
                let (title, all) = shelf_heading(ui, title, more);
                seen = Some((row, title.rect, all.map(|a| a.rect), ui.min_rect()));
            });
        });
        out.textures_delta.clear();
        seen.unwrap()
    };
    // The pane of a 1024 by 680 window with the library and the queue open is about 400.
    let whole = lay(LONG, 2000.0, true).1.width();
    assert!(whole > 400.0, "{whole}: the title is wider than a narrow pane");
    for width in [400.0f32, 250.0] {
        let (row, title, all, used) = lay(LONG, width, true);
        let all = all.expect("Show all is there");
        assert!(title.right() + SHELF_TITLE_GAP <= all.left() + 0.5, "{width}: {title:?} under {all:?}");
        assert!((all.right() - row.right()).abs() < 0.5 && used.right() <= row.right() + 0.5, "{width}: the row keeps to the pane, {used:?} in {row:?}");
        assert!(title.width() > width / 2.0, "{width}: as much of the title as there is room for");
    }
    // With nothing more to show, the title has the whole row, and still keeps to it.
    let (row, title, all, used) = lay(LONG, 400.0, false);
    assert!(all.is_none() && title.right() <= row.right() + 0.5 && used.right() <= row.right() + 0.5, "{title:?} and {used:?} in {row:?}");
    assert!(title.width() > 300.0, "{title:?}");
    // A title that fits is whole, where it always was.
    let (row, title, all, _) = lay("Recently played", 400.0, true);
    assert!((title.width() - lay("Recently played", 2000.0, true).1.width()).abs() < 0.5 && title.left() == row.left() && all.is_some());
}

/// A row of songs (`Section::tracks`) less those the listener turned down (`passed`, see
/// `dig::passed_over`).
fn without_passed(s: &crate::Section, passed: &[(u8, String, String)]) -> crate::Section {
    crate::Section { tracks: s.tracks.iter().filter(|t| !crate::dig::passed_over(passed, t)).cloned().collect(), ..s.clone() }
}

/// A row of songs on Home (`Section::tracks`), one line of tiles; "On repeat" (`pills`)
/// with its stretches to pick from and where its songs are from under its title.
fn song_shelf(ui: &mut Ui, surface: Surface, s: &crate::Section, single: bool, pills: bool, is_liked: &dyn Fn(&str) -> bool, playlists: &[Card]) -> Option<Act> {
    let p = pal();
    let mut act = None;
    ui.horizontal(|ui| {
        ui.label(RichText::new(&s.title).size(19.0).strong().family(theme::bold()));
        if pills {
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            let now = crate::repeat_window();
            for w in crate::stats::Window::ALL {
                let hint = match w {
                    crate::stats::Window::Weeks4 => "The last four weeks",
                    crate::stats::Window::Months6 => "The last six months (the default)",
                    crate::stats::Window::All => "Everything played",
                };
                if chip_response(ui, w.label(), w == now).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked() && w != now {
                    act = Some(Act::Repeat(w));
                }
            }
        }
    });
    if !s.note.is_empty() {
        ui.label(RichText::new(&s.note).size(12.0).color(p.dim));
    }
    ui.add_space(6.0);
    if s.tracks.is_empty() {
        ui.label(RichText::new("Nothing played over this stretch yet.").size(13.0).color(p.dim));
        ui.add_space(24.0);
        return act;
    }
    let width = ui.available_width();
    let fit = (((width + CARD_GAP) / (CARD_MIN + CARD_GAP)).floor() as usize).max(1);
    let card_w = ((width - (fit - 1) as f32 * CARD_GAP) / fit as f32).floor();
    if let Some(a) = song_tiles(ui, surface, &s.tracks[..s.tracks.len().min(fit)], card_w, single, is_liked, playlists) {
        act = Some(a);
    }
    ui.add_space(18.0);
    act
}

/// Whether what a card stands for is played from the card itself (its cover's play
/// button, a quick tile's): anything with songs behind it. Not Liked Songs or a radio,
/// which are opened; nor the crates' own card.
fn plays_from_card(kind: Kind, c: &Card) -> bool {
    !matches!(kind, Kind::Liked | Kind::Radio) && !c.id.starts_with("crates:")
}

/// The round play button on a card's cover and a quick tile, `r` across its half: the
/// accent (lit while the pointer is `over` it) over a soft shadow, its triangle in
/// the theme's ink for the accent.
fn round_play(ui: &Ui, c0: egui::Pos2, r: f32, over: bool) {
    let (p, k) = (pal(), r / 18.0);
    ui.painter().circle_filled(c0 + vec2(0.0, 1.5), r + 1.0, Color32::from_black_alpha(90));
    ui.painter().circle_filled(c0, if over { r + 1.0 } else { r }, if over { p.accent } else { p.accent.gamma_multiply(0.92) });
    let tip = [c0 + vec2(-5.0, -8.0) * k, c0 + vec2(-5.0, 8.0) * k, c0 + vec2(8.5, 0.0) * k];
    ui.painter().add(egui::Shape::convex_polygon(tip.to_vec(), p.on_accent(), egui::Stroke::NONE));
}

/// Where a quick tile's play button is, there while the pointer is on the tile: at
/// its right end, in the middle of its height.
fn tile_play(tile: Rect) -> Rect {
    Rect::from_center_size(pos2(tile.right() - 28.0, tile.center().y), vec2(36.0, 36.0))
}

/// The grid of wide shortcut tiles at the top of Home. Gives what was done with one:
/// opened by a click, played by its play button (there while it is pointed at, as on
/// a card's cover), or a line of its menu on a right-click, the card's own (see
/// `cards::menu`; `bare`: known to hold nothing, see `App::radio_bare`).
/// `told`: each says what it is and whose ("Album · Drake"), as a search's top result.
fn quick_tiles(ui: &mut Ui, tiles: &[(Kind, Card)], told: bool, bare: &dyn Fn(Kind, &Card) -> bool) -> Option<Act> {
    let h: f32 = if told { 72.0 } else { 58.0 };
    const GAP: f32 = 10.0;
    let p = pal();
    let width = ui.available_width();
    // (A top result is wider: its name and whose it is fit.)
    // (Home's grid: three across, two on a narrow window, so its six are 2 by 3 or 3 by 2.)
    let cols = if told { (((width + GAP) / 380.0).floor() as usize).clamp(1, 4) } else if width < 640.0 { 2 } else { 3 };
    let tile_w = (width - (cols - 1) as f32 * GAP) / cols as f32;
    let rows = tiles.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(vec2(width, rows as f32 * (h + GAP) - GAP), Sense::hover());
    let mut picked = None;
    for (i, (kind, c)) in tiles.iter().enumerate() {
        let min = area.min + vec2((i % cols) as f32 * (tile_w + GAP), (i / cols) as f32 * (h + GAP));
        let rect = snap(ui, Rect::from_min_size(min, vec2(tile_w, h)));
        let resp = ui.interact(rect, ui.scope_id().with(("quick", i)), Sense::click());
        let fill = if resp.hovered() { p.accent.gamma_multiply(0.3) } else { p.hover };
        ui.painter().rect_filled(rect, 5.0, fill);
        ui.painter().rect_stroke(rect, 5.0, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        let art = Rect::from_min_size(rect.min, vec2(h, h));
        let corners = egui::CornerRadius { nw: 5, sw: 5, ne: 0, se: 0 };
        match (&c.art, kind) {
            // An artist (a search's top card): their picture round, as artists' are,
            // else their initial on a disc of their name's colour.
            (Some(url), Kind::Artist) => cover(ui, art.shrink(7.0), Some(url), (h - 14.0) / 2.0, &c.name, *kind),
            (None, Kind::Artist) => initial_disc(ui, art.shrink(7.0), &c.name),
            (_, _) if c.id.starts_with("crate:") => card_cover(ui, art, c, 5.0, *kind),
            (Some(url), _) => art_image(ui, url, art).corner_radius(corners).paint_at(ui, art),
            (None, _) => cover(ui, art, None, 5.0, &c.name, *kind),
        }
        // Its play button takes the end of the tile while the pointer is on it.
        let plays = plays_from_card(*kind, c) && (ui.rect_contains_pointer(rect) || resp.is_pointer_button_down_on());
        let button = tile_play(rect);
        let text = Rect::from_min_max(pos2(art.right() + 12.0, rect.top()), pos2(if plays { button.left() - 6.0 } else { rect.right() - 10.0 }, rect.bottom()));
        if told {
            let what = match kind {
                Kind::Album => "Album",
                Kind::Artist => "Artist",
                Kind::Playlist => "Playlist",
                _ => "",
            };
            let line = if c.sub.is_empty() { what.to_owned() } else { format!("{what} \u{b7} {}", c.sub) };
            let mid = text.center().y;
            text_in(ui, Rect::from_min_max(text.min, pos2(text.right(), mid + 1.0)), &c.name, 15.0, p.text);
            text_in(ui, Rect::from_min_max(pos2(text.left(), mid + 1.0), pos2(text.right(), mid + 20.0)), &line, 12.0, p.dim);
        } else {
            text_in(ui, text, &c.name, 14.0, p.text);
        }
        if matches!(kind, Kind::Liked | Kind::Playlist) {
            drop_target(ui, rect, c);
        }
        let over = plays && ui.rect_contains_pointer(button);
        if plays {
            round_play(ui, button.center(), 16.0, over);
        }
        // Its menu is its card's, wherever else the card is (see `card_act`).
        let lines = crate::cards::menu(*kind, &crate::cards::Place { bare: bare(*kind, c), ..Default::default() });
        if !lines.is_empty() {
            crate::entity_menu::context(&resp, |ui| {
                if let Some(a) = crate::cards::pick(ui, &lines) {
                    picked = card_act(a, *kind, c);
                }
            });
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            picked = Some(tile_click(over, *kind, c));
        }
    }
    picked
}

/// What a click on a quick tile does: plays it, on its play button (`on_play`), else
/// opens it.
fn tile_click(on_play: bool, kind: Kind, c: &Card) -> Act {
    if on_play { Act::PlayCard(kind, c.clone()) } else { Act::Open(nav_for(kind, c)) }
}

/// Someone without a picture: the first letter of their name on a disc of a colour of
/// its own (as a party's people without one are shown, see `recap`).
fn initial_disc(ui: &Ui, rect: Rect, name: &str) {
    let p = pal();
    let fill = theme::tint(name);
    let fill = if p.light() { fill.lerp_to_gamma(Color32::from_gray(90), 0.25) } else { fill.lerp_to_gamma(Color32::WHITE, 0.22) };
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, fill);
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    let ink = theme::on_fill(fill);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(rect.width() * 0.46, theme::bold()), ink);
}

/// Where the lists files can be dropped on are this frame: a list's row in the library,
/// its tile on Home, its open page (see `file_drop`, which takes them each frame).
const DROP_TARGETS: &str = "drop-lists";

/// Notes that files let go over `rect` would be dropped on `list` (whether they go into
/// it is `library::drop_into`'s to say).
fn drop_target(ui: &Ui, rect: Rect, list: &Card) {
    let rect = rect.intersect(ui.clip_rect());
    if rect.is_positive() {
        ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(Rect, Card)>>(egui::Id::unique(DROP_TARGETS)).push((rect, list.clone())));
    }
}

/// Paints a thin seek/volume bar in `rect`. Returns the fraction under the pointer
/// while it is pressed.
/// `marks`: where along it notches are cut (a video's chapters), as fractions. They are
/// drawn under the grab handle, which is always on top.
fn paint_bar(ui: &Ui, rect: Rect, resp: &egui::Response, frac: f32, color: Color32, marks: &[f32]) -> Option<f32> {
    let p = pal();
    let hot = resp.hovered() || resp.dragged();
    let track = snap(ui, Rect::from_center_size(rect.center(), vec2(rect.width(), if hot { 6.0 } else { 4.0 })));
    let mut filled = track;
    filled.set_right(track.left() + track.width() * frac.clamp(0.0, 1.0));
    ui.painter().rect_filled(track, 2.0, p.text.gamma_multiply(if p.light() { 0.24 } else { 0.16 }));
    // Quiet until hovered, then the accent colour and a grab handle.
    ui.painter().rect_filled(filled, 2.0, if hot { color } else { color.gamma_multiply(0.85) });
    for m in marks {
        let x = track.left() + track.width() * m.clamp(0.0, 1.0);
        ui.painter().rect_filled(Rect::from_center_size(pos2(x.round(), track.center().y), vec2(2.0, 8.0)), 0.0, p.bg);
    }
    if hot {
        ui.painter().circle_filled(pos2(filled.right(), track.center().y), 5.5, p.text);
    }
    resp.interact_pointer_pos().map(|at| ((at.x - track.left()) / track.width()).clamp(0.0, 1.0))
}

/// Whether the `Popup::menu` opened from `resp` (by its default id) is open now: its
/// button stays lit and keeps its tooltip back meanwhile.
fn popup_open_for(resp: &egui::Response) -> bool {
    egui::Popup::is_id_open(&resp.ctx, egui::Popup::default_response_id(resp))
}

fn paint_ctl(ui: &Ui, rect: Rect, resp: &egui::Response, icon: &str, size: f32, color: Color32) {
    let p = pal();
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || popup_open_for(resp), 0.12);
    if lit > 0.0 {
        ui.painter().rect_filled(rect.shrink(1.0), 5.0, p.hover.gamma_multiply(lit));
    }
    let size = size * (1.0 - 0.1 * pressed(ui, resp));
    let color = if color == p.dim { p.dim.lerp_to_gamma(p.text, lit) } else { color };
    icon_at(ui, rect.center(), icon, size, color);
}

/// Draws an icon with its ink (not its line box) centred on `center`. Icon fonts
/// give every glyph different margins, so centring the line box leaves many of them
/// visibly off to one side.
pub(crate) fn icon_at(ui: &Ui, center: egui::Pos2, icon: &str, size: f32, color: Color32) {
    if icon == "+" {
        return plus_at(ui, center, size, color);
    }
    let galley = ui.painter().layout_no_wrap(icon.to_owned(), FontId::proportional(size), color);
    let ink = galley.mesh_bounds;
    let at = if ink.is_finite() && ink.width() > 0.0 { center - ink.center().to_vec2() } else { center - galley.size() / 2.0 };
    let px = ui.pixels_per_point();
    ui.painter().galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), galley, color);
}

/// Whatever the pointer is on that takes a click shows the pointing hand, so it is
/// plain it can be clicked: every card, cover, row and link, drawn by egui or here.
/// Not what is dragged (the title bar, the seek and volume bars), nor where something
/// has set a cursor of its own (text being typed, a resize edge).
fn point_at_clickable(ctx: &egui::Context) {
    if ctx.output(|o| o.cursor_icon) != egui::CursorIcon::Default {
        return;
    }
    let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.hovered.iter().copied().collect());
    let clickable = hovered.into_iter().filter_map(|id| ctx.read_response(id)).any(|r| r.enabled() && r.sense.senses_click() && !r.sense.senses_drag());
    if clickable {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

#[cfg(test)]
#[test]
fn clickable_things_show_the_pointing_hand() {
    // A clickable square, a plain one and a dragged one; the pointer on each in turn.
    let cursor_over = |at: egui::Pos2| {
        let ctx = egui::Context::default();
        let mut cursor = egui::CursorIcon::Default;
        for _ in 0..3 {
            let input = egui::RawInput { events: vec![egui::Event::PointerMoved(at)], screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 100.0))), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                ui.interact(Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 50.0)), egui::Id::NULL.with("click"), Sense::click());
                ui.interact(Rect::from_min_size(pos2(100.0, 0.0), vec2(50.0, 50.0)), egui::Id::NULL.with("plain"), Sense::hover());
                ui.interact(Rect::from_min_size(pos2(200.0, 0.0), vec2(50.0, 50.0)), egui::Id::NULL.with("drag"), Sense::click_and_drag());
                point_at_clickable(ui.ctx());
            });
            cursor = out.platform_output.cursor_icon;
            // (No painter here to take the font pictures: let go of them on purpose.)
            out.textures_delta.clear();
        }
        cursor
    };
    assert_eq!(cursor_over(pos2(25.0, 25.0)), egui::CursorIcon::PointingHand);
    assert_eq!(cursor_over(pos2(125.0, 25.0)), egui::CursorIcon::Default);
    assert_eq!(cursor_over(pos2(225.0, 25.0)), egui::CursorIcon::Default);
    assert_eq!(cursor_over(pos2(325.0, 25.0)), egui::CursorIcon::Default);
}

#[cfg(test)]
#[test]
fn a_cut_titles_menu_and_full_name_both_fit_at_the_bottom() {
    // A cut-off title at the foot of the window, as the player bar's: hovered long enough
    // for its full name, then right-clicked for its menu, with the pointer still on it.
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
    let title = Rect::from_min_size(pos2(40.0, 270.0), vec2(120.0, 18.0));
    let at = title.center();
    let (mut menu, mut id) = (None, egui::Id::NULL);
    for frame in 0..12 {
        let mut events = vec![egui::Event::PointerMoved(at)];
        let right = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
        match frame {
            4 => events.push(right(true)),
            5 => events.push(right(false)),
            _ => {}
        }
        let input = egui::RawInput { events, screen_rect: Some(screen), time: Some(frame as f64 * 0.2), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let resp = ui.interact(title, egui::Id::NULL.with("title"), Sense::click());
            full_soon(ui, &resp, true, "A song title far too long for the bar");
            menu = crate::entity_menu::context(&resp, |ui| (0..10).for_each(|i| drop(ui.button(format!("Item {i}"))))).map(|m| m.response.rect);
            id = resp.id;
        });
        out.textures_delta.clear();
    }
    let menu = menu.expect("the menu is open");
    assert!(screen.contains_rect(menu), "menu {menu:?} goes off the window");
    assert!(menu.bottom() <= at.y + 0.5, "menu {menu:?} doesn't open upward");
    let tip = ctx.memory(|m| m.area_rect(egui::Tooltip::tooltip_id(id, 0))).expect("the full name shows");
    assert!(tip.bottom() <= title.top() && tip.bottom() > title.top() - 12.0, "full name {tip:?} isn't just above the title");
    assert!((tip.left() - title.left()).abs() < 0.5, "full name {tip:?} isn't from the title's left edge");
}

/// A line painted as `text_in` paints it (or as `title_in` does, when `title`), `width`
/// wide, on a clickable card as on Home,
/// the pointer resting on the text's start for a while and then clicking it, with a
/// window (`egui::Modal`) over it all when `covered`. Gives whether it was cut short,
/// whether its whole text showed on hover (and how wide), and whether the card had the
/// click.
#[cfg(test)]
fn rest_on_line(text: &str, width: f32, covered: bool) -> (bool, Option<Rect>, bool) {
    rest_on(text, width, covered, false)
}

#[cfg(test)]
fn rest_on(text: &str, width: f32, covered: bool, title: bool) -> (bool, Option<Rect>, bool) {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 400.0));
    let card = Rect::from_min_size(pos2(40.0, 40.0), vec2(width, width + 46.0));
    let line = Rect::from_min_size(pos2(card.left(), card.top() + width + 7.0), vec2(width, 18.0));
    let at = pos2(line.left() + 6.0, line.center().y);
    let (mut cut, mut tip, mut clicked) = (false, None, false);
    for frame in 0..14 {
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let events = match frame {
            0 => vec![egui::Event::PointerMoved(at)],
            12 => vec![press(true)],
            13 => vec![press(false)],
            _ => vec![],
        };
        let input = egui::RawInput { events, screen_rect: Some(screen), time: Some(frame as f64 * 0.25), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            let resp = ui.interact(card, egui::Id::NULL.with("card"), Sense::click());
            let draw = if title { title_hover } else { font_hover };
            let (elided, hover) = draw(ui, line, text, FontId::proportional(14.0), Color32::WHITE);
            cut = elided;
            if let Some(hover) = hover
                && frame < 12
            {
                tip = tip.or(ui.ctx().memory(|m| m.area_rect(egui::Tooltip::tooltip_id(hover.id, 0))).filter(|_| hover.is_tooltip_open()));
            }
            clicked |= resp.clicked();
            if covered {
                egui::Modal::new(egui::Id::NULL.with("over it")).show(ui.ctx(), |ui| drop(ui.label("A window over the page")));
            }
        });
        out.textures_delta.clear();
    }
    (cut, tip, clicked)
}

#[cfg(test)]
#[test]
fn a_title_that_fits_has_no_hover() {
    let (cut, tip, clicked) = rest_on_line("Hello", 180.0, false);
    assert!(!cut && tip.is_none(), "cut {cut}, hover {tip:?}");
    assert!(clicked, "the card under the title is still clicked");
}

#[cfg(test)]
#[test]
fn a_cut_short_title_shows_whole_on_hover_and_the_card_is_still_clicked() {
    let title = "Don Toliver - Party (feat. Somebody, Somebody Else) [Official Music Video] - a long upload title that runs on";
    let (cut, tip, clicked) = rest_on_line(title, 160.0, false);
    assert!(cut, "the title is cut short");
    let tip = tip.expect("the whole title shows on hover");
    // Wrapped to `FULL_TIP_WIDTH` (with the tooltip's margins), not one line across.
    assert!(tip.width() <= FULL_TIP_WIDTH + 24.0 && tip.height() > 30.0, "hover {tip:?} isn't wrapped");
    assert!(clicked, "the hover doesn't take the card's click");
}

#[cfg(test)]
#[test]
fn titles_in_any_script_are_cut_between_whole_characters() {
    for title in ["Rosalía – Despechá (Video Oficial) ✨ con acentos y más acentos", "米津玄師 Kenshi Yonezu - KICK BACK 🎸🔥 チェンソーマン オープニング", "👨‍👩‍👧‍👦🇯🇵🇪🇸 ñandú café über straße"] {
        let (cut, tip, _) = rest_on_line(title, 90.0, false);
        assert!(cut && tip.is_some(), "{title}: cut {cut}, hover {tip:?}");
        let (cut, tip, _) = rest_on_line(title, 2000.0, false);
        assert!(!cut && tip.is_none(), "{title} fits: cut {cut}, hover {tip:?}");
    }
}

#[cfg(test)]
#[test]
fn a_cut_title_under_a_window_has_no_hover() {
    let title = "Don Toliver - Party (feat. Somebody, Somebody Else) [Official Music Video]";
    let (cut, tip, clicked) = rest_on_line(title, 160.0, true);
    assert!(cut && tip.is_none(), "cut {cut}, hover {tip:?} shows through the window");
    assert!(!clicked, "the window over the card takes its click");
}

#[cfg(test)]
#[test]
fn a_cut_short_line_of_artists_shows_whole_on_hover() {
    // Artists' names as links, as under a Home card: only when they run past the line.
    let shows = |names: &[(&str, &str)]| {
        let names: Vec<(String, String)> = names.iter().map(|(n, id)| (n.to_string(), id.to_string())).collect();
        let whole = names.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
        let ctx = egui::Context::default();
        let line = Rect::from_min_size(pos2(40.0, 200.0), vec2(150.0, 16.0));
        let (mut tip, mut layer) = (None, None);
        for frame in 0..12 {
            let events = if frame == 0 { vec![egui::Event::PointerMoved(pos2(line.left() + 4.0, line.center().y))] } else { vec![] };
            let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 400.0))), time: Some(frame as f64 * 0.25), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                name_links(ui, line, &names, 12.0, ("card", 0), "");
                layer = Some(ui.layer_id());
            });
            out.textures_delta.clear();
            let id = egui::Id::NULL.with(("full-on-hover", layer.unwrap(), whole.as_str(), line.left().round() as i32, line.top().round() as i32));
            tip = tip.or(ctx.memory(|m| m.area_rect(egui::Tooltip::tooltip_id(id, 0))));
        }
        tip.is_some()
    };
    assert!(!shows(&[("Don Toliver", "a")]));
    assert!(shows(&[("Don Toliver", "a"), ("Travis Scott", "b"), ("Kali Uchis", "c"), ("Metro Boomin", "")]));
}

#[cfg(test)]
#[test]
fn a_shortened_title_shows_whole_on_hover() {
    // `fit_title` drops what is about the upload before it cuts: nothing ends in "…",
    // yet the title drawn isn't all of it.
    let title = "Song (Official Music Video)";
    // (80 points: room for "Song" at 14, far from room for the rest.)
    let width = 80.0;
    let (cut, tip, _) = rest_on(title, width, false, true);
    assert!(cut && tip.is_some(), "cut {cut}, hover {tip:?}");
    let (cut, tip, _) = rest_on("Song", width, false, true);
    assert!(!cut && tip.is_none(), "cut {cut}, hover {tip:?}");
}

/// A plus drawn as two bars on whole screen pixels, so its four arms are always the
/// same length (a font's "+" lands between pixels at small sizes, one arm short).
fn plus_at(ui: &Ui, center: egui::Pos2, size: f32, color: Color32) {
    let (across, down) = plus_bars(center, size, ui.pixels_per_point());
    ui.painter().rect_filled(across, 0.0, color);
    ui.painter().rect_filled(down, 0.0, color);
}

/// The two bars of `plus_at`, in points, each edge on a whole screen pixel.
fn plus_bars(center: egui::Pos2, size: f32, px: f32) -> (Rect, Rect) {
    let thick = (size * 0.12 * px).round().max(1.0);
    // The arms either side of the crossing are equal when length and thickness are
    // both odd or both even.
    let mut long = (size * 0.62 * px).round();
    if (long - thick) % 2.0 != 0.0 {
        long += 1.0;
    }
    // The middle on a pixel's centre for odd bars, on a pixel's edge for even ones.
    let snap = |v: f32| if thick % 2.0 == 1.0 { (v * px).floor() + 0.5 } else { (v * px).round() };
    let (cx, cy) = (snap(center.x), snap(center.y));
    let bar = |w: f32, h: f32| Rect::from_center_size(pos2(cx / px, cy / px), vec2(w / px, h / px));
    (bar(long, thick), bar(thick, long))
}

#[cfg(test)]
#[test]
fn every_song_offers_its_radio_in_the_same_place() {
    // Every kind of song there is: Spotify's, a YouTube video, SoundCloud's, the
    // catalogue's, Discogs', and a file of the listener's own.
    for uri in ["spotify:track:4uLU6hMCjMI75M1A2tKUQC", "youtube:dQw4w9WgXcQ", "soundcloud:123", "deezer:487484152", "discogs:9", "local:abc"] {
        let t = Track { uri: uri.into(), name: "Let's Groove".into(), artists: "Earth, Wind & Fire".into(), album: "Raise!".into(), ..Default::default() };
        use crate::songs::SongAction as A;
        assert!(matches!(song_do(A::Radio, &t, &Place::default()), Some(Act::Open(Nav::Radio(c))) if c.id == uri && c.name == "Let's Groove Radio"), "{uri}");
        // And the menu as drawn has it third, after the two for the queue, every line
        // as the registry has it, in its order.
        let ctx = egui::Context::default();
        let place = Place::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| song_menu(ui, &t, false, &place, &[], &mut None));
        // (No painter here to take the font pictures: let go of them on purpose.)
        out.textures_delta.clear();
        let words: Vec<String> = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(text) = &s.shape { Some(text.galley.text().to_owned()) } else { None }).collect();
        let lines: Vec<&String> = words.iter().filter(|w| w.chars().count() > 1).collect();
        let want: Vec<&str> = crate::songs::menu(&crate::songs::Song::of(&t, false), &place).into_iter().filter_map(|e| match e {
            crate::songs::Entry::Do(a) => Some(a.label()),
            crate::songs::Entry::Line => None,
        }).collect();
        assert_eq!(lines, want, "{uri}");
        assert_eq!(want[..3], [A::AddToQueue.label(), A::PlayNext.label(), A::Radio.label()], "{uri}");
        // Each with its icon before it.
        let icons: Vec<&String> = words.iter().filter(|w| w.chars().count() == 1).collect();
        assert_eq!(icons.len(), want.len(), "{uri}: {words:?}");
    }
}

/// The party view's menu (⋯) has what is beside the point only: its host's settings,
/// and leaving it to an heir when there is one. Ending the party, and a listener's
/// leaving it, are in the view's foot (see `party_foot`): a listener has no menu at all.
#[cfg(test)]
#[test]
fn the_party_menu_has_the_hosts_settings_and_handing_over_and_never_ending_or_a_listeners_leaving() {
    let does = |items: Vec<PartyItem>| items.into_iter().map(|i| i.does).collect::<Vec<_>>();
    assert_eq!(does(party_menu(true, Some("Ana"))), [PartyDoes::Settings, PartyDoes::HandOver]);
    // With nobody to carry it on, the host can only end it: from the foot.
    assert_eq!(does(party_menu(true, None)), [PartyDoes::Settings]);
    assert_eq!(does(party_menu(false, None)), []);
    assert_eq!(does(party_menu(false, Some("Ana"))), [], "a listener has no heir to hand to, nor settings");
    let host = party_menu(true, Some("Ana"));
    assert!(host[1].hint.contains("Ana as its host"), "{}", host[1].hint);
    assert_eq!(host.iter().map(|i| i.words).collect::<Vec<_>>(), ["Party settings", "Leave party"]);
    for (hosting, heir) in [(true, Some("Ana")), (true, None), (false, Some("Ana")), (false, None)] {
        assert!(party_menu(hosting, heir).iter().all(|i| !matches!(i.does, PartyDoes::End | PartyDoes::Leave)), "{hosting} {heir:?}");
    }
}

/// What `add` draws and gives over a few frames, for the party view's tests: `events`
/// says what is done on each frame (by its number, and what was drawn on the frame
/// before). Whether `add` was ever true, and every frame's texts with where each is.
#[cfg(test)]
fn party_frames(frames: usize, mut events: impl FnMut(usize, &[(String, Rect)]) -> Vec<egui::Event>, mut add: impl FnMut(&mut Ui) -> bool) -> (bool, Vec<Vec<(String, Rect)>>) {
    let ctx = egui::Context::default();
    theme::install_fonts(&ctx);
    let (mut did, mut seen): (bool, Vec<Vec<(String, Rect)>>) = (false, Vec::new());
    for frame in 0..frames {
        let events = events(frame, seen.last().map_or(&[][..], |t| &t[..]));
        let input = egui::RawInput { events, screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(320.0, 480.0))), time: Some(frame as f64 * 0.25), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| did |= add(ui));
        out.textures_delta.clear();
        seen.push(crate::stats_card::probe::texts(&out.shapes).into_iter().map(|t| (t.text, t.rect)).collect());
    }
    (did, seen)
}

/// A click at `at`, over frames 1 to 3 (there, pressed, let go).
#[cfg(test)]
fn party_click(frame: usize, at: egui::Pos2) -> Vec<egui::Event> {
    match frame {
        1 => vec![egui::Event::PointerMoved(at)],
        2 | 3 => vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: frame == 2, modifiers: Default::default() }],
        _ => vec![],
    }
}

/// Before a party, under its name's field: one button in the accent that starts it,
/// saying under it what it does, where a muted "Invite someone" row was the only way
/// to start one. Enter in the name's field starts it too. Offline, neither does: the
/// button is off, and says what it needs.
#[cfg(test)]
#[test]
fn a_party_is_started_by_its_button_or_by_enter_in_its_name_and_by_neither_offline() {
    let middle = |texts: &[(String, Rect)], words: &str| texts.iter().find(|(t, _)| t == words).unwrap_or_else(|| panic!("{words:?} isn't written: {texts:?}")).1.center();
    for online in [true, false] {
        // As it is drawn: the field, the button, its line; no row inviting someone.
        let (started, seen) = party_frames(3, |_, _| vec![], |ui| party_start_ui(ui, online));
        let texts = seen.last().unwrap();
        assert!(!started, "online {online}: started by nothing");
        let (field, button, says) = (middle(texts, "Name it (optional)"), middle(texts, "Start party"), middle(texts, "Starts the room and copies an invite link"));
        assert!(field.y < button.y && button.y < says.y && says.y - button.y < 40.0, "online {online}: {field:?} {button:?} {says:?}");
        assert!(!texts.iter().any(|(t, _)| t.contains("Invite someone")), "online {online}: {texts:?}");

        // A click on the button.
        let (started, _) = party_frames(6, |frame, _| party_click(frame, button), |ui| party_start_ui(ui, online));
        assert_eq!(started, online, "online {online}: a click on Start party");

        // Enter in the name's field (clicked into first).
        let (started, _) = party_frames(
            8,
            |frame, _| match frame {
                1..=3 => party_click(frame, field),
                5 | 6 => vec![egui::Event::Key { key: Key::Enter, physical_key: None, pressed: frame == 5, repeat: false, modifiers: Default::default() }],
                _ => vec![],
            },
            |ui| party_start_ui(ui, online),
        );
        assert_eq!(started, online, "online {online}: Enter in the name's field");
        // (Enter with the field not in focus starts nothing.)
        let (started, _) = party_frames(4, |frame, _| if frame == 2 { vec![egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }] } else { vec![] }, |ui| party_start_ui(ui, online));
        assert!(!started, "online {online}: Enter outside the field");
    }

    // The button: in the accent online; off offline, where pointing at it says what it needs.
    let accent = |online: bool| {
        let shapes = crate::stats_card::probe::shapes(vec2(320.0, 480.0), |ui| {
            party_start_ui(ui, online);
        });
        let at = crate::stats_card::probe::texts(&shapes).into_iter().find(|t| t.text == "Start party").unwrap().rect;
        crate::stats_card::probe::leaves(&shapes).into_iter().any(|(s, _)| matches!(s, egui::Shape::Rect(r) if r.fill == pal().accent && r.rect.contains_rect(at)))
    };
    assert!(accent(true) && !accent(false));
    let (_, seen) = party_frames(8, |frame, drawn| if frame == 1 { vec![egui::Event::PointerMoved(middle(drawn, "Start party"))] } else { vec![] }, |ui| party_start_ui(ui, false));
    assert!(seen.iter().any(|texts| texts.iter().any(|(t, _)| t == crate::net::NEEDS)), "offline, the button doesn't say what it needs: {:?}", seen.last());

    // In the party's view it is how a party is started, online or not: by `invite`,
    // as its host (which starts the room, then copies its link).
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    assert!(code.contains("if party_start_ui(ui, crate::net::up()) {\n                said = Some(invite(ui.ctx(), true));"));
    assert_eq!(code.matches("invite_row(ui, ").count(), 1, "the row inviting someone is the party's own list's alone");
}

/// The party view's foot: ending the party for its host, quietly in the colour of
/// what can't be undone; leaving it for a listener; under a hairline, and a click on
/// it is taken. (Both were lines of the ⋯ menu.)
#[cfg(test)]
#[test]
fn the_party_views_foot_ends_the_party_for_its_host_and_leaves_it_for_a_listener() {
    use crate::stats_card::probe;
    assert_eq!((party_foot(true).does, party_foot(true).words), (PartyDoes::End, "End party"));
    assert_eq!((party_foot(false).does, party_foot(false).words), (PartyDoes::Leave, "Leave party"));
    for hosting in [true, false] {
        let item = party_foot(hosting);
        let shapes = probe::shapes(vec2(320.0, 480.0), |ui| {
            party_foot_ui(ui, &item);
        });
        let texts = probe::texts(&shapes);
        let words = texts.iter().find(|t| t.text == item.words).unwrap_or_else(|| panic!("{hosting}: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>()));
        assert!(words.whole && !texts.iter().any(|t| t.text == party_foot(!hosting).words), "{hosting}");
        // Under a hairline across the view; its ground the danger's, faintly, only to end.
        let ruled = probe::leaves(&shapes).into_iter().any(|(s, _)| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == pal().border && points[0].y == points[1].y && points[0].y < words.rect.top() && (points[1].x - points[0].x).abs() >= 280.0));
        assert!(ruled, "{hosting}: no hairline over the foot");
        let ground = probe::leaves(&shapes).into_iter().find_map(|(s, _)| match s {
            egui::Shape::Rect(r) if r.rect.contains_rect(words.rect) && r.rect.height() <= 30.5 => Some(r.fill),
            _ => None,
        });
        let danger = theme::danger();
        assert_eq!(ground == Some(danger.gamma_multiply(0.08)), hosting, "{hosting}: {ground:?}");
        // Its whole height is the foot's, so the list over it is sized by it.
        let (mut top, mut end) = (0.0, 0.0);
        probe::shapes(vec2(320.0, 480.0), |ui| {
            top = ui.cursor().top();
            party_foot_ui(ui, &item);
            end = ui.min_rect().bottom();
        });
        assert!((end - top - PARTY_FOOT).abs() <= 0.01, "{hosting}: {top} to {end}");
        // A click on it.
        let at = words.rect.center();
        let (clicked, _) = party_frames(6, |frame, _| party_click(frame, at), |ui| party_foot_ui(ui, &item));
        assert!(clicked, "{hosting}: a click on {:?}", item.words);
    }
    // Under the party's list it is at the view's own foot, whole and in sight, however
    // long the list: a party of two, or more people than the view has room for (the
    // list scrolls over it, and nothing of the list is drawn on it).
    let item = party_foot(true);
    for people in [2, 40] {
        let mut view = Rect::NOTHING;
        let shapes = probe::shapes(vec2(320.0, 480.0), |ui| {
            view = ui.max_rect();
            party_list_over_foot(ui, "party", &item, |ui| {
                for i in 0..people {
                    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
                    ui.painter().text(row.left_center(), Align2::LEFT_CENTER, format!("Listener {i}"), FontId::proportional(14.0), pal().text);
                }
            });
        });
        let texts = probe::texts(&shapes);
        let words = texts.iter().find(|t| t.text == "End party").unwrap_or_else(|| panic!("{people} people: no foot"));
        assert!(words.whole && words.rect.bottom() <= view.bottom() && words.rect.center().y >= view.bottom() - 30.0, "{people} people: {:?} in {view:?}", words.rect);
        let rule = view.bottom() - PARTY_FOOT + 8.0;
        for t in texts.iter().filter(|t| t.text.starts_with("Listener")) {
            assert!(t.rect.bottom() <= rule + 0.5, "{people} people: {:?} at {:?} is on the foot (from {rule})", t.text, t.rect);
        }
        assert!(texts.iter().any(|t| t.text == "Listener 0" && t.whole));
        assert_eq!(texts.iter().any(|t| t.text == "Listener 39"), false, "{people} people: the last of the list isn't in sight before it is scrolled to");
    }
    // In the view the list is drawn so, and what the foot does is done as the menu's
    // lines are.
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let view = &code[code.find("    fn party_ui(&mut self, ui: &mut Ui) {").unwrap()..code.find("    fn party_does(&mut self, does: PartyDoes) {").unwrap()];
    assert!(view.contains("let foot = party_foot(hosting);\n            let foot_clicked = party_list_over_foot(ui, (\"party\", self.side_visit), &foot, |ui| {\n"));
    assert!(view.contains("            if foot_clicked {\n                self.party_does(foot.does);\n            }\n"));
    assert!(!view.contains("ScrollArea"), "the party's list scrolls in `party_list_over_foot` alone");
}

/// A host alone ends their party at once; with anyone else in it they are asked
/// first ("End the party for everyone?"), from the foot as from the menu before. And
/// nothing else in the views ends one, or asks.
#[cfg(test)]
#[test]
fn ending_a_party_with_others_in_it_is_asked_about_first() {
    assert!(!end_asks_first(0) && !end_asks_first(1));
    assert!(end_asks_first(2) && end_asks_first(10));
    let src = include_str!("views.rs").replace("\r\n", "\n");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    let does = &code[code.find("    fn party_does(&mut self, does: PartyDoes) {").unwrap()..];
    let does = &does[..does.find("\n    }\n").unwrap()];
    let (asks, ends) = (does.find("PartyDoes::End if end_asks_first(crate::along::party_size()) => self.end_party_ask = true,").expect("asked first"), does.find("PartyDoes::End => crate::along::end_party(),").expect("ended"));
    assert!(asks < ends, "the guard is tried first");
    assert_eq!(code.matches("self.end_party_ask = true").count(), 1);
    // Ended by `party_does` alone, or by the window that asks (`end_party_ui`).
    assert_eq!(code.matches("crate::along::end_party()").count(), 2);
    let ask = &code[code.find("    fn end_party_ui(&mut self, ctx: &egui::Context) {").unwrap()..];
    assert!(ask[..ask.find("\n    }\n").unwrap()].contains("crate::along::end_party();"));
}

/// In a party its heading starts on the rail its people's pictures are on, 5 points
/// in, in the bold face at 17 points; and its head count is on a capsule after it,
/// left out where it would run into what the heading's row ends in.
#[cfg(test)]
#[test]
fn a_partys_heading_is_on_its_peoples_rail_with_its_head_count_on_a_capsule() {
    use crate::stats_card::probe;
    // (A member's picture: 32 wide, its middle 21 in. See `member_row`.)
    assert_eq!(PARTY_RAIL, 21.0 - 32.0 / 2.0);
    let drawn = |heading: &'static str, ends: f32| {
        probe::shapes(vec2(320.0, 480.0), |ui| {
            let (row, _) = ui.allocate_exact_size(vec2(300.0, 24.0), Sense::hover());
            party_heading(ui, row, heading, 3, row.left() + ends);
        })
    };
    let shapes = drawn("Friday night", 250.0);
    let texts = probe::texts(&shapes);
    let (name, count) = (texts.iter().find(|t| t.text == "Friday night").unwrap(), texts.iter().find(|t| t.text == "3/10").unwrap());
    let left = texts.iter().map(|t| t.rect.left()).fold(f32::INFINITY, f32::min);
    assert!((name.rect.left() - left).abs() <= 0.01 && name.whole && count.whole);
    // (The row starts where the view does: a first frame's cursor.)
    let mut row_left = 0.0;
    probe::shapes(vec2(320.0, 480.0), |ui| row_left = ui.cursor().left());
    assert!((name.rect.left() - (row_left + PARTY_RAIL)).abs() <= 0.5, "{:?} from {row_left}", name.rect);
    let plain = {
        let shapes = probe::shapes(vec2(320.0, 480.0), |ui| {
            ui.painter().text(ui.cursor().min, Align2::LEFT_TOP, "Friday night", FontId::new(17.0, theme::bold()), pal().text);
        });
        probe::texts(&shapes)[0].clone()
    };
    assert!((name.wide - plain.wide).abs() <= 0.01 && (name.tall - plain.tall).abs() <= 0.01, "17 points, bold: {name:?} {plain:?}");
    // Its count: on a capsule of its own, after the name, on its line.
    let capsule = probe::leaves(&shapes)
        .into_iter()
        .find_map(|(s, _)| match s {
            egui::Shape::Rect(r) if r.rect.contains_rect(count.rect) && r.rect.height() <= 18.5 => Some(r.rect),
            _ => None,
        })
        .expect("a capsule around the count");
    assert!(capsule.left() >= name.rect.right() + 8.0 && capsule.left() <= name.rect.right() + 12.0 && capsule.width() >= count.rect.width() + 12.0, "{capsule:?} after {:?}", name.rect);
    assert!((capsule.center().y - name.rect.center().y).abs() <= 2.0 && capsule.right() <= row_left + 250.0 - 6.0);
    // No room for it before what the row ends in: the name alone, cut short of that.
    let texts = probe::texts(&drawn("A party with a long name of its own", 200.0));
    assert!(!texts.iter().any(|t| t.text == "3/10"));
    let name = texts.iter().find(|t| t.text.starts_with("A party")).unwrap();
    assert!(name.rect.right() <= row_left + 200.0 - 6.0 + 0.5, "{:?}", name.rect);
}

#[cfg(test)]
#[test]
fn the_party_settings_are_rows_with_the_link_choice_and_a_new_link() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        party_settings_ui(ui);
    });
    out.textures_delta.clear();
    let texts: Vec<String> = out.shapes.iter().filter_map(|s| if let egui::Shape::Text(t) = &s.shape { Some(t.galley.text().to_owned()) } else { None }).collect();
    for words in ["Everyone can control", "Who your invite link lets in", "Anyone with the link", "Ask me first", "Make a new link", "Links you've already shared will ask first."] {
        assert!(texts.iter().any(|t| t == words), "{words} missing from {texts:?}");
    }
    for old in ["Let everyone control", "Link joins straight in", "Reset link", "Show reactions"] {
        assert!(!texts.iter().any(|t| t == old), "{old} is still there");
    }
    // The choice is read off the link's setting: straight in (a new party's) is the first.
    assert_eq!(LINK_LETS_IN[usize::from(!true)], "Anyone with the link");
    assert_eq!(LINK_LETS_IN[usize::from(!false)], "Ask me first");
}

#[cfg(test)]
#[test]
fn a_song_is_shared_from_its_menu_but_never_a_file_of_ones_own() {
    for (uri, shared) in [("spotify:track:4uLU6hMCjMI75M1A2tKUQC", true), ("youtube:dQw4w9WgXcQ", true), ("discogs:9", true), ("local:abc", false)] {
        let t = Track { uri: uri.into(), name: "Let's Groove".into(), artists: "Earth, Wind & Fire".into(), ..Default::default() };
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| song_menu(ui, &t, false, &Place::default(), &[], &mut None));
        out.textures_delta.clear();
        let offered = out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(text) if text.galley.text() == "Share"));
        assert_eq!(offered, shared, "{uri}");
    }
}

#[cfg(test)]
#[test]
fn the_plus_has_four_equal_arms_on_whole_pixels() {
    for px in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for size in [12.0, 14.0, 15.0, 16.0, 17.0, 20.0] {
            for at in [pos2(100.0, 50.0), pos2(100.3, 50.7), pos2(33.5, 12.25)] {
                let (across, down) = plus_bars(at, size, px);
                let d = |v: f32| v * px;
                for v in [across.left(), across.right(), across.top(), across.bottom(), down.left(), down.right(), down.top(), down.bottom()] {
                    assert!((d(v) - d(v).round()).abs() < 1e-3, "edge off a pixel: px {px} size {size}");
                }
                let (left, right) = (d(down.left() - across.left()), d(across.right() - down.right()));
                let (up, below) = (d(across.top() - down.top()), d(down.bottom() - across.bottom()));
                assert!((left - right).abs() < 1e-3 && (up - below).abs() < 1e-3 && (left - up).abs() < 1e-3, "arms {left} {right} {up} {below}: px {px} size {size}");
            }
        }
    }
}

/// A round icon control laid out by the surrounding `ui`.
/// A rounded, labelled button of the player bar, filled with the accent while what it
/// opens is open. True when clicked.
///
/// Painted here rather than as an egui button: a button's hover and press growth
/// comes out of its margins, which in the bar's right-to-left row pulled one pill
/// out on its left side only and left another as it was. This one keeps its place
/// and presses in about its own centre, as the round controls do.
/// How a page's kind (`Page::label`, which the code also goes by) is shown above its
/// title: "playlist" as "Playlist".
/// The page menu's part about who the artist is: "Not the same artist", listing the
/// other accounts the page was put together from (`kin`, each with why it was), and
/// "Same artist" for each account said not to be (`apart`), from either side. `ids`:
/// the page's accounts (kin ids), its own first.
fn kin_items(ui: &mut Ui, kin: &[crate::kinship::Member], ids: &[String], apart: &[crate::kinship::Member]) -> Option<Act> {
    let mut picked = None;
    if !kin.is_empty() {
        ui.menu_button("Not the same artist", |ui| {
            ui.label(RichText::new("Show apart from this page:").size(12.0).color(pal().dim));
            for m in kin {
                let name = format!("{} \u{b7} {}", m.name, m.what());
                if ui.button(name).on_hover_text(format!("Put with this artist because: {}", if m.why.is_empty() { "linked through the others" } else { &m.why })).clicked() {
                    picked = Some(Act::Split(m.id.clone(), ids.to_vec(), m.name.clone()));
                    ui.close();
                }
            }
        });
    }
    for m in apart {
        let name = if m.rank > 6 { m.name.clone() } else { format!("{} \u{b7} {}", m.name, m.what()) };
        if ui.button(format!("Same artist as {name}")).on_hover_text("Undo \"Not the same artist\"").clicked() {
            picked = Some(Act::Unsplit(m.id.clone(), ids.to_vec(), m.name.clone()));
            ui.close();
        }
    }
    picked
}

/// Loads the page on screen again (after who its artist is changed).
fn act_reload(app: &mut App, ctx: &egui::Context) {
    if let Some(nav) = app.nav.clone() {
        app.go(ctx, nav);
    }
}

/// The small word over a page's title: what the page is, and for a pasted link where
/// it is from (a SoundCloud set is not said to be YouTube's).
fn caption(label: &str, nav: Option<&Nav>) -> String {
    match label {
        "youtube" if matches!(nav, Some(Nav::YouTube(url)) if crate::youtube::is_sound_link(url)) => "SoundCloud".to_owned(),
        "youtube" => "YouTube".to_owned(),
        // (The crate shuffle is of the Crates: its page's label, "dig", is not shown.)
        "dig" => crate::dig::PLACE.to_owned(),
        _ => {
            let mut chars = label.chars();
            chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

/// What the asks over the player bar have shown (see `along_requests`): the last
/// ask's `seq` seen, when each came into view (by the app's clock: a window away on
/// arrival shows its ask coming in once the listener is back), and those folded away.
#[derive(Clone, Default)]
struct AsksShown {
    seen: u64,
    at: Vec<(u64, f64)>,
    folded: Vec<u64>,
}

fn asks_shown() -> egui::Id {
    egui::Id::unique("along-asks-shown")
}

/// For how long a new ask stays lit as new, in seconds.
const ASK_LIT: f32 = 4.0;

/// How lit an ask still is as a new one: 1 as it comes into view, down to 0 a few
/// seconds on. Its card's edge, and its row in the party's view, glow by it.
fn ask_lit(ctx: &egui::Context, seq: u64) -> f32 {
    let now = ctx.input(|i| i.time);
    let at = ctx.data(|d| d.get_temp::<AsksShown>(asks_shown())).and_then(|s| s.at.iter().find(|(q, _)| *q == seq).map(|(_, t)| *t));
    at.map_or(0.0, |t| (1.0 - (now - t) as f32 / ASK_LIT).clamp(0.0, 1.0))
}

/// The most cards stacked over the player bar at once: this noobify's own asks
/// first, then friends' asks into what room is left, the rest counted in a line.
const ASK_CARDS_MOST: usize = 3;

/// Of `asks` friends' asks, with `ours` of this noobify's own cards already up:
/// how many get a card, and how many are only counted.
fn asks_fit(ours: usize, asks: usize) -> (usize, usize) {
    let fit = asks.min(ASK_CARDS_MOST.saturating_sub(ours));
    (fit, asks - fit)
}

/// How tall each card over the player bar is, and the gap between them.
const ASK_CARD: f32 = 58.0;
const ASK_GAP: f32 = 8.0;

/// Friends asking to listen along, and this noobify's own ask while it waits for an
/// answer (or why it didn't get in): cards just above the player bar (`bar`), over
/// the middle of the page (`page_right`: where the side panel starts, if it's open),
/// where they're seen whatever page is open and cover nothing of the bar. Each new
/// ask slides up into place by the party's mark, its accent edge lit, with Accept
/// and Decline right on it. The party's view lists the same asks, answerable there
/// too: answering either answers both. Folded away ("Later"), an ask waits in the
/// party's view alone, its button counting those waiting.
/// `esc_free`: nothing else is open over the app, so Escape answers an ask to leave
/// or switch party the safe way (Stay, Cancel), and is taken before it goes back a page.
fn along_requests(ctx: &egui::Context, bar: Rect, page_right: f32, esc_free: bool) {
    let p = pal();
    let asks = crate::along::requests();
    let now = ctx.input(|i| i.time);
    let shown = ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<AsksShown>(asks_shown());
        for r in crate::along::new_asks(&mut s.seen, &asks) {
            s.at.push((r.seq, now));
        }
        s.at.retain(|(q, _)| asks.iter().any(|r| r.seq == *q));
        s.folded.retain(|q| asks.iter().any(|r| r.seq == *q));
        s.clone()
    });
    let open: Vec<&crate::along::Request> = asks.iter().filter(|r| !shown.folded.contains(&r.seq)).collect();
    let knock = crate::along::knocking_for();
    let said = if knock.is_none() { crate::along::knock_said() } else { None };
    let leaving = crate::along::leave_asked();
    let joining = crate::along::join_asked();
    if open.is_empty() && knock.is_none() && said.is_none() && leaving.is_none() && joining.is_none() {
        return;
    }
    // Escape: the ask to leave the party (else the one to switch party), answered the
    // way that changes nothing.
    if esc_free && (leaving.is_some() || joining.is_some()) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
        if leaving.is_some() {
            crate::along::answer_leave(false);
        } else {
            crate::along::answer_join(false);
        }
        return;
    }
    let width = (page_right - bar.left() - 32.0).clamp(300.0, 470.0);
    let cx = (bar.left() + page_right) / 2.0;
    let frame = ctx.cumulative_frame_nr();
    let toast_h = ctx.data(|d| d.get_temp::<(u64, f32)>(egui::Id::unique("toast-h"))).filter(|(f, _)| f + 1 >= frame).map_or(0.0, |(_, h)| h);
    let mut bottom = bar.top() - 22.0 - if toast_h > 0.0 { toast_h + 8.0 } else { 0.0 };
    let mut moving = false;
    // This noobify's own ask first, nearest the bar.
    if let Some(song) = &knock {
        let sub = if song.is_empty() { "You join once they say yes".to_owned() } else { format!("The party playing {song}") };
        ask_card(ctx, "along-knock", pos2(cx, bottom), width, 1.0, p.accent2, 0.0, |ui, rect| {
            let left = card_words(ui, rect, "\u{f0c0}", p.accent2, |buttons| {
                if pill(buttons, "Cancel", false, "Stop asking") {
                    crate::along::stop_knocking();
                }
            });
            card_lines(ui, rect, left, "Asking the host to let you in…", &sub);
        });
        bottom -= ASK_CARD + ASK_GAP;
    } else if let Some(why) = &said {
        ask_card(ctx, "along-knock", pos2(cx, bottom), width, 1.0, p.accent2, 0.0, |ui, rect| {
            let left = card_words(ui, rect, "\u{f0c0}", p.accent2, |buttons| {
                if pill(buttons, "OK", false, "Close") {
                    crate::along::forget_knock_said();
                }
            });
            card_lines(ui, rect, left, "Couldn't listen along", why);
        });
        bottom -= ASK_CARD + ASK_GAP;
        // (Gone by itself a little later.)
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
    // Into someone else's party, from one's own with others in it: only if the host
    // says so (see `along::join_asked`).
    if let Some((heir, song)) = &joining {
        let heir: String = heir.chars().take(32).collect();
        let title = if heir.is_empty() { "End your party and join your friend's?".to_owned() } else { format!("Hand your party to {heir} and join your friend's?") };
        let sub = if !song.is_empty() { format!("The party playing {song}") } else if heir.is_empty() { "Your party ends for everyone in it".to_owned() } else { "Your party carries on without you".to_owned() };
        ask_card(ctx, "along-join", pos2(cx, bottom), width, 1.0, p.accent2, 0.0, |ui, rect| {
            let left = card_words(ui, rect, "\u{f0c0}", p.accent2, |buttons| {
                if pill(buttons, "Cancel", false, "Stay in your party") {
                    crate::along::answer_join(false);
                }
                if pill(buttons, if heir.is_empty() { "End and join" } else { "Hand over and join" }, true, "Leave your party to its next host and ask to join theirs") {
                    crate::along::answer_join(true);
                }
            });
            card_lines(ui, rect, left, &title, &sub);
        });
        bottom -= ASK_CARD + ASK_GAP;
    }
    // A song picked while only the host steers the party: theirs alone, only if they
    // say so (see `along::leave_asked`).
    if let Some(t) = &leaving {
        let song: String = if t.artists.is_empty() { t.name.clone() } else { format!("{} by {}", t.name, t.artists) }.chars().take(80).collect();
        ask_card(ctx, "along-leave", pos2(cx, bottom), width, 1.0, p.accent2, 0.0, |ui, rect| {
            let left = card_words(ui, rect, "\u{f0c0}", p.accent2, |buttons| {
                if pill(buttons, "Stay", false, "Stay in the party; the song isn't played") {
                    crate::along::answer_leave(false);
                }
                if pill(buttons, "Leave", true, "Leave the party and play it") {
                    crate::along::answer_leave(true);
                }
            });
            card_lines(ui, rect, left, "Leave the party to play this?", &song);
        });
        bottom -= ASK_CARD + ASK_GAP;
    }
    // Then friends' asks, the newest nearest the bar; no more than `ASK_CARDS_MOST`
    // cards in all, the rest said.
    let ours = usize::from(knock.is_some() || said.is_some()) + usize::from(joining.is_some()) + usize::from(leaving.is_some());
    let (fit, more) = asks_fit(ours, open.len());
    for r in open.iter().rev().take(fit) {
        let came = shown.at.iter().find(|(q, _)| *q == r.seq).map_or(now, |(_, t)| *t);
        let rise = ((now - came) as f32 / 0.28).clamp(0.0, 1.0);
        let lit = ask_lit(ctx, r.seq);
        moving |= lit > 0.0;
        let name: String = r.name.chars().take(32).collect();
        let sub = if r.by_discord() { "Asking on Discord to join your party".to_owned() } else { "Asking to join your party".to_owned() };
        ask_card(ctx, &format!("along-ask-{}", r.seq), pos2(cx, bottom), width, rise, p.accent, lit, |ui, rect| {
            let left = card_words(ui, rect, "\u{f0c0}", p.accent, |buttons| {
                let fold = Rect::from_center_size(buttons.max_rect().right_center() - vec2(12.0, 0.0), vec2(24.0, 24.0));
                if ctl_at(buttons, fold, "fold", "\u{f078}", 11.0, p.dim, "Later: it waits in the party's view, unanswered").clicked() {
                    ctx.data_mut(|d| d.get_temp_mut_or_default::<AsksShown>(asks_shown()).folded.push(r.seq));
                }
                buttons.add_space(28.0);
                if pill(buttons, "Decline", false, "Say no: they aren't told why") {
                    crate::along::answer(r, false);
                }
                if pill(buttons, "Accept", true, "They hear what you play, and can add songs to the queue") {
                    crate::along::answer(r, true);
                }
            });
            card_lines(ui, rect, left, &format!("{name} wants to listen along"), &sub);
        });
        bottom -= ASK_CARD + ASK_GAP;
    }
    if more > 0 {
        let words = format!("+{more} more asking to join, in the party's view");
        egui::Area::new(egui::Id::unique("along-asks-more")).order(egui::Order::Foreground).interactable(false).constrain(true).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(cx, bottom + 2.0)).show(ctx, |ui| {
            egui::Frame::new().fill(p.bg.to_opaque()).corner_radius(10.0).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                ui.label(RichText::new(words).size(12.0).color(p.dim));
            });
        });
    }
    if moving {
        ctx.request_repaint_after(std::time::Duration::from_millis(16));
    }
}

/// One card over the player bar, its bottom's middle at `at`: solid, with a shadow,
/// an edge in `edge` down its left, lit brighter by `lit` (an ask still new), sliding
/// up and in as `rise` goes from 0 to 1. `body` fills the card's rect.
fn ask_card(ctx: &egui::Context, id: &str, at: egui::Pos2, width: f32, rise: f32, edge: Color32, lit: f32, body: impl FnOnce(&mut Ui, Rect)) {
    let p = pal();
    let ease = 1.0 - (1.0 - rise).powi(3);
    egui::Area::new(egui::Id::unique(id)).order(egui::Order::Foreground).constrain(true).pivot(Align2::CENTER_BOTTOM).fixed_pos(at + vec2(0.0, (1.0 - ease) * 18.0)).show(ctx, |ui| {
        ui.set_opacity(ease);
        let (rect, _) = ui.allocate_exact_size(vec2(width, ASK_CARD), Sense::hover());
        let round = egui::CornerRadius::same(12);
        let shadow = egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(100) };
        ui.painter().add(shadow.as_shape(rect, round));
        ui.painter().rect_filled(rect, round, p.bg.to_opaque());
        ui.painter().rect_filled(rect, round, edge.gamma_multiply(0.06 + 0.10 * lit));
        let line = egui::Stroke::new(1.0 + lit, edge.gamma_multiply(0.45 + 0.55 * lit));
        ui.painter().rect_stroke(rect, round, line, egui::StrokeKind::Inside);
        // The accent edge, inside the card's rounded corner.
        let bar = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + 10.0), pos2(rect.left() + 9.0, rect.bottom() - 10.0));
        ui.painter().rect_filled(bar, egui::CornerRadius::same(2), edge);
        body(ui, rect);
    });
}

/// A card's mark (`icon` on a disc of `color`) at its left and, from its right,
/// whatever `buttons` puts there; returns where the words go between them.
fn card_words(ui: &mut Ui, rect: Rect, icon: &str, color: Color32, buttons: impl FnOnce(&mut Ui)) -> Rect {
    let mark = pos2(rect.left() + 34.0, rect.center().y);
    ui.painter().circle_filled(mark, 16.0, color.gamma_multiply(0.2));
    icon_at(ui, mark, icon, 14.0, color);
    let room = Rect::from_min_max(pos2(rect.left(), rect.top() + 12.0), pos2(rect.right() - 12.0, rect.bottom() - 12.0));
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(room).layout(Layout::right_to_left(Align::Center)));
    row.spacing_mut().item_spacing.x = 6.0;
    buttons(&mut row);
    Rect::from_min_max(pos2(mark.x + 26.0, rect.top()), pos2(row.min_rect().left() - 8.0, rect.bottom()))
}

/// A card's two lines in `words`: what it is, in bold, and a quieter one under it.
fn card_lines(ui: &Ui, rect: Rect, words: Rect, title: &str, sub: &str) {
    let p = pal();
    let mid = rect.center().y;
    font_in(ui, Rect::from_min_max(pos2(words.left(), mid - 19.0), pos2(words.right(), mid - 1.0)), title, FontId::new(14.0, theme::bold()), p.text);
    text_in(ui, Rect::from_min_max(pos2(words.left(), mid + 1.0), pos2(words.right(), mid + 19.0)), sub, 12.0, p.dim);
}

/// A search field as every one in noobify is: the glass drawn inside its left end
/// and the typing starting after it (a glass written into the hint put the cursor
/// before it), the words on the field's middle line, and a clear button once
/// something is typed.
pub(crate) fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> egui::Response {
    search_field_as(ui, text, hint, width, None)
}

/// `search_field`, as the field with `id` when one is given (for focusing it by a key).
pub(crate) fn search_field_as(ui: &mut Ui, text: &mut String, hint: &str, width: f32, id: Option<egui::Id>) -> egui::Response {
    let p = pal();
    let field = ui
        .scope(|ui| {
            let v = ui.visuals_mut();
            for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                w.corner_radius = egui::CornerRadius::same(15);
            }
            // A hairline edge: on a dialog as dark as the field, it vanished.
            v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::control_edge());
            v.selection.stroke = Stroke::new(1.0, p.accent);
            // (The font's line has more room above the capitals than below the
            // baseline: one more point above centres the words.)
            let edit = egui::TextEdit::singleline(text).hint_text(hint).desired_width(width - 52.0).margin(egui::Margin { left: 30, right: 22, top: 7, bottom: 5 });
            ui.add(match id {
                Some(id) => edit.id(id),
                None => edit,
            })
        })
        .inner;
    icon_at(ui, pos2(field.rect.left() + 15.0, field.rect.center().y), icons().search, 13.0, if field.has_focus() { p.text } else { p.dim });
    if !text.is_empty() {
        let x = Rect::from_center_size(pos2(field.rect.right() - 13.0, field.rect.center().y), vec2(20.0, 20.0));
        if ctl_at(ui, x, &format!("{:?}-clear", field.id), "\u{f00d}", 10.0, p.dim, "Clear").clicked() {
            text.clear();
            field.request_focus();
        }
    }
    field
}

/// A pill drawn as a line around an icon and words, lit on hover as `pill` is (the
/// playlist's Download).
fn outline_pill(ui: &mut Ui, icon: &str, words: &str, color: Color32, hint: &str) -> bool {
    let p = pal();
    let font = FontId::new(12.5, egui::TextStyle::Button.resolve(ui.style()).family);
    let line = ui.painter().layout_no_wrap(format!("{icon}  {words}"), font, color);
    let (rect, resp) = ui.allocate_exact_size(vec2(line.size().x + 24.0, 28.0), Sense::click());
    let rect = snap(ui, rect);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), 0.12);
    let fill = Color32::TRANSPARENT.lerp_to_gamma(p.hover.lerp_to_gamma(p.accent, 0.18), lit);
    ui.painter().rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, color.gamma_multiply(0.45).lerp_to_gamma(p.accent, lit)), egui::StrokeKind::Inside);
    let at = rect.center() - line.size() / 2.0;
    let px = ui.pixels_per_point();
    ui.painter().galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), line, color);
    hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), hint).clicked()
}

/// The colour a downloaded page's standing is drawn in.
fn standing_ink(standing: crate::downloads::Standing) -> Color32 {
    use crate::downloads::Standing;
    let p = pal();
    match standing {
        Standing::Done | Standing::Short => p.accent2,
        Standing::Coming => p.accent,
        Standing::Held => p.dim,
    }
}

/// "1 song", "3 songs".
fn songs_said(n: usize) -> String {
    if n == 1 { "1 song".to_owned() } else { format!("{} songs", count(n)) }
}

/// What the Download question says it takes: "1 song (5 of 6 are here already)".
fn ask_songs(missing: usize, total: usize) -> String {
    let here = total.saturating_sub(missing);
    if here == 0 {
        songs_said(missing)
    } else {
        format!("{} ({} of {} {} here already)", songs_said(missing), count(here), count(total), if here == 1 { "is" } else { "are" })
    }
}

/// A page's Download badge: a ring filling as its songs come in (a tick in it once
/// they all have, two bars while it waits, a dot in the warning colour when some
/// couldn't come), and a few words. `standing` None for a list not kept: the ring,
/// quiet, shows how many are here anyway, around the download arrow. Lit on hover as
/// the other pills are.
fn status_pill(ui: &mut Ui, tally: crate::downloads::Tally, standing: Option<crate::downloads::Standing>, words: &str, hint: &str) -> bool {
    use crate::downloads::Standing;
    let p = pal();
    let font = FontId::new(12.5, egui::TextStyle::Button.resolve(ui.style()).family);
    let line = ui.painter().layout_no_wrap(words.to_owned(), font, p.text);
    let ring = 16.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(line.size().x + ring + 30.0, 28.0), Sense::click());
    let rect = snap(ui, rect);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), 0.12);
    let ink = standing.map_or(p.dim, standing_ink);
    let fill = Color32::TRANSPARENT.lerp_to_gamma(p.hover.lerp_to_gamma(p.accent, 0.18), lit);
    ui.painter().rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, ink.gamma_multiply(0.45).lerp_to_gamma(p.accent, lit)), egui::StrokeKind::Inside);
    let c = pos2(rect.left() + 12.0 + ring / 2.0, rect.center().y);
    let r = ring / 2.0 - 1.0;
    ui.painter().circle_stroke(c, r, Stroke::new(2.0, p.border));
    let frac = if tally.total == 0 { 1.0 } else { tally.done as f32 / tally.total as f32 };
    if frac > 0.0 {
        let steps = (48.0 * frac).ceil().max(2.0) as usize;
        let arc: Vec<egui::Pos2> = (0..=steps).map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU * frac * i as f32 / steps as f32;
            c + vec2(a.cos(), a.sin()) * r
        }).collect();
        ui.painter().add(egui::Shape::line(arc, Stroke::new(2.0, ink)));
    }
    match standing {
        None => icon_at(ui, c, "\u{f019}", 7.0, p.dim),
        Some(Standing::Done) => icon_at(ui, c, "\u{f00c}", 7.5, ink),
        Some(Standing::Held) => {
            for dx in [-1.6, 1.6] {
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(dx, 0.0), vec2(1.6, 5.5)), 0.5, p.dim);
            }
        }
        Some(Standing::Short) => {
            ui.painter().circle_filled(c + vec2(r * 0.72, -r * 0.72), 2.6, theme::danger());
        }
        Some(Standing::Coming) => {}
    }
    let at = pos2(c.x + ring / 2.0 + 7.0, rect.center().y - line.size().y / 2.0);
    let px = ui.pixels_per_point();
    ui.painter().galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), line, p.text);
    hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), hint).clicked()
}

/// A small round icon control in line (the Downloads panel's row actions).
fn small_icon(ui: &mut Ui, icon: &str, size: f32, color: Color32, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let rect = snap(ui, rect);
    paint_ctl(ui, rect, &resp, icon, size, color);
    hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), hint).clicked()
}

/// A folding section's line: a chevron, its name and how many, and a quiet note. True
/// while it is open (`open` the first time it is shown).
fn section(ui: &mut Ui, id: &str, name: &str, n: usize, open: bool, note: &str) -> bool {
    let p = pal();
    let id = egui::Id::unique(id);
    let mut is_open = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(open);
    let resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (spot, _) = ui.allocate_exact_size(vec2(12.0, 18.0), Sense::hover());
        icon_at(ui, spot.center(), if is_open { "\u{f078}" } else { "\u{f054}" }, 9.0, p.dim);
        ui.label(RichText::new(name).size(13.5).family(theme::bold()).color(p.text));
        ui.label(RichText::new(count(n)).size(12.5).color(p.dim));
        ui.add(Label::new(RichText::new(format!("\u{b7} {note}")).size(12.0).color(p.dim)).truncate());
    });
    let hit = ui.interact(resp.response.rect, id.with("hit"), Sense::click());
    if hit.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        is_open = !is_open;
        ui.ctx().data_mut(|d| d.insert_temp(id, is_open));
    }
    if is_open {
        ui.add_space(8.0);
    }
    is_open
}

/// A section's songs, in a box of their own that scrolls past a few.
fn list_box(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let p = pal();
    Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(width - 24.0);
        egui::ScrollArea::vertical().max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            add(ui);
        });
    });
}

/// One song in a section: a dot in its state's colour, its title and artist, and a
/// hint.
fn song_line(ui: &mut Ui, t: &Track, dot: Color32, hint: Option<&str>) {
    let p = pal();
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (spot, _) = ui.allocate_exact_size(vec2(6.0, 16.0), Sense::hover());
        ui.painter().circle_filled(spot.center(), 2.5, dot);
        let by = if t.artists.is_empty() { String::new() } else { format!(" \u{b7} {}", t.artists) };
        ui.add(Label::new(RichText::new(format!("{}{by}", t.name)).size(12.5).color(p.text)).truncate());
    });
    if let Some(hint) = hint {
        row.response.on_hover_text(hint);
    }
}

/// Why For You has no songs to list, when it has none.
#[derive(Clone, PartialEq, Debug)]
enum NoSuggestions {
    /// Off the internet, where they are found: the PC is offline.
    Offline,
    /// Off it by choice ("Work offline").
    WorkingOffline,
    /// Being looked for.
    Finding,
    /// YouTube is limiting noobify (what it said of the wait).
    Limited(String),
    /// Looked for, and none found.
    None,
}

impl NoSuggestions {
    /// `found`: how many songs were found for the one playing (`None`: not looked for
    /// yet, or still being). Songs found before going offline are still listed; with
    /// none, being offline is the reason given, never a search that can't end or
    /// "nothing similar", which nobody was asked.
    fn of(online: bool, by_choice: bool, found: Option<usize>, limited: Option<String>) -> Option<NoSuggestions> {
        match found {
            Some(n) if n > 0 => None,
            _ if !online && by_choice => Some(NoSuggestions::WorkingOffline),
            _ if !online => Some(NoSuggestions::Offline),
            None => Some(NoSuggestions::Finding),
            Some(_) => Some(limited.map_or(NoSuggestions::None, NoSuggestions::Limited)),
        }
    }

    /// A heading, where it is a state of its own, and the line under it.
    fn words(&self) -> (Option<&'static str>, String) {
        match self {
            NoSuggestions::Offline => (Some("You're offline"), "Suggestions are found online, so they'll be here again once the internet is back. Your queue plays on meanwhile.".to_owned()),
            NoSuggestions::WorkingOffline => (Some("Working offline"), "Suggestions are found online. Turn off Work offline in Settings to get them.".to_owned()),
            NoSuggestions::Finding => (None, "Finding songs like this…".to_owned()),
            NoSuggestions::Limited(wait) => (None, format!("{wait}, so there are no suggestions until then.")),
            NoSuggestions::None => (None, "Nothing similar was found for this one.".to_owned()),
        }
    }
}

/// What a search with nothing to show says, and a hint under it. Off the internet
/// only the songs here are searched (see `Msg::Page`'s "Offline: showing songs…"),
/// so that is what came up empty, and why; online, what to try next. `soundcloud`:
/// the songs asked of SoundCloud alone.
fn search_empty(online: bool, by_choice: bool, soundcloud: bool) -> (&'static str, &'static str) {
    const HERE: &str = concat!("Nothing on ", crate::os::this_pc!(), " matches this search.");
    match (online, by_choice) {
        (false, true) => (HERE, "Working offline, only your own files and downloaded songs are searched. Turn off Work offline in Settings to search everywhere."),
        (false, false) => (HERE, "You're offline, so only your own files and downloaded songs are searched. The rest comes back with the internet."),
        (true, _) if soundcloud => ("SoundCloud has nothing for this search that plays without a subscription.", "Try All sources above, or another spelling."),
        (true, _) => ("Nothing from here for this search.", "Try another spelling or fewer words. A pasted link works too."),
    }
}

fn search_empty_ui(ui: &mut Ui, soundcloud: bool) {
    let p = pal();
    let (line, hint) = search_empty(crate::net::up(), crate::net::working_offline(), soundcloud);
    ui.label(RichText::new(line).size(13.0).color(p.text));
    ui.add_space(2.0);
    ui.add(Label::new(RichText::new(hint).size(12.5).color(p.dim)).wrap());
}

/// What the player bar's "YouTube limited" says when pointed at: what YouTube said and
/// when, what noobify does meanwhile, and the check the listener can ask for.
fn youtube_limit_hint() -> String {
    let yt = &crate::limits::YOUTUBE;
    let said = yt.said_words().map(|s| format!("{s}. ")).unwrap_or_default();
    let mut hint = format!(
        concat!("{}{}. Nothing in the background is asked of YouTube until then, so the wait doesn't grow, but a song you start yourself still gets a try (one a minute at most). Songs already on ", crate::os::this_pc!(), " play as usual; others play from the very same song on Spotify, SoundCloud or ", crate::os::this_pc!(), " where there is one (marked under the title), and the rest are dimmed and passed over."),
        said,
        crate::limits::words("YouTube", crate::youtube::refused_minutes())
    );
    hint.push_str("\n\n");
    hint.push_str(&youtube_check_said(true));
    hint
}

/// The listener's check of YouTube in a line: what it found, or how to ask for one
/// (`click`: by clicking what this is said under; otherwise with "Try now").
fn youtube_check_said(click: bool) -> String {
    let yt = &crate::limits::YOUTUBE;
    let wait = yt.turn_in();
    let ask = match (wait, click) {
        (0, true) => "Click to check now.".to_owned(),
        (0, false) => String::new(),
        (s, _) => format!("It can be checked again in {s} s."),
    };
    match yt.check_words() {
        Some(found) if yt.check() == Some(crate::limits::Check::Checking) => found,
        Some(found) => format!("{found} {ask}").trim_end().to_owned(),
        None => ask,
    }
}

/// What a channel's page says when its uploads couldn't be listed (`e`, as
/// `youtube::channel_page` said it; `at`, where the channel is), as the app's empty and
/// limited states say it, not as an error. While YouTube limits noobify: the limit's
/// own words, what YouTube said, and "Try now". A channel that is gone or has no
/// uploads: just that, as asking again changes nothing. Anything else (offline,
/// YouTube not answering): what happened, what to do, and Try again.
/// True when Try again is clicked.
fn channel_unlisted(ui: &mut Ui, e: &str, at: &str) -> bool {
    let p = pal();
    let service = if at.contains("soundcloud") { "SoundCloud" } else { "YouTube" };
    let limited = crate::limits::is_limit_words(e, service);
    let (headline, advice, detail, retry) = if limited {
        ("Their uploads can't be listed right now".to_owned(), format!("{}.", e.trim_end_matches('.')), None, false)
    } else if e == crate::youtube::CHANNEL_GONE || e == crate::youtube::CHANNEL_EMPTY {
        let (headline, advice) = e.split_once(". ").map_or((e, ""), |(h, a)| (h, a));
        (headline.to_owned(), advice.to_owned(), None, false)
    } else {
        let said = crate::said::said(e, service);
        (said.headline, said.advice, said.detail, true)
    };
    let mut again = false;
    ui.add_space(14.0);
    ui.label(RichText::new(headline).size(15.0));
    if !advice.is_empty() {
        ui.add(Label::new(RichText::new(advice).color(p.dim)).wrap());
    }
    if limited && service == "YouTube" {
        ui.add_space(6.0);
        if let Some(said) = crate::limits::YOUTUBE.said_words() {
            ui.add(Label::new(RichText::new(format!("{said}.")).size(12.0).color(p.dim)).wrap());
        }
        youtube_try_now(ui);
    }
    // Once YouTube answers again, the page can be asked for again.
    let back = limited && !(if service == "YouTube" { &crate::limits::YOUTUBE } else { &crate::limits::SOUNDCLOUD }).limited();
    if retry || back {
        ui.add_space(6.0);
        again = ui.button("Try again").clicked();
    }
    if let Some(raw) = detail {
        let details = ui.add(Label::new(RichText::new("Details").size(11.5).color(p.dim).underline()).sense(Sense::click()));
        if details.on_hover_text(format!("{raw}\n\nClick to copy, for a bug report.")).clicked() {
            ui.ctx().copy_text(raw);
        }
    }
    again
}

/// A quiet "Report" beside an error: true when clicked (the feedback form opens on it).
fn report_link(ui: &mut Ui) -> bool {
    let link = ui.add(Label::new(RichText::new("Report").size(11.5).color(pal().dim).underline()).sense(Sense::click()));
    link.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Tell noobify's developer about this: you see everything before it's sent").clicked()
}

/// "Try now" beside what is said of YouTube limiting noobify: checks at once, at most
/// once a minute, saying "Checking…" and then what it found.
fn youtube_try_now(ui: &mut Ui) {
    let p = pal();
    let yt = &crate::limits::YOUTUBE;
    let can = yt.turn_in() == 0 && yt.check() != Some(crate::limits::Check::Checking);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let button = egui::Button::new(RichText::new("\u{f021}  Try now").size(12.5)).corner_radius(14.0).min_size(vec2(0.0, 26.0));
        if ui.add_enabled(can, button).on_hover_text("Ask YouTube now whether it answers again").on_disabled_hover_text("Checked a moment ago: once a minute at most, so the wait doesn't grow").clicked() {
            yt.try_now();
        }
        let said = youtube_check_said(false);
        if !said.is_empty() {
            ui.add(Label::new(RichText::new(said).size(12.0).color(p.dim)).wrap());
        }
    });
    ui.ctx().request_repaint_after(Duration::from_millis(500));
}

pub(crate) fn pill(ui: &mut Ui, words: &str, on: bool, hint: &str) -> bool {
    pill_enabled(ui, words, on, true, hint, hint).clicked()
}

/// Like `pill`, with an explicit enabled state and separate disabled tooltip, returning
/// the widget `Response` (so dialogs can check focus for `Enter` submission).
pub(crate) fn pill_enabled(ui: &mut Ui, words: &str, on: bool, enabled: bool, hint: &str, disabled_hint: &str) -> egui::Response {
    let p = pal();
    pill_colored(ui, words, on, enabled, p.accent, hint, disabled_hint)
}

/// How wide a `pill` with `words` is drawn (as `pill_colored` sizes it).
pub(crate) fn pill_width(ui: &Ui, words: &str) -> f32 {
    if words.chars().count() == 1 {
        return 28.0;
    }
    let family = egui::TextStyle::Button.resolve(ui.style()).family;
    ui.painter().layout_no_wrap(words.to_owned(), FontId::new(12.0, family), pal().text).size().x + ui.spacing().button_padding.x * 2.0 + 1.0
}

/// Destructive confirmation pill styled with `theme::danger()`.
fn pill_danger(ui: &mut Ui, words: &str, hint: &str) -> bool {
    pill_colored(ui, words, true, true, theme::danger(), hint, hint).clicked()
}

fn pill_colored(ui: &mut Ui, words: &str, on: bool, enabled: bool, tone: Color32, hint: &str, disabled_hint: &str) -> egui::Response {
    let p = pal();
    let family = egui::TextStyle::Button.resolve(ui.style()).family;
    // An icon alone is a round button, the icon's ink on its centre.
    let icon_only = words.chars().count() == 1;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(pill_width(ui, words), 28.0), sense);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), enabled && (resp.hovered() || resp.has_focus()), 0.12);
    let down = if enabled { pressed(ui, &resp) } else { 0.0 };
    let rect = snap(ui, rect).shrink2(vec2(3.0, 2.0) * down);
    let (fill, edge, ink) = if !enabled {
        (p.hover.gamma_multiply(0.45), p.border.gamma_multiply(0.6), p.dim.gamma_multiply(0.55))
    } else if on {
        (tone.lerp_to_gamma(Color32::WHITE, 0.12 * lit - 0.08 * down), tone, p.on(tone))
    } else {
        (p.hover.lerp_to_gamma(tone, 0.18 * lit), p.border.lerp_to_gamma(tone, lit), p.text)
    };
    ui.painter().rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    if icon_only {
        icon_at(ui, rect.center(), words, 12.5 - 0.6 * down, ink);
        let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
        return hover(resp, if enabled { hint } else { disabled_hint });
    }
    let text = ui.painter().layout_no_wrap(words.to_owned(), FontId::new(12.0 - 0.6 * down, family), ink);
    let at = rect.center() - text.size() / 2.0;
    let px = ui.pixels_per_point();
    ui.painter().galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), text, ink);
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    hover(resp, if enabled { hint } else { disabled_hint })
}

/// How far in a control is pressed, from 0 to 1, eased both ways so a click reads
/// as a press and release rather than a flicker.
fn pressed(ui: &Ui, resp: &egui::Response) -> f32 {
    ui.ctx().animate_bool_with_time(resp.id.with("press"), resp.is_pointer_button_down_on(), 0.08)
}

/// What a line of the party view's menu does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum PartyDoes {
    /// Opens the party's settings, in the same panel.
    Settings,
    /// The host leaves: the party carries on with its heir as host.
    HandOver,
    /// A listener leaves.
    Leave,
    /// The host ends it for everyone.
    End,
}

/// A line of the party view's menu.
#[derive(Debug, PartialEq)]
struct PartyItem {
    icon: &'static str,
    words: &'static str,
    hint: String,
    does: PartyDoes,
}

/// The party view's menu (⋯), which has only what is beside the point: for its host,
/// its settings, and leaving it (only with someone in it to carry it on: `heir`, by
/// name; see `along::heir`). A listener has none: nothing is in it. (Ending the
/// party, and a listener's leaving it, are in the view's foot: see `party_foot`.)
fn party_menu(hosting: bool, heir: Option<&str>) -> Vec<PartyItem> {
    let item = |icon, words, hint: &str, does| PartyItem { icon, words, hint: hint.to_owned(), does };
    if !hosting {
        return Vec::new();
    }
    let mut items = vec![item("\u{f013}", "Party settings", "Who can control the party, and who your invite link lets in", PartyDoes::Settings)];
    if let Some(heir) = heir {
        items.push(item("\u{f08b}", "Leave party", &format!("The party carries on without you, with {heir} as its host. The song playing carries on as your own"), PartyDoes::HandOver));
    }
    items
}

/// What the party view's foot does: its host ends the party, a listener leaves it.
fn party_foot(hosting: bool) -> PartyItem {
    if hosting {
        PartyItem { icon: "\u{f011}", words: "End party", hint: "Ends the party for everyone: they go back to their own music".to_owned(), does: PartyDoes::End }
    } else {
        PartyItem { icon: "\u{f08b}", words: "Leave party", hint: "The song playing carries on as your own".to_owned(), does: PartyDoes::Leave }
    }
}

/// Whether ending a party of `party_size` is asked about first (see `end_party_ui`):
/// with anyone else in it, as it ends their listening too. Alone, it ends at once.
fn end_asks_first(party_size: usize) -> bool {
    party_size > 1
}

/// How tall the party view's foot is (see `party_foot_ui`): the room over its
/// hairline, the hairline, the room under it and its button.
const PARTY_FOOT: f32 = 8.0 + 1.0 + 8.0 + 30.0;

/// The party view's foot, under a hairline across the view: one calm button as wide
/// as it, ending the party (quietly in the colour of things that can't be undone) or
/// leaving it. True when clicked.
fn party_foot_ui(ui: &mut Ui, item: &PartyItem) -> bool {
    let p = pal();
    let (foot, _) = ui.allocate_exact_size(vec2(ui.available_width(), PARTY_FOOT), Sense::hover());
    ui.painter().hline(foot.x_range(), foot.top() + 8.5, Stroke::new(1.0, p.border));
    let button = Rect::from_min_max(pos2(foot.left(), foot.bottom() - 30.0), foot.max);
    let resp = ui.interact(button, ui.scope_id().with("party-foot"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || resp.has_focus(), 0.12);
    let (fill, ink, icon_ink) = if item.does == PartyDoes::End {
        let danger = theme::danger();
        (danger.gamma_multiply(0.08 + 0.1 * lit), danger, danger)
    } else {
        (p.hover.gamma_multiply(0.55 + 0.45 * lit), p.text, p.dim)
    };
    ui.painter().rect_filled(button, 8.0, fill);
    // Its icon and its words, together in its middle.
    let words = ui.painter().layout_no_wrap(item.words.to_owned(), FontId::proportional(13.0), ink);
    let left = button.center().x - (20.0 + words.size().x) / 2.0;
    icon_at(ui, pos2(left + 7.0, button.center().y), item.icon, 13.0, icon_ink);
    ui.painter().galley(pos2(left + 20.0, button.center().y - words.size().y / 2.0), words, ink);
    resp.on_hover_text(&item.hint).clicked()
}

/// A party's `list` over the view's foot: the list scrolls in all the room the view
/// has left but the foot's, so the foot (see `party_foot_ui`) is at the view's own
/// foot and in sight however many are in the party. True when the foot was clicked.
fn party_list_over_foot(ui: &mut Ui, salt: impl std::hash::Hash + std::fmt::Debug, foot: &PartyItem, list: impl FnOnce(&mut Ui)) -> bool {
    let over_foot = (ui.available_height() - PARTY_FOOT - ui.spacing().item_spacing.y).max(0.0);
    egui::ScrollArea::vertical().id_salt(salt).max_height(over_foot).auto_shrink([false, false]).show(ui, list);
    party_foot_ui(ui, foot)
}

/// Starting a party, in the party's view before there is one: a name for it, if they
/// like (Enter in it starts the party), and under it the button that starts it, with
/// a line under that saying what it does. `online`: offline no party starts, by the
/// button (which says what it needs) or by Enter. True when one is to be started.
fn party_start_ui(ui: &mut Ui, online: bool) -> bool {
    let entered = party_title_field(ui, "Name it (optional)");
    ui.add_space(10.0);
    let pressed = pill_enabled(ui, "Start party", true, online, "Copies a link to send a friend (on Discord, or anywhere): it shows what the party plays now, and opens noobify to join it", crate::net::NEEDS).clicked();
    ui.add_space(6.0);
    ui.label(RichText::new("Starts the room and copies an invite link").size(12.0).color(pal().dim));
    online && (entered || pressed)
}

/// One line of the party view's menu, its icon in a column as a song's menu has them;
/// ending the party in the colour of things that can't be undone. True when clicked.
fn party_menu_item(ui: &mut Ui, item: &PartyItem) -> bool {
    let colour = if item.does == PartyDoes::End { theme::danger() } else { pal().text };
    let ink = if item.does == PartyDoes::End { colour } else { pal().dim };
    let icon = egui::AtomExt::atom_size(RichText::new(item.icon).size(13.0).color(ink), vec2(18.0, 14.0));
    ui.add(egui::Button::new((icon, RichText::new(item.words).color(colour))).min_size(vec2(ui.available_width(), 26.0))).on_hover_text(&item.hint).clicked()
}

/// The party's settings, its host's to change, in the rows the Settings page has: who
/// may steer it, and who its invite link lets in (with a new link, for the old ones to
/// ask first). What to say once done, if anything.
fn party_settings_ui(ui: &mut Ui) -> Option<String> {
    let p = pal();
    let mut said = None;
    egui::ScrollArea::vertical().id_salt("party-settings").auto_shrink([false, true]).show(ui, |ui| {
        crate::settings::row_wide(ui, "Party name", "Shown to everyone in it, on its invite page and in Discord. Blank: \u{201c}Listening party\u{201d}.", |ui| {
            party_title_field(ui, "Listening party");
        });
        ui.add_space(10.0);
        let open = crate::along::party_open();
        crate::settings::row(ui, "Everyone can control", "Anyone in the party can skip, pause and change the queue.", |ui| {
            if crate::settings::switch(ui, open) {
                crate::along::set_party_open(!open);
            }
        });
        ui.add_space(10.0);
        let straight = crate::along::link_joins_straight();
        crate::settings::row_wide(ui, "Who your invite link lets in", "", |ui| {
            if let Some(i) = crate::settings::choice(ui, &LINK_LETS_IN, usize::from(!straight)) {
                crate::along::set_link_joins_straight(i == 0);
            }
        });
        // A quiet button under the choice, as it is to do with the same link.
        ui.add_space(6.0);
        let icon = egui::AtomExt::atom_size(RichText::new("\u{f021}").size(12.0).color(p.dim), vec2(16.0, 12.0));
        let new_link = ui.add(egui::Button::new((icon, RichText::new("Make a new link").size(12.5).color(p.text))).frame_when_inactive(false)).on_hover_cursor(egui::CursorIcon::PointingHand);
        if new_link.on_hover_text("A new invite link to send: the ones you've shared already ask to join from now on").clicked() {
            crate::along::reset_link();
            said = Some("New invite link made. Links you've already shared will ask first.".to_owned());
        }
        ui.add_space(1.0);
        ui.label(RichText::new("Links you've already shared will ask first.").size(11.5).color(p.dim));
    });
    said
}

/// The party's name, for its host to give or change: one line, 48 characters at most,
/// taken as it is typed (see `along::set_party_title`, which cleans it). While it is
/// being typed in, what was typed stays as it is (a space at its end, say); otherwise
/// it shows the name as it is now. True when Enter was pressed in it.
fn party_title_field(ui: &mut Ui, hint: &str) -> bool {
    let id = egui::Id::unique("party-title-draft");
    let mut draft: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| crate::along::party_title().unwrap_or_default());
    let edit = egui::TextEdit::singleline(&mut draft).hint_text(hint).char_limit(crate::along::MOST_TITLE).desired_width(ui.available_width().min(320.0)).margin(vec2(8.0, 5.0));
    let resp = ui.add(edit).on_hover_text("The party's name: up to 48 characters. Leave it blank for none");
    if resp.changed() {
        crate::along::set_party_title(&draft);
    }
    if resp.has_focus() || resp.changed() {
        ui.data_mut(|d| d.insert_temp(id, draft));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
    }
    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}

/// Who the party's invite link lets in, as its settings word it: straight in (the
/// default), or asking first.
const LINK_LETS_IN: [&str; 2] = ["Anyone with the link", "Ask me first"];

/// `--party-show <what>`, a developer switch for pictures: the party's `what` (`react`:
/// the reaction picker; `menu`: the party view's menu; `settings`: its settings) open
/// as if clicked.
fn party_shows(what: &str) -> bool {
    crate::args::all().skip_while(|a| a != "--party-show").nth(1).as_deref() == Some(what)
}

/// The round button that opens the reaction picker (see `reactions::picker`), lit
/// while it is open.
fn react_button(ui: &mut Ui) -> egui::Response {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), 0.12);
    let down = pressed(ui, &resp);
    let rect = snap(ui, rect).shrink2(vec2(3.0, 2.0) * down);
    let (fill, edge, ink) = if open { (p.accent, p.accent, p.on_accent()) } else { (p.hover.lerp_to_gamma(p.accent, 0.18 * lit), p.border.lerp_to_gamma(p.accent, lit), p.text) };
    ui.painter().rect(rect, rect.height() / 2.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    icon_at(ui, rect.center(), "\u{f118}", 13.0 - 0.6 * down, ink);
    hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), "React: send a heart or an emoji to everyone in the party. Hold one down to send a stream")
}

fn ctl(ui: &mut Ui, icon: &str, size: f32, color: Color32, hint: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let rect = snap(ui, rect);
    paint_ctl(ui, rect, &resp, icon, size, color);
    hover(resp, hint)
}

/// The Sync popover. Lyrics timing (with synced lyrics): Earlier and Later move them
/// 100 ms (500 with Shift, again and again while held), as far as
/// `lyrics::OFFSET_MAX_MS` either way, kept for the song and the audio heard (see
/// `lyrics::offset`). Music video (one that isn't the song's own upload): whose audio
/// plays under it, Auto saying which it chose; and, under the song's audio, where the
/// picture is lined up with it, 50 ms at a time (250 with Shift). What is set for the
/// video is kept for the song (`video::choose`).
/// A switch of sound asked (`revoicing`) is no longer on its way once the player's
/// count of those let go and songs started (`revoices`, see `State::revoices`) moves
/// on from the one last seen: it may be asked again.
fn settle_revoicing(revoicing: &mut Option<(String, bool)>, seen: &mut u64, revoices: u64) {
    if std::mem::replace(seen, revoices) != revoices {
        *revoicing = None;
    }
}

#[cfg(test)]
#[test]
fn a_switch_of_sound_let_go_by_the_player_is_not_waited_on() {
    let (mut revoicing, mut seen) = (None, 4);
    // Asked: while the player's count stands, it is on its way.
    settle_revoicing(&mut revoicing, &mut seen, 4);
    revoicing = Some(("spotify:track:a".to_owned(), true));
    settle_revoicing(&mut revoicing, &mut seen, 4);
    assert!(revoicing.is_some());
    // Let go by the player (not watched as it was due), or the song started again
    // (Repeat, a switch that failed and the song played again): asked afresh.
    settle_revoicing(&mut revoicing, &mut seen, 5);
    assert_eq!((revoicing, seen), (None, 5));
}

/// A song switched to another version (`rematched`: its uri, and whether its load was
/// seen to begin), the song on now (`cur`) and how it plays: the uri, once the new
/// audio has begun to play, whose video and words are asked about afresh.
fn rematch_settled(rematched: &mut Option<(String, bool)>, cur: Option<&str>, loading: bool, playing: bool, pos: u32) -> Option<String> {
    let (uri, begun) = rematched.as_mut()?;
    if cur != Some(uri.as_str()) {
        return None;
    }
    if loading {
        *begun = true;
        return None;
    }
    if *begun && playing && pos > 500 {
        return rematched.take().map(|(uri, _)| uri);
    }
    None
}

/// Lets go of what is known of a song's words (`uri`), on screen, kept and asked for,
/// timed to the record or to its video: they were for the audio it had.
fn forget_words(uri: &str, lyrics: &mut Option<(String, Option<Vec<crate::lyrics::Line>>)>, kept: &mut std::collections::VecDeque<(String, Vec<crate::lyrics::Line>, Vec<(u32, String)>)>, asked: &mut std::collections::HashSet<String>, untimed: &mut std::collections::HashSet<String>, video_none: &mut std::collections::HashSet<String>) {
    let on_video = format!("{uri}{}", crate::LYRICS_ON_VIDEO);
    let of = |key: &str| key == uri || key.starts_with(&on_video);
    if lyrics.as_ref().is_some_and(|(key, _)| of(key)) {
        *lyrics = None;
    }
    kept.retain(|(key, ..)| !of(key));
    asked.retain(|key| !of(key));
    untimed.retain(|key| !of(key));
    video_none.retain(|key| !of(key));
}

#[cfg(test)]
#[test]
fn a_rematched_song_is_settled_once_its_new_audio_plays() {
    let mut rematched = Some(("spotify:track:a".to_owned(), false));
    // Another song on, or the old audio still playing before the load begins: not yet.
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:b"), false, true, 9_000), None);
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:a"), false, true, 9_000), None);
    // Loading the new version, then playing it a moment in: settled, once.
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:a"), true, false, 0), None);
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:a"), false, true, 200), None);
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:a"), false, true, 800).as_deref(), Some("spotify:track:a"));
    assert_eq!(rematched, None);
    assert_eq!(rematch_settled(&mut rematched, Some("spotify:track:a"), false, true, 900), None);
}

#[cfg(test)]
#[test]
fn a_rematched_song_forgets_its_words_and_no_other_songs() {
    let uri = "spotify:track:a";
    let on_video = crate::lyric_key(uri, Some("vid12345678"));
    let other = "spotify:track:ab";
    let line = || vec![(Some(1_000), "words".to_owned())];
    let mut lyrics = Some((on_video.clone(), Some(line())));
    let mut kept: std::collections::VecDeque<_> = [(uri.to_owned(), line(), vec![]), (on_video.clone(), line(), vec![]), (other.to_owned(), line(), vec![])].into();
    let mut asked: std::collections::HashSet<String> = [uri.to_owned(), on_video.clone(), other.to_owned()].into();
    let mut untimed: std::collections::HashSet<String> = [uri.to_owned(), other.to_owned()].into();
    let mut video_none: std::collections::HashSet<String> = [on_video.clone(), crate::lyric_key(other, Some("vid12345678"))].into();
    forget_words(uri, &mut lyrics, &mut kept, &mut asked, &mut untimed, &mut video_none);
    assert!(lyrics.is_none());
    assert_eq!(kept.iter().map(|(k, ..)| k.as_str()).collect::<Vec<_>>(), vec![other]);
    assert_eq!(asked, [other.to_owned()].into());
    assert_eq!(untimed, [other.to_owned()].into());
    assert_eq!(video_none, [crate::lyric_key(other, Some("vid12345678"))].into());
    // Another song's words on screen stay.
    let mut lyrics = Some((other.to_owned(), Some(line())));
    forget_words(uri, &mut lyrics, &mut kept, &mut asked, &mut untimed, &mut video_none);
    assert!(lyrics.is_some());
}

const TOAST_FADE_IN: f32 = 0.18;
const TOAST_FADE_OUT: f32 = 0.35;

/// Smooth fade-in and fade-out opacity in `0.0..=1.0` for a toast at `elapsed` seconds of `ttl`.
pub(crate) fn toast_alpha(elapsed: f32, ttl: f32) -> f32 {
    if elapsed < 0.0 || elapsed >= ttl || ttl <= 0.0 {
        return 0.0;
    }
    let fade_in = (elapsed / TOAST_FADE_IN).clamp(0.0, 1.0);
    let fade_out = ((ttl - elapsed) / TOAST_FADE_OUT).clamp(0.0, 1.0);
    fade_in.min(fade_out)
}

/// Whether a toast `elapsed` seconds old has had its `ttl`: a fresh one (0.0) hasn't.
pub(crate) fn toast_expired(elapsed: f32, ttl: f32) -> bool {
    elapsed >= ttl
}

/// Stamps the floating toast's `height` with this frame's number, for what sits above
/// the player bar to rise over it. The frame is read before `data_mut`: egui's context
/// lock isn't reentrant, so asking the context anything inside that closure hangs.
fn record_toast_height(ctx: &egui::Context, height: f32) {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("toast-h"), (frame, height)));
}

/// Where the toast goes over a page from `left` to `right`: its centre, its bottom and
/// the room it has across. Centred just above the player bar (`bottom`), unless a panel
/// stands there (`over`, "Save to" opened from the bar): then beside the panel, on
/// the side with more room, or above it where neither side has room for a toast.
fn toast_place(left: f32, right: f32, bottom: f32, over: Option<Rect>) -> (f32, f32, f32) {
    let usual = ((left + right) / 2.0, bottom, right - left);
    // (A toast of several lines with its buttons is no taller than this.)
    const TALLEST: f32 = 160.0;
    let Some(over) = over.filter(|o| o.bottom() > bottom - TALLEST && o.top() < bottom && o.right() > left && o.left() < right) else { return usual };
    let (before, after) = (over.left() - 12.0 - left, right - over.right() - 12.0);
    let (from, to) = if after >= before { (over.right() + 12.0, right) } else { (left, over.left() - 12.0) };
    // (As narrow as a toast gets, with its margins: see `toast_width`.)
    if to - from >= 220.0 + 48.0 {
        return ((from + to) / 2.0, bottom, to - from);
    }
    (usual.0, over.top() - 8.0, usual.2)
}

/// Clamped maximum inner width for the floating toast pill.
pub(crate) fn toast_width(span: f32) -> f32 {
    (span - 48.0).clamp(220.0, 520.0)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToastAct {
    Dismiss,
    Undo,
    OpenFolder,
    ExportOriginal,
    Report,
}

/// Renders the elevated floating toast pill at `anchor` (`Align2::CENTER_BOTTOM`, viewport-constrained).
#[allow(clippy::too_many_arguments)]
fn render_floating_toast(ctx: &egui::Context, anchor: egui::Pos2, max_w: f32, alpha: f32, text: &str, has_undo: bool, has_open_folder: bool, has_export_original: bool, has_report: bool) -> (Option<ToastAct>, f32) {
    let p = pal();
    let mut act = None;
    let area = egui::Area::new(egui::Id::unique("app-toast"))
        .order(egui::Order::Foreground)
        .pivot(Align2::CENTER_BOTTOM)
        .fixed_pos(anchor)
        .constrain(true)
        .show(ctx, |ui| {
            ui.set_opacity(alpha);
            let mut frame = popover_frame();
            frame.inner_margin = egui::Margin { left: 18, right: 12, top: 10, bottom: 10 };
            let shown = frame.show(ui, |ui| {
                ui.set_max_width(max_w);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    ui.scope(|ui| {
                        ui.set_max_width((max_w - 30.0).max(120.0));
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.add(Label::new(RichText::new(text).size(13.0).color(p.text)).wrap());
                            if has_undo && ui.link(RichText::new("Undo").size(13.0).strong().color(p.accent2)).clicked() {
                                act = Some(ToastAct::Undo);
                            }
                            if has_open_folder && ui.link(RichText::new("Open folder").size(13.0).strong().color(p.accent2)).clicked() {
                                act = Some(ToastAct::OpenFolder);
                            }
                            if has_export_original && ui.link(RichText::new("Export as Original audio").size(13.0).strong().color(p.accent2)).clicked() {
                                act = Some(ToastAct::ExportOriginal);
                            }
                            // (Quieter than the toast's own actions: a way to tell the
                            // developer, not what the message is about.)
                            if has_report && ui.link(RichText::new("Report").size(12.5).color(p.dim).underline()).on_hover_text("Tell noobify's developer about this: you see everything before it's sent").clicked() {
                                act = Some(ToastAct::Report);
                            }
                        });
                    });
                    if ctl(ui, "\u{f00d}", 11.0, p.dim, "Dismiss").clicked() {
                        act = Some(ToastAct::Dismiss);
                    }
                });
            });
            // Crisp p.accent2 left accent edge inside the elevated popover frame.
            let rect = shown.response.rect;
            let bar = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + 8.0), pos2(rect.left() + 8.5, rect.bottom() - 8.0));
            ui.painter().rect_filled(bar, egui::CornerRadius::same(2), p.accent2);
        });
    (act, area.response.rect.height())
}

/// What the toast says of a song added to the queue (`next`: picked to play next), or
/// nothing when it isn't added. In a listening party only its host steers (`steers`
/// false) Play next is added at the end, as any song is (see `along::ask`), and each
/// member adds only so many (`room`: how many more now, see `along::room_to_add`).
pub(crate) fn queued_words(next: bool, steers: bool, room: Option<usize>) -> Option<&'static str> {
    (room != Some(0)).then_some(if next && steers { "Playing next" } else { "Added to queue" })
}

/// What the repeat button and its key turn repeat to from `repeat`: off, all, this
/// song, round again. Nothing for a guest of a listening party, whose host controls
/// repeat: their own stays as it was, and works again once they leave.
pub(crate) fn repeat_after(repeat: Repeat, guest: bool) -> Option<Repeat> {
    (!guest).then_some(match repeat {
        Repeat::Off => Repeat::All,
        Repeat::All => Repeat::Track,
        Repeat::Track => Repeat::Off,
    })
}

pub(crate) fn ctl_at(ui: &Ui, rect: Rect, id: &str, icon: &str, size: f32, color: Color32, hint: &str) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    paint_ctl(ui, rect, &resp, icon, size, color);
    hover(resp, hint)
}

#[derive(Clone, Copy, PartialEq)]
enum PlayGlyph {
    Play,
    Pause,
    Loading,
}

/// Paints the accent play/pause button. The glyph is drawn as shapes rather than
/// font icons, so its edges stay sharp and it sits exactly in the middle.
fn paint_play(ui: &Ui, rect: Rect, resp: &egui::Response, glyph: PlayGlyph) {
    let p = pal();
    let down = pressed(ui, resp);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered(), 0.12);
    let rect = snap(ui, rect).shrink(1.5 * down);
    let fill = p.accent.lerp_to_gamma(Color32::WHITE, 0.14 * lit * (1.0 - down)).gamma_multiply(1.0 - 0.18 * down);
    ui.painter().rect_filled(rect, 7.0, fill);
    // Thin light rim on top of the fill gives the button a defined edge.
    ui.painter().rect_stroke(rect, 7.0, Stroke::new(1.0, Color32::WHITE.gamma_multiply(0.28)), egui::StrokeKind::Inside);
    let c = rect.center();
    let s = rect.height() * 0.17;
    if glyph == PlayGlyph::Loading {
        return egui::Spinner::new().color(p.on_accent()).paint_at(ui, Rect::from_center_size(c, vec2(s * 2.6, s * 2.6)));
    }
    // Play and pause turn into each other: one shrinks and fades as the other grows in.
    let t = ui.ctx().animate_bool_with_time(resp.id.with("glyph"), glyph == PlayGlyph::Pause, 0.14);
    if t < 1.0 {
        // Shifted right so the triangle's visual weight is centred.
        let k = s * (1.0 - 0.35 * t);
        let points = vec![pos2(c.x - k * 0.72, c.y - k), pos2(c.x + k * 1.08, c.y), pos2(c.x - k * 0.72, c.y + k)];
        ui.painter().add(egui::Shape::convex_polygon(points, p.on_accent().gamma_multiply(1.0 - t), Stroke::NONE));
    }
    if t > 0.0 {
        let k = s * (0.65 + 0.35 * t);
        for dx in [-k * 0.62, k * 0.62] {
            let bar = Rect::from_center_size(pos2(c.x + dx, c.y), vec2(k * 0.62, k * 2.0));
            ui.painter().rect_filled(bar, 1.0, p.on_accent().gamma_multiply(t));
        }
    }
}

/// The accent play button, laid out by the surrounding `ui`.
fn play_button(ui: &mut Ui, hint: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click());
    let rect = snap(ui, rect);
    paint_play(ui, rect, &resp, PlayGlyph::Play);
    hover(resp, hint).clicked()
}

/// A tooltip. A hint made by `keys::hint` ("words\tkeys") shows its keys after the
/// words as small key caps, so shortcuts are learned where the mouse already is.
pub(crate) fn hover(resp: egui::Response, hint: &str) -> egui::Response {
    // Not over the button's own menu while it is open: the menu says it already.
    if popup_open_for(&resp) {
        return resp;
    }
    match hint.split_once('\t') {
        None => resp.on_hover_text(hint),
        Some((what, keys)) => resp.on_hover_ui(|ui| {
            ui.horizontal(|ui| {
                ui.label(what);
                ui.add_space(6.0);
                let caps = caps(ui.painter(), keys, 1.0);
                let width = caps.iter().map(|(_, w)| w + 3.0).sum::<f32>() - 3.0;
                let (rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
                keycaps(ui.painter(), rect.right_center(), keys, 1.0);
            });
        }),
    }
}

/// Each key of "Ctrl+K" laid out for a cap, with the cap's width.
fn caps(painter: &egui::Painter, keys: &str, alpha: f32) -> Vec<(std::sync::Arc<egui::Galley>, f32)> {
    keys.split('+')
        .map(|key| {
            let galley = painter.layout_no_wrap(key.to_owned(), FontId::proportional(11.0), pal().dim.gamma_multiply(alpha));
            let w = (galley.size().x + 10.0).max(18.0);
            (galley, w)
        })
        .collect()
}

/// Keys as small caps, "Ctrl+K" as two, ending at `right`. Gives their width.
fn keycaps(painter: &egui::Painter, right: egui::Pos2, keys: &str, alpha: f32) -> f32 {
    let p = pal();
    let caps = caps(painter, keys, alpha);
    let width = caps_w(&caps);
    let mut x = right.x - width;
    for (galley, w) in caps {
        let cap = Rect::from_min_size(pos2(x, right.y - 9.0), vec2(w, 18.0));
        painter.rect_filled(cap, 4.0, p.hover.gamma_multiply(alpha));
        painter.rect_stroke(cap, 4.0, Stroke::new(1.0, p.border.gamma_multiply(alpha)), egui::StrokeKind::Inside);
        painter.galley(cap.center() - galley.size() / 2.0, galley, p.dim);
        x += w + 3.0;
    }
    width
}

/// How wide `keycaps` draws `keys`.
fn keycaps_w(painter: &egui::Painter, keys: &str) -> f32 {
    caps_w(&caps(painter, keys, 1.0))
}

fn caps_w(caps: &[(std::sync::Arc<egui::Galley>, f32)]) -> f32 {
    caps.iter().map(|(_, w)| w + 3.0).sum::<f32>() - 3.0
}

/// The song table's columns in a table `width` wide (`dated`: it has a date-added
/// column to show): whether the album column is shown, how wide the date's is (0
/// when it is not), and the columns' edges: number, title (with artist beneath),
/// album, date added, the heart, duration, and the ⋯ of everything else. A narrow
/// table gives the album column's room to the titles, and before that the date's (a
/// playlist's) to both.
fn track_columns(width: f32, dated: bool) -> (bool, f32, [f32; 8]) {
    let with_album = width >= 540.0;
    let date_w = if dated && width >= 760.0 { 128.0 } else { 0.0 };
    let flex = (width - 44.0 - 126.0 - date_w).max(100.0);
    let date_at = width - 154.0 - date_w;
    (with_album, date_w, [0.0, 44.0, if with_album { 44.0 + flex * 0.6 } else { date_at }, date_at, width - 154.0, width - 90.0, width - 30.0, width])
}

/// `track_columns` for a list that has no album column at any width (an album's own
/// page, where each row named the album in the page's title again): its room is the
/// titles', as in a narrow table.
fn without_album((_, date_w, mut cols): (bool, f32, [f32; 8])) -> (bool, f32, [f32; 8]) {
    cols[2] = cols[3];
    (false, date_w, cols)
}

/// The least room an album's name keeps in its column beside the tag that says where
/// the song is from, and the tag's width as its dot alone.
const ALBUM_MIN: f32 = 96.0;
const TAG_DOT: f32 = 24.0;

/// How wide the tag saying where a song is from is drawn at the end of an album
/// column `column` wide, when its name needs `full`: all of it while the album's
/// name keeps a fair width beside it, else its dot alone.
fn source_tag_w(column: f32, full: f32) -> f32 {
    if column - full - 8.0 >= ALBUM_MIN { full } else { TAG_DOT.min(full) }
}

#[cfg(test)]
mod album_column_tests {
    use super::*;

    /// An album's own page has no Album column, however wide: the titles have its
    /// room, and every other column is where it was.
    #[test]
    fn an_albums_own_page_has_no_album_column() {
        for width in [500.0, 540.0, 760.0, 1000.0, 1400.0] {
            for dated in [false, true] {
                let (_, date_w, cols) = track_columns(width, dated);
                let (with_album, date_w_now, now) = without_album(track_columns(width, dated));
                assert!(!with_album, "{width}");
                assert_eq!(date_w_now, date_w);
                // The title's column runs to where the date's (or the heart's) starts.
                assert_eq!(now[2], cols[3], "{width}");
                assert_eq!((now[..2].to_vec(), now[3..].to_vec()), (cols[..2].to_vec(), cols[3..].to_vec()), "{width}");
                // (As a narrow table already was.)
                if width < 540.0 {
                    assert_eq!(now, cols);
                }
            }
        }
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("let one_album = matches!(self.nav, Some(Nav::Album(_))) || self.page.label == \"album\";"));
    }

    /// The album cell in a table `width` wide, as `track_rows` cuts it from its column.
    fn album_cell(width: f32, dated: bool) -> Option<f32> {
        let (with_album, _, cols) = track_columns(width, dated);
        with_album.then(|| (cols[3] - 8.0) - (cols[2] + 10.0))
    }

    #[test]
    fn an_albums_name_keeps_a_fair_width_beside_where_the_song_is_from() {
        // "SoundCloud" at 11.5 px is some 65 wide: 95 with the tag's dot and padding.
        // In a window 900 to 1280 wide the table is some 600 to 900, and the tag took
        // that from an album column of 126 to 195: at 600 the album's name was left
        // 23 ("Nig…").
        let full = 95.0;
        assert!(album_cell(600.0, true).unwrap() - full - 8.0 < 30.0);
        for dated in [false, true] {
            for width in (540..=1600).step_by(4) {
                let column = album_cell(width as f32, dated).unwrap();
                for full in [58.0, 72.0, 95.0] {
                    let tag = source_tag_w(column, full);
                    let album = column - tag - 8.0;
                    // A fair width beside the tag's name, or all the column but the
                    // tag's dot: 70 in the narrowest table that shows albums at all.
                    assert!(album >= ALBUM_MIN.min(column - TAG_DOT - 8.0) && album >= 70.0, "width {width} dated {dated}: the album's name has {album}");
                    assert!(width < 608 || album >= ALBUM_MIN, "width {width} dated {dated}: the album's name has {album}");
                    // The tag is whole or its dot, never part of its name.
                    assert!(tag == full || tag == TAG_DOT, "width {width}: {tag}");
                }
            }
        }
        // Where there is room for both, the tag says its name as before.
        assert_eq!(source_tag_w(album_cell(1000.0, true).unwrap(), 95.0), 95.0);
        assert_eq!(source_tag_w(album_cell(1000.0, false).unwrap(), 95.0), 95.0);
        // The columns themselves are where they were.
        assert_eq!(track_columns(1000.0, true), (true, 128.0, [0.0, 44.0, 44.0 + 702.0 * 0.6, 718.0, 846.0, 910.0, 970.0, 1000.0]));
        assert_eq!(track_columns(500.0, true), (false, 0.0, [0.0, 44.0, 346.0, 346.0, 346.0, 410.0, 470.0, 500.0]));
    }
}

/// Paints the song table, drawing only the rows currently scrolled into view.
/// The listener's mark: the first letter of their name on a disc of the accent colour.
fn avatar(ui: &Ui, rect: Rect, name: &str) {
    let p = pal();
    let letter: String = name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    ui.painter().circle_filled(rect.center(), rect.width() / 2.0, p.accent);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::new(rect.width() * 0.5, theme::bold()), initial_ink(&p));
}

/// The ink of the letter on someone's mark (the accent's fill): the accent's own, held
/// to read at 4.5:1 at least (the letter is small; it was 3.94:1 on some themes).
pub(crate) fn initial_ink(p: &theme::Palette) -> Color32 {
    theme::reads_on(p.on_accent(), p.accent.to_opaque(), theme::TEXT_CONTRAST)
}

/// Copies the link that invites a friend to the party (starting one, as its host, if
/// need be), and says what happens next. `hosting`: the party is this noobify's own.
fn invite(ctx: &egui::Context, hosting: bool) -> String {
    // (The party first: the room is held from now, before its door goes out.)
    if hosting {
        crate::along::start_party();
    }
    let Some(link) = crate::discord::invite_link() else {
        return "Couldn't make an invite link just now: try again in a moment".to_owned();
    };
    ctx.copy_text(link);
    match (hosting, crate::along::link_joins_straight()) {
        (true, true) => "Invite link copied. Send it to a friend: it opens noobify, and they join straight in".to_owned(),
        (true, false) => "Invite link copied. Send it to a friend: they ask to join, and you let them in".to_owned(),
        (false, _) => "Invite link copied. Your friend asks to join, and the host lets them in".to_owned(),
    }
}

/// One of a listening party: their picture (or letter), their name, a crown for the
/// host, and under it what they say of how the song plays for them. `removable`: the
/// host's own list, where a right click or the row's ⋯ puts someone out.
fn member_row(ui: &mut Ui, m: &crate::along::Member, host: bool, you: bool, removable: bool) {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    // Their listening stats, by a click on their row or their picture, or a right
    // click (see `member_stats`).
    crate::member_stats::row_drawn(ui.ctx(), &m.id, rect);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, p.hover);
    }
    let menu = |ui: &mut Ui| {
        crate::member_stats::menu_item(ui, m, you);
        if !removable {
            return;
        }
        ui.separator();
        if danger_button(ui, "Remove from party").on_hover_text("They stop hearing your music. They can ask to join again").clicked() {
            crate::along::remove(&m.id, false);
            ui.close();
        }
        if danger_button(ui, "Block for this party").on_hover_text("They stop hearing your music, and asks to join by this name are turned down until the party ends").clicked() {
            crate::along::remove(&m.id, true);
            ui.close();
        }
    };
    if removable {
        let more = Rect::from_center_size(pos2(rect.right() - 12.0, rect.center().y), vec2(22.0, 22.0));
        let button = ctl_at(ui, more, &format!("member-more-{}", m.id), crate::songs::MORE, 13.0, p.dim, "Their listening stats, or remove them from the party");
        right_popover(&button).show(menu);
    }
    crate::entity_menu::context(&resp, menu);
    let mark = Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(32.0, 32.0));
    let pic = ui.interact(mark, ui.scope_id().with(("member-face", &m.id)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    if pic.clicked() || resp.clicked() {
        crate::member_stats::open(ui.ctx(), m);
    }
    face(ui, mark, &m.name, crate::along::face(&m.id).as_ref());
    let left = mark.right() + 10.0;
    let (name_y, status_y) = if m.status.is_empty() { (rect.center().y, 0.0) } else { (rect.center().y - 8.0, rect.center().y + 9.0) };
    let font = FontId::proportional(14.0);
    let mut name = m.name.clone();
    if you {
        name.push_str(" (you)");
    }
    // The crown after the name, which is cut short to leave it room.
    let crown_w = if host { 20.0 } else { 0.0 };
    let more_w = member_more_w(removable);
    let room = (rect.right() - left - crown_w - 4.0 - more_w).max(20.0);
    let text = Rect::from_min_size(pos2(left, name_y - 10.0), vec2(room, 20.0));
    text_in(ui, text, &name, 14.0, p.text);
    if host {
        let w = ui.painter().layout_no_wrap(name, font, p.text).size().x.min(room);
        ui.painter().text(pos2(left + w + 6.0, name_y), Align2::LEFT_CENTER, "\u{f01a5}", FontId::proportional(14.0), p.accent2);
    }
    if !m.status.is_empty() {
        // (Short of the host's ⋯ too, as the name is: it ran under it.)
        text_in(ui, Rect::from_min_size(pos2(left, status_y - 8.0), vec2((rect.right() - left - more_w).max(20.0), 16.0)), &m.status, 12.0, p.dim);
    }
    let what = if host { "the party's host: what they play, everyone hears" } else { "listening along" };
    let hover = match crate::along::status_in_full(&m.status) {
        Some(state) => format!("{}, {what}: {state}", m.name),
        None => format!("{}, {what}", m.name),
    };
    resp.on_hover_text(hover);
}

/// The room the host's ⋯ takes at the end of a member's row (`removable`: it is there).
fn member_more_w(removable: bool) -> f32 {
    if removable { 28.0 } else { 0.0 }
}

/// The row under a party's list that invites someone, drawn as one more in the list.
fn invite_row(ui: &mut Ui, words: &str) -> bool {
    let p = pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, p.hover);
    }
    let ink = if resp.hovered() { p.text } else { p.dim };
    let c = pos2(rect.left() + 21.0, rect.center().y);
    ui.painter().circle_stroke(c, 15.5, Stroke::new(1.0, p.border.lerp_to_gamma(p.accent, if resp.hovered() { 0.6 } else { 0.0 })));
    icon_at(ui, c, "+", 16.0, ink);
    ui.painter().text(pos2(c.x + 26.0, rect.center().y), Align2::LEFT_CENTER, words, FontId::proportional(14.0), ink);
    resp.on_hover_text("Copies a link to send a friend (on Discord, or anywhere): it shows what the party plays now, and opens noobify to join it").clicked()
}

/// Smart shuffle's mark: on its button, and on each song it mixed into the queue.
pub(crate) const SPARKLE: &str = "\u{f0674}";

/// A song smart shuffle mixed into the queue: a sparkle on the top right corner of
/// its cover (`art`), saying so on hover.
fn suggested_mark(ui: &Ui, art: Rect) {
    let p = pal();
    let mark = Rect::from_center_size(pos2(art.right() - 2.0, art.top() + 2.0), vec2(16.0, 16.0));
    ui.painter().circle_filled(mark.center(), 9.0, p.tile);
    icon_at(ui, mark.center(), SPARKLE, 11.0, p.accent);
    ui.interact(mark, ui.scope_id().with(("suggested", art.min.y as i32)), Sense::hover()).on_hover_text("Suggested by smart shuffle");
}

/// Who in a party picked a song, as its pill says it: "picked by you", "picked by Ana",
/// and the mark (picture or letter) of the one it names.
pub(crate) struct Picker {
    pub words: String,
    /// Their name and id in the party, for their mark; none for someone no longer there.
    who: Option<(String, String)>,
}

/// Who `by` (an id in the party, see `along::added_by`) is to `party`, for a pill.
/// (By the id they go by now, or by who they are in the party: one whose songs were
/// queued as its host before it handed the party on, see `along::take_over`.)
pub(crate) fn picker(by: &str, party: &crate::along::Party) -> Picker {
    let who = if by == party.host.id { Some(&party.host) } else { std::iter::once(&party.host).chain(&party.members).find(|m| m.id == by || (!m.who.is_empty() && m.who == by)) };
    let words = match who {
        _ if by == party.me || who.is_some_and(|m| m.id == party.me) => "picked by you".to_owned(),
        Some(m) => format!("picked by {}", m.name),
        None => "picked by someone who left".to_owned(),
    };
    Picker { words, who: who.map(|m| (m.name.clone(), m.id.clone())) }
}

/// A "picked by" pill, its right end at `right` (centred on its height), `most` wide at
/// most (the name cut short to fit, in full on hover). Where it was drawn.
fn picker_pill(ui: &Ui, right: egui::Pos2, most: f32, picker: &Picker, salt: impl std::hash::Hash + std::fmt::Debug) -> Rect {
    let p = pal();
    let font = FontId::proportional(11.0);
    let side = 14.0;
    let pad = 7.0;
    let width = (ui.painter().layout_no_wrap(picker.words.clone(), font.clone(), p.text).size().x + side + 5.0 + 2.0 * pad - 2.0).min(most.max(side + 2.0 * pad));
    let rect = Rect::from_min_max(pos2(right.x - width, right.y - 9.0), pos2(right.x, right.y + 9.0));
    ui.painter().rect_filled(rect, 9.0, p.accent.gamma_multiply(0.16));
    ui.painter().rect_stroke(rect, 9.0, Stroke::new(1.0, p.accent.gamma_multiply(0.3)), egui::StrokeKind::Inside);
    let mark = Rect::from_center_size(pos2(rect.left() + pad - 3.0 + side / 2.0, rect.center().y), vec2(side, side));
    match &picker.who {
        Some((name, id)) => face(ui, mark, name, crate::along::face(id).as_ref()),
        None => avatar(ui, mark, "?"),
    }
    let words = Rect::from_min_max(pos2(mark.right() + 5.0, rect.top()), pos2(rect.right() - pad + 2.0, rect.bottom()));
    let (_, cut) = line_in(ui, words, &picker.words, font, if p.light() { p.text } else { p.text.gamma_multiply(0.9) });
    let hover = ui.interact(rect, ui.scope_id().with(salt), Sense::hover());
    if cut {
        hover.on_hover_text(&picker.words);
    }
    rect
}

/// Someone's mark: their picture, round, when they have one (see `profile`); else the
/// first letter of their name (`avatar`).
pub(crate) fn face(ui: &Ui, rect: Rect, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>) {
    avatar(ui, rect, name);
    if let Some(pic) = pic {
        egui::Image::new(picture_uri(ui.ctx(), pic)).corner_radius((rect.width() / 2.0) as u8).paint_at(ui, rect);
    }
}

/// How dark the veil over a picture that can be changed is, while it is pointed at:
/// dark enough for the white pencil to read on any picture.
pub(crate) const FACE_VEIL: u8 = 150;

/// The listener's own mark as a button that changes their picture: `face`, and while
/// it is pointed at a round dark veil with a pencil in its middle, and what a click
/// does said beside it. (The veil is drawn inside `rect` only.)
pub(crate) fn face_button(ui: &Ui, rect: Rect, salt: &str, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>) -> egui::Response {
    let rect = snap(ui, rect);
    let resp = ui.interact(rect, ui.scope_id().with(salt), Sense::click());
    face(ui, rect, name, pic);
    if resp.hovered() {
        ui.painter_at(rect).circle_filled(rect.center(), rect.width() / 2.0, Color32::from_black_alpha(FACE_VEIL));
        icon_at(ui, rect.center(), "\u{f040}", (rect.width() * 0.36).clamp(12.0, 18.0), Color32::WHITE);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Change picture")
}

/// The head of the account menu, as two buttons that never overlap.
pub(crate) struct AccountHead {
    /// The listener's mark: a click changes their picture.
    pub(crate) avatar: egui::Response,
    /// Their name and Spotify's state beside it: a click opens their profile in Settings.
    pub(crate) profile: egui::Response,
}

/// How large the mark at the head of the account menu is.
const HEAD_FACE: f32 = 34.0;

/// The head of the account menu: the listener's mark (a click changes the picture),
/// and beside it, a button of its own, their name over whether Spotify is connected
/// (a click opens their profile in Settings; a small arrow says so while it is
/// pointed at). The two take separate room, a gap between them, so a click is only
/// ever one of them.
pub(crate) fn account_head(ui: &mut Ui, name: &str, pic: Option<&std::sync::Arc<Vec<u8>>>, spotify: bool) -> AccountHead {
    let p = pal();
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEAD_FACE + 6.0), Sense::hover());
    let row = snap(ui, row);
    let mark = Rect::from_center_size(pos2(row.left() + HEAD_FACE / 2.0, row.center().y), vec2(HEAD_FACE, HEAD_FACE));
    let rest = Rect::from_min_max(pos2(mark.right() + 4.0, row.top()), row.max);
    let profile = ui.interact(rest, ui.scope_id().with("account profile"), Sense::click());
    if profile.hovered() {
        ui.painter().rect_filled(rest, 8.0, p.hover);
        icon_at(ui, pos2(rest.right() - 11.0, rest.center().y), "\u{f105}", 13.0, p.dim);
    }
    // (Painted, not labels: a label's words can be picked out with the pointer, and
    // would take the click.)
    let words = Rect::from_min_max(pos2(rest.left() + 6.0, rest.top() + 3.0), pos2(rest.right() - 22.0, rest.bottom() - 3.0));
    let (upper, lower) = words.split_top_bottom_at_fraction(0.54);
    line_in(ui, upper, name, egui::TextStyle::Body.resolve(ui.style()), p.text);
    let (dot, said) = if spotify { (theme::place_colour("Spotify"), "Spotify connected") } else { (p.dim, "Spotify not connected") };
    line_in(ui, lower, &format!("\u{25cf} {said}"), FontId::proportional(11.5), dot);
    let profile = profile.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Edit profile");
    let avatar = face_button(ui, mark, "account avatar", name, pic);
    AccountHead { avatar, profile }
}

/// The account menu's head is two buttons side by side that share no room: a click on
/// the mark is the picture's alone, a click on the name beside it the profile's
/// alone, and pointing at one never lights the other.
#[cfg(test)]
#[test]
fn the_account_menus_head_is_two_buttons_that_never_overlap() {
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
    // A frame with the pointer at `at`, pressed or let go there when asked: what was
    // clicked and what was pointed at, (the mark, the name), and where they were.
    let mut frame_nr = 0;
    let mut frame = |at: egui::Pos2, button: Option<bool>| {
        let mut events = vec![egui::Event::PointerMoved(at)];
        if let Some(pressed) = button {
            events.push(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        }
        frame_nr += 1;
        let input = egui::RawInput { events, screen_rect: Some(screen), time: Some(frame_nr as f64 * 0.05), ..Default::default() };
        let mut seen = None;
        let mut out = ctx.run_ui(input, |ui| {
            ui.set_width(236.0);
            let head = account_head(ui, "A listener with quite a long name to show", None, true);
            seen = Some(((head.avatar.clicked(), head.profile.clicked()), (head.avatar.hovered(), head.profile.hovered()), (head.avatar.rect, head.profile.rect)));
        });
        out.textures_delta.clear();
        seen.unwrap()
    };
    let (_, _, (mark, name)) = frame(pos2(390.0, 290.0), None);
    assert!(!mark.intersects(name), "the mark {mark:?} and the name {name:?} share room");
    assert!(name.left() > mark.right(), "{mark:?} {name:?}");
    assert!((mark.width() - 34.0).abs() <= 0.5 && (mark.height() - 34.0).abs() <= 0.5, "{mark:?}");
    assert!((mark.center().y - name.center().y).abs() <= 0.5, "{mark:?} {name:?}");
    // On the mark, its middle and just inside each edge: the picture's.
    for at in [mark.center(), mark.right_center() - vec2(1.0, 0.0), mark.left_center() + vec2(1.0, 0.0)] {
        frame(at, None);
        assert_eq!(frame(at, None).1, (true, false), "pointing at {at:?}");
        frame(at, Some(true));
        assert_eq!(frame(at, Some(false)).0, (true, false), "a click at {at:?}");
    }
    // On the name, its middle and just inside each edge: the profile's.
    for at in [name.center(), name.left_center() + vec2(1.0, 0.0), name.right_center() - vec2(1.0, 0.0)] {
        frame(at, None);
        assert_eq!(frame(at, None).1, (false, true), "pointing at {at:?}");
        frame(at, Some(true));
        assert_eq!(frame(at, Some(false)).0, (false, true), "a click at {at:?}");
    }
    // In the gap between the two (egui gives a click just off a button to the nearest
    // one): never both. Off the head: neither's.
    let gap = pos2((mark.right() + name.left()) / 2.0, mark.center().y);
    frame(gap, None);
    let pointed = frame(gap, None).1;
    assert!(!(pointed.0 && pointed.1), "pointing at the gap lights both");
    frame(gap, Some(true));
    let clicked = frame(gap, Some(false)).0;
    assert!(!(clicked.0 && clicked.1), "a click in the gap is both's");
    let off = pos2(390.0, 290.0);
    frame(off, None);
    assert_eq!(frame(off, None).1, (false, false), "pointing off the head");
    frame(off, Some(true));
    assert_eq!(frame(off, Some(false)).0, (false, false), "a click off the head");
    // Pressed on one and let go on the other is no click of either.
    frame(mark.center(), Some(true));
    assert_eq!(frame(name.center(), Some(false)).0, (false, false));
}

/// The veil over a picture that can be changed is dark enough for its white pencil,
/// and is drawn inside the picture's own room: on the profile card's and the account
/// menu's alike, as both are `face_button`.
#[cfg(test)]
#[test]
fn a_picture_that_can_be_changed_is_veiled_while_pointed_at() {
    const { assert!(FACE_VEIL >= 145) };
    let ctx = egui::Context::default();
    let rect = Rect::from_min_size(pos2(20.0, 20.0), vec2(52.0, 52.0));
    let mut time = 0.0;
    for (at, veiled) in [(rect.center(), true), (pos2(200.0, 200.0), false)] {
        let mut shapes = Vec::new();
        for n in 0..3 {
            time += 0.05;
            let input = egui::RawInput { events: vec![egui::Event::PointerMoved(at)], screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0))), time: Some(time), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| {
                assert_eq!(face_button(ui, rect, "face", "Kim", None).hovered(), n > 0 && veiled);
            });
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        // The veil: a black circle over the whole picture, clipped to it.
        let veil = shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Circle(c) if c.fill == Color32::from_black_alpha(FACE_VEIL) => Some((c.center, c.radius, s.clip_rect)),
            _ => None,
        });
        match veil {
            Some((center, radius, clip)) => {
                assert!(veiled, "veiled though not pointed at");
                assert!((center - rect.center()).length() <= 0.5 && (radius - 26.0).abs() <= 0.5, "{center:?} {radius}");
                assert!(rect.expand(0.5).contains_rect(clip), "the veil is clipped to {clip:?}, past {rect:?}");
            }
            None => assert!(!veiled, "pointed at, and not veiled"),
        }
    }
}

/// Where egui finds a picture given as bytes: named by what is in it, so a new picture
/// is a new name (and the old one isn't shown for it), and handed to egui once.
fn picture_uri(ctx: &egui::Context, pic: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    pic.hash(&mut h);
    let uri = format!("bytes://face-{:016x}.jpg", h.finish());
    static GIVEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let mut given = GIVEN.lock().unwrap();
    if !given.contains(&uri) {
        // (A party's pictures come and go: the oldest are let go of.)
        if given.len() >= 64 {
            let old = given.remove(0);
            ctx.forget_image(&old);
        }
        given.push(uri.clone());
        ctx.include_bytes(uri.clone(), pic.to_vec());
    }
    uri
}

/// The account chip at the right of the title bar: the mark, the name and a small
/// arrow that says it opens.
/// How far the account chip's mark is from its left edge.
const CHIP_PAD: f32 = 6.0;

/// The account chip's width for `name`.
fn profile_chip_w(ui: &Ui, name: &str) -> f32 {
    let label = ui.painter().layout_no_wrap(name.to_owned(), FontId::proportional(13.5), pal().text);
    CHIP_PAD + 22.0 + 8.0 + label.size().x.min(140.0) + 6.0 + 10.0 + 6.0
}

fn profile_chip(ui: &mut Ui, name: &str) -> egui::Response {
    let p = pal();
    let font = FontId::proportional(13.5);
    let label = ui.painter().layout_no_wrap(name.to_owned(), font.clone(), p.text);
    let w = profile_chip_w(ui, name);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
    let rect = snap(ui, rect);
    let hot = resp.hovered() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    if hot {
        ui.painter().rect_filled(rect, 15.0, p.hover);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    face(ui, Rect::from_center_size(pos2(rect.left() + 6.0 + 11.0, rect.center().y), vec2(22.0, 22.0)), name, crate::profile::picture().as_ref());
    let text = Rect::from_min_size(pos2(rect.left() + 36.0, rect.center().y - label.size().y / 2.0), vec2(label.size().x.min(140.0), label.size().y));
    ui.painter().with_clip_rect(text).galley(text.min, label, p.text);
    icon_at(ui, pos2(rect.right() - 11.0, rect.center().y), "\u{f107}", 12.0, if hot { p.text } else { p.dim });
    hover(resp, "Your stats, Settings and Spotify")
}

/// A page's round ⋯ button (its menu opens from it): ringed softly, filled on
/// hover and while its menu is open.
fn round_more(ui: &mut Ui, id: &str, hint: &str) -> egui::Response {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let rect = snap(ui, rect);
    let open = popup_open_for(&resp);
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || open, 0.12);
    ui.painter().circle(rect.center(), rect.width() / 2.0 - 1.0, p.hover.gamma_multiply(lit), Stroke::new(1.0, p.border.lerp_to_gamma(p.text, 0.25 * lit)));
    icon_at(ui, rect.center(), crate::songs::MORE, 14.0, p.dim.lerp_to_gamma(p.text, lit));
    hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), hint)
}

/// A menu item that can't be taken back (deleting, putting someone out), in the
/// colour that says so.
fn danger_button(ui: &mut Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(theme::danger())))
}

/// The `+` that saves a whole page to a playlist: a menu that a click inside (its find
/// box, the box's `×`, its scrollbar) leaves open; picking a playlist closes it itself.
fn playlist_picker(resp: &egui::Response) -> egui::Popup<'static> {
    egui::Popup::menu(resp).gap(6.0).frame(popover_frame()).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
}

/// A popover opened from a button at the window's right edge (the account, the
/// theme, a party member's ⋯, Share): its right edge under the button's, in the
/// shared elevated card, flipping above or left only where there's no room.
fn right_popover(resp: &egui::Response) -> egui::Popup<'static> {
    egui::Popup::menu(resp)
        .align(egui::RectAlign::BOTTOM_END)
        .align_alternatives(&[egui::RectAlign::BOTTOM_START, egui::RectAlign::TOP_END, egui::RectAlign::TOP_START])
        .gap(6.0)
        .frame(popover_frame())
}

/// The kinds of file a song can be saved as: 0 MP3, 1 WAV.
/// Where it goes is asked once one is picked.
fn export_choices(ui: &mut Ui) -> Option<u8> {
    let mut picked = None;
    let kinds = [
        ("WAV \u{b7} Lossless 24-bit", 1, "The source audio decoded once, 24-bit at its own sample rate: drops straight into a DAW or sampler"),
        ("MP3 \u{b7} 320 kbps", 0, "320 kbps, small and plays anywhere; packed a second time, so a touch below the WAV"),
    ];
    ui.set_min_width(170.0);
    for (name, kind, hint) in kinds {
        if ui.button(name).on_hover_text(hint).clicked() {
            picked = Some(kind);
            ui.close();
        }
    }
    picked
}

/// Who the page's Follow, Artist radio and "Not the same artist" are about: (their id,
/// what kind the library says they are). An artist by their id; a YouTube channel or
/// SoundCloud profile by its own link, once its page has said it. None until there is
/// an id to go by: an artist's page opened by name alone has none while it is being
/// found (see `crate::promoted`), and acting on the empty one followed, split and
/// tuned in to nobody.
fn followable(nav: Option<&Nav>, page: &crate::Page) -> Option<(String, &'static str)> {
    match nav? {
        Nav::Artist(c) if !c.channel() && !c.id.is_empty() => Some((c.id.clone(), "Artist")),
        Nav::Artist(ArtistRef::Channel(_)) if page.link.starts_with("https://") => Some((page.link.clone(), if page.link.contains("//soundcloud.com/") { "SoundCloud" } else { "YouTube channel" })),
        _ => None,
    }
}

/// Who Follow and Artist radio mean on a page whose own account is `own` (see
/// `followable`). A channel's page put together with an artist's entry (Spotify's, else
/// the catalogue's) is that artist's page: they are who is followed and whose station
/// plays, not the one channel the page happened to be opened by. Any other page: `own`.
fn followed_as(own: &(String, &'static str), page: &crate::Page) -> (String, &'static str) {
    let entry = page.kin.iter().filter(|m| m.rank <= 1 && !m.page.is_empty()).min_by_key(|m| m.rank);
    match entry {
        Some(m) if page.label == "artist" && own.1 != "Artist" => (m.page.clone(), "Artist"),
        _ => own.clone(),
    }
}

#[cfg(test)]
#[test]
fn a_soundcloud_page_is_not_captioned_youtube() {
    let set = Nav::YouTube("https://soundcloud.com/flume/sets/skin".into());
    let list = Nav::YouTube("https://www.youtube.com/playlist?list=PL1".into());
    assert_eq!((caption("youtube", Some(&set)), caption("youtube", Some(&list)), caption("youtube", None)), ("SoundCloud".to_owned(), "YouTube".to_owned(), "YouTube".to_owned()));
    assert_eq!((caption("album", Some(&set)), caption("shared list", None), caption("", None)), ("Album".to_owned(), "Shared list".to_owned(), String::new()));
}

#[cfg(test)]
#[test]
fn a_channel_put_together_with_an_artist_follows_and_tunes_in_to_the_artist() {
    let link = "https://www.youtube.com/channel/UCByOQJjav0CUDwxCk-jVNRQ";
    let member = |rank: u8, page: &str| crate::kinship::Member { id: crate::kinship::kin_id(page), page: page.into(), rank, ..Default::default() };
    let own = (link.to_owned(), "YouTube channel");
    let plain = crate::Page { label: "channel", link: link.into(), ..Default::default() };
    assert_eq!(followed_as(&own, &plain), own);
    // Spotify's entry before the catalogue's, whichever order they came in; a Topic
    // channel or a SoundCloud profile is never who the artist is followed as.
    let merged = crate::Page { label: "artist", kin: vec![member(4, "https://www.youtube.com/channel/UCtopic"), member(1, "deezer:246791"), member(0, "3TVXtAsR1Inumwj472S9r4")], ..plain.clone() };
    assert_eq!(followed_as(&own, &merged), ("3TVXtAsR1Inumwj472S9r4".to_owned(), "Artist"));
    assert_eq!(crate::artist_radio(&followed_as(&own, &merged).0, "Drake", None).id, "spotify:artist:3TVXtAsR1Inumwj472S9r4");
    let catalogue = crate::Page { kin: vec![member(1, "deezer:246791"), member(6, "https://soundcloud.com/drake")], ..merged.clone() };
    assert_eq!(followed_as(&own, &catalogue), ("deezer:246791".to_owned(), "Artist"));
    let channels = crate::Page { kin: vec![member(4, "https://www.youtube.com/channel/UCtopic")], ..merged.clone() };
    assert_eq!(followed_as(&own, &channels), own);
    // An artist's own page stays theirs, whoever else is on it.
    let artist = ("abc".to_owned(), "Artist");
    assert_eq!(followed_as(&artist, &merged), artist);
}

#[cfg(test)]
#[test]
fn an_artist_with_no_id_yet_has_no_follow_radio_or_split() {
    let page = crate::Page::default();
    let named = Nav::artist(Card { name: "Juice WRLD".into(), ..Default::default() });
    assert!(followable(Some(&named), &page).is_none());
    let found = Card { id: "abc".into(), name: "Juice WRLD".into(), ..Default::default() };
    assert_eq!(followable(Some(&Nav::artist(found)), &page), Some(("abc".into(), "Artist")));
    // A channel: by its link, once its page has said it.
    let channel = Nav::channel(Card { id: "youtube:abcdefghijk".into(), ..Default::default() });
    assert!(followable(Some(&channel), &page).is_none());
    let page = crate::Page { link: "https://soundcloud.com/flume".into(), ..Default::default() };
    assert_eq!(followable(Some(&channel), &page), Some(("https://soundcloud.com/flume".into(), "SoundCloud")));
}

/// Whether a page's songs are shared as a list (its Share): a playlist (the listener's,
/// Spotify's, or one opened from a link), Liked Songs, an album, a radio, a crate or a
/// scene, a party's mix, or a list shared before. Not an artist's, a channel's, a
/// search's or Home's songs, which aren't a list of anyone's.
fn shares_as_list(nav: Option<&Nav>, label: &str, keepable: bool) -> bool {
    match nav {
        Some(Nav::Playlist(_) | Nav::Liked | Nav::Album(_) | Nav::Radio(_)) => true,
        Some(Nav::YouTube(url)) => url.starts_with("crate:") || url.starts_with(crate::SHARED_LIST) || crate::recap::mix_id(url).is_some() || label == "album" || (label == "youtube" && keepable),
        _ => false,
    }
}

/// The Share popover: how long a new link works (a day unless chosen otherwise), Copy
/// link; and, while a link shared before still works, how long it has left and Delete
/// link. A link works for the time it was shared for: to share for another, delete it
/// first.
fn share_popover(ui: &mut Ui, seen: &crate::ShareSeen, expiry: &mut crate::share::Expiry) -> Option<Act> {
    let p = pal();
    let mut act = None;
    ui.set_min_width(240.0);
    if seen.kept == 0 {
        let why = if seen.skipped > 0 { "Only your own files are here, and those aren't uploaded as links. Export them as a portable folder instead." } else { "Nothing here to share yet." };
        ui.add(Label::new(RichText::new(why).color(p.dim)).wrap());
        if seen.skipped > 0 {
            ui.add_space(6.0);
            if chip(ui, "Export folder", true) {
                ui.close();
                return Some(Act::ExportFolder);
            }
        }
        return None;
    }
    ui.add_enabled_ui(!seen.busy, |ui| {
        if let Some(link) = &seen.link {
            ui.label(RichText::new(format!("Link works for: {}", crate::share::time_left(link, crate::now_secs()))).color(p.dim));
            ui.horizontal(|ui| {
                if chip(ui, "Copy link", true) {
                    act = Some(Act::ShareList(*expiry));
                }
                if chip(ui, "Delete link", false) {
                    act = Some(Act::DeleteShare);
                }
            });
            ui.add(Label::new(RichText::new("To share it for another time, delete this link first.").size(11.0).color(p.dim)).wrap());
        } else {
            ui.label(RichText::new("Link works for").color(p.dim));
            ui.horizontal_wrapped(|ui| {
                for e in crate::share::Expiry::ALL {
                    if chip(ui, e.name(), *expiry == e) {
                        *expiry = e;
                    }
                }
            });
            ui.add_space(4.0);
            if chip(ui, "Copy link", true) {
                act = Some(Act::ShareList(*expiry));
            }
        }
    });
    // While it's being shared or deleted, that it is; and for a moment after a copy,
    // that the link is on the clipboard (the toast may be far from here).
    match share_status(seen, std::time::Instant::now()) {
        ShareStatus::Working => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(12.0).color(p.dim));
                ui.label(RichText::new("Working\u{2026}").size(12.0).color(p.dim));
            });
        }
        ShareStatus::Copied(left) => {
            ui.horizontal(|ui| {
                egui::Frame::new().fill(p.accent.gamma_multiply(0.22)).corner_radius(9.0).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
                    ui.label(RichText::new("\u{f00c}  Link copied").size(12.0).color(p.text));
                });
            });
            ui.ctx().request_repaint_after_secs(left);
        }
        ShareStatus::Idle => {}
    }
    if seen.skipped > 0 {
        let n = seen.skipped;
        ui.add(Label::new(RichText::new(format!(concat!("{} song{} from your own files {} left out: they never leave ", crate::os::your_pc!(), "."), n, if n == 1 { "" } else { "s" }, if n == 1 { "is" } else { "are" })).size(11.0).color(p.dim)).wrap());
    }
    act
}

/// One line of the Audio popover's device list: the name kept when picked (empty:
/// Windows' default), what it says, a note after it, and whether sound goes there now.
#[derive(Debug, PartialEq)]
struct DeviceRow {
    name: String,
    label: String,
    note: Option<String>,
    on: bool,
}

/// The Audio popover's device list: "System default" first, then each device
/// `listed`. `chosen` is the pick in use (`output::chosen_device`), `wanted` the one
/// kept in the settings. Sound goes to the pick only while it's listed: else (empty,
/// unplugged, or failed to open, which lets the pick go for this run) to Windows'
/// default, which is lit, and the pick, not there, is said to be so.
fn device_rows(chosen: &str, wanted: &str, listed: &[String]) -> Vec<DeviceRow> {
    let playing = if !chosen.is_empty() && listed.iter().any(|n| n == chosen) { chosen } else { "" };
    let mut rows = vec![DeviceRow { name: String::new(), label: "System default".to_owned(), note: None, on: playing.is_empty() }];
    rows.extend(listed.iter().map(|n| DeviceRow { name: n.clone(), label: n.clone(), note: (n == wanted && playing != n).then(|| "couldn't be opened".to_owned()), on: playing == n }));
    if !wanted.is_empty() && !listed.iter().any(|n| n == wanted) {
        rows.push(DeviceRow { name: wanted.to_owned(), label: wanted.to_owned(), note: Some("not plugged in".to_owned()), on: false });
    }
    rows
}

/// How long "Link copied" stays in the Share popover after a copy (seconds).
const SHARE_COPIED_FOR: f32 = 2.0;

/// What the Share popover says under its buttons.
#[derive(Debug, PartialEq)]
enum ShareStatus {
    Idle,
    /// Sharing or deleting, not answered yet.
    Working,
    /// The link was copied just now: said for this many seconds more.
    Copied(f32),
}

fn share_status(seen: &crate::ShareSeen, now: std::time::Instant) -> ShareStatus {
    if seen.busy {
        return ShareStatus::Working;
    }
    match seen.copied_at.map(|at| SHARE_COPIED_FOR - now.saturating_duration_since(at).as_secs_f32()) {
        Some(left) if left > 0.0 && seen.link.is_some() => ShareStatus::Copied(left),
        _ => ShareStatus::Idle,
    }
}

/// The Share popover's state, if it's this page visit's own: one opened on another
/// page (or an earlier visit of this one) is never shown, nor acted on, here.
fn share_shown(seen: Option<&crate::ShareSeen>, visit: u64) -> Option<&crate::ShareSeen> {
    seen.filter(|s| s.visit == visit)
}

/// What the Share button's id is salted with: the page visit, so its popover's open
/// state never carries over to another page.
fn share_button_salt(visit: u64) -> (&'static str, u64) {
    ("share", visit)
}

/// What sharing `title` came to, as the listener is told it: the link to copy, if any,
/// and what to say.
fn share_said(title: &str, shared: &crate::share::Shared) -> (Option<crate::share::Link>, String) {
    use crate::share::Shared;
    match shared {
        Shared::Link(link, 0) => (Some(link.clone()), format!("Link to {title} copied. Anyone with it can open the playlist in noobify ({})", crate::share::time_left(link, crate::now_secs()))),
        Shared::Link(link, own) => (Some(link.clone()), format!(concat!("Link to {} copied. {} song{} from your own files {} left out: they never leave ", crate::os::your_pc!()), title, own, if *own == 1 { "" } else { "s" }, if *own == 1 { "was" } else { "were" })),
        Shared::OnlyOwn => (None, format!("{title} has only your own files, and those aren't uploaded as links. Sharing them as a folder comes next")),
        Shared::Empty => (None, format!("Nothing in {title} to share")),
    }
}

/// Which of a search's songs (`shown`, by index) a tab shows: All (0) every one, the
/// rest only theirs (`tab_of`: 1 YouTube, 2 SoundCloud, 3 the records). In the search's
/// own order (`own`), All puts SoundCloud's after the others, which lead as before; a
/// sort the listener picked stands as picked.
fn search_tab_shows(mut shown: Vec<usize>, tab: u8, own: bool, tab_of: impl Fn(usize) -> u8) -> Vec<usize> {
    if tab != 0 {
        shown.retain(|&i| tab_of(i) == tab);
    } else if own {
        shown.sort_by_key(|&i| tab_of(i) == 2);
    }
    shown
}

/// Where a song is from, for a list that holds songs from more than one place: the
/// name, and the colour that place goes by.
fn source_of(t: &Track) -> (&'static str, Color32) {
    // (Each place's own colour, made to read on this theme: see `theme::place_colour`.)
    let name = source_name(t);
    (name, theme::place_colour(name))
}

/// The name alone (a whole list is asked this every frame; the colour is worked out
/// only for the rows drawn).
fn source_name(t: &Track) -> &'static str {
    crate::arrange::Place::of(&t.uri).name()
}

/// The strip between two songs of a list played as a mix, for the seam between them
/// (see `track_rows`).
const SEAM_H: f32 = 26.0;

/// How tall a seam's editor is, open between two songs: taller where its mode chips or
/// preview note wrap onto a second line.
fn seam_editor_h(width: f32) -> f32 {
    if width < 460.0 {
        268.0
    } else if width < 600.0 {
        238.0
    } else {
        208.0
    }
}

/// The editor card inside its allocated `room`: inset horizontally, with extra room below
/// so the next song starts cleanly underneath it.
fn seam_editor_card(room: Rect) -> Rect {
    Rect::from_min_max(pos2(room.left() + 10.0, room.top() + 4.0), pos2(room.right() - 10.0, room.bottom() - 8.0))
}

/// A list played as a mix, as its song table shows it (see `transitions`): its seams,
/// the one open in its editor, and the seam being tried out.
struct MixRows<'a> {
    list: &'a str,
    mix: &'a crate::transitions::PlaylistMix,
    /// The songs' uris in the order shown, which is the order they play in.
    uris: Vec<&'a str>,
    /// The seam open in its editor: the one after this row.
    open: Option<usize>,
    preview: crate::player::PreviewState,
    player: Option<&'a crate::player::PlayerHandle>,
}

impl<'a> MixRows<'a> {
    fn new(ui: &Ui, list: &'a str, mix: &'a crate::transitions::PlaylistMix, tracks: &'a [Track], shown: &[usize], player: Option<&'a crate::player::PlayerHandle>) -> Self {
        let uris: Vec<&str> = shown.iter().map(|&i| tracks[i].uri.as_str()).collect();
        // (Open only while the same two songs are still either side of it.)
        let open = ui.data(|d| d.get_temp::<(usize, String, String)>(mix_open_id(list))).filter(|(row, from, to)| uris.get(*row) == Some(&from.as_str()) && uris.get(row + 1) == Some(&to.as_str())).map(|(row, ..)| row);
        let preview = crate::player::preview_state();
        if preview.stage != crate::player::PreviewStage::Idle {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        Self { list, mix, uris, open, preview, player }
    }

    /// Where the seam after `row` is kept (see `transitions::slot_for`).
    fn slot(&self, row: usize) -> Option<usize> {
        crate::transitions::slot_for(&self.uris, row)
    }

    /// The seam after `row`, as the preview knows it.
    fn key(&self, row: usize) -> String {
        format!("{}\u{1f}{}\u{1f}{:?}", self.list, row, self.uris.get(row..row + 2))
    }

    /// The seam after `row` opened in its editor (or closed: `None`).
    fn set_open(&self, ui: &Ui, row: Option<usize>) {
        let id = mix_open_id(self.list);
        match row.and_then(|r| Some((r, self.uris.get(r)?.to_string(), self.uris.get(r + 1)?.to_string()))) {
            Some(open) => ui.data_mut(|d| {
                d.insert_temp(id, open);
            }),
            None => ui.data_mut(|d| {
                d.remove::<(usize, String, String)>(id);
            }),
        }
    }
}

fn mix_open_id(list: &str) -> egui::Id {
    egui::Id::unique(("mix-open", list))
}

/// A seam made by hand, in a few words.
fn seam_words(e: &crate::transitions::TransitionEdge) -> String {
    use crate::transitions::TransitionMode;
    // (A blend of no length, nothing trimmed: the songs simply follow on.)
    if !e.acts() {
        return "No blend".to_owned();
    }
    let mut words = if e.mode == TransitionMode::HardCut { e.mode.name().to_owned() } else { format!("{} \u{b7} {}s", e.mode.name(), e.fade_secs) };
    if e.out_trim_ms > 0 || e.in_offset_ms > 0 {
        words.push_str(" \u{b7} trimmed");
    }
    words
}

/// Seconds, to a half, as the editor's sliders say them.
fn half_secs(ms: u32) -> f32 {
    (ms as f32 / 500.0).round() / 2.0
}

/// Whether a list's seams not made by hand follow Auto (DJ): its own way, or with
/// none, Settings' crossfade's while it is on.
fn auto_mix(m: &crate::transitions::PlaylistMix) -> bool {
    use crate::transitions::TransitionMode;
    match m.default_mode {
        Some(mode) => mode == TransitionMode::Auto,
        None => crate::player::crossfade_mode() == TransitionMode::Auto && (m.default_fade_secs.is_some() || crate::player::crossfade_ms() > 0),
    }
}

/// The text on a seam's pill following Auto (DJ): "Auto · Bass Swap 6s" once both songs
/// are read (`picked`), else "Auto".
fn auto_pill_words(picked: Option<&crate::analyze::AutoDecision>, open: bool) -> String {
    use crate::transitions::TransitionMode;
    let arrow = if open { '\u{25be}' } else { '\u{25b8}' };
    let way = picked.map(|d| match d.mode {
        TransitionMode::HardCut => format!(" \u{b7} {}", d.mode.name()),
        mode => format!(" \u{b7} {} {}s", mode.name(), (d.fade_ms + 500) / 1000),
    });
    format!("Auto{} {arrow}", way.unwrap_or_default())
}

/// The text on a seam's pill: what it is (or "Mix") and an arrow pointing down while its
/// editor is open.
fn seam_pill_words(edge: Option<&crate::transitions::TransitionEdge>, open: bool) -> String {
    let arrow = if open { '\u{25be}' } else { '\u{25b8}' };
    format!("{} {arrow}", edge.map_or_else(|| "Mix".to_owned(), seam_words))
}

/// The pill on the seam after `row` (from `from` into `to`): what it is, quietly
/// "Mix" while it follows the list's own way. Clicked, its editor opens (or closes).
fn seam_pill(ui: &mut Ui, strip: Rect, mix: &MixRows, row: usize, to: &Track, from: &Track) {
    let p = pal();
    let edge = mix.mix.edge(&from.uri, &to.uri, mix.slot(row));
    let open = mix.open == Some(row);
    let trying = mix.preview.key == mix.key(row) && mix.preview.stage != crate::player::PreviewStage::Idle;
    // (A seam following the list's Auto (DJ): what it picked, once both songs are read.)
    let auto = edge.is_none() && auto_mix(mix.mix);
    let words = if auto { auto_pill_words(crate::player::auto_seam(&from.uri, &to.uri).as_ref(), open) } else { seam_pill_words(edge, open) };
    let ink = if edge.is_some() || trying { p.accent } else { p.dim };
    let galley = ui.painter().layout_no_wrap(words, FontId::proportional(10.5), ink);
    let size = vec2(galley.size().x + 14.0, (strip.height() - 6.0).clamp(12.0, 18.0));
    let pill = snap(ui, Rect::from_min_size(pos2(strip.left(), strip.center().y - size.y / 2.0), size));
    let resp = ui.interact(pill, ui.scope_id().with(("seam", row)), Sense::click());
    let lit = ui.ctx().animate_bool_with_time(resp.id.with("lit"), resp.hovered() || open, 0.12);
    let (fill, edge_ink) = if edge.is_some() || trying {
        (p.accent.gamma_multiply(0.12 + 0.14 * lit), p.accent.gamma_multiply(0.35 + 0.3 * lit))
    } else {
        (p.hover.gamma_multiply(0.5 + 0.5 * lit), p.border.gamma_multiply(0.45 + 0.55 * lit))
    };
    ui.painter().rect(pill, pill.height() / 2.0, fill, Stroke::new(1.0, edge_ink), egui::StrokeKind::Inside);
    let at = pill.center() - galley.size() / 2.0;
    let px = ui.pixels_per_point();
    ui.painter().galley(pos2((at.x * px).round() / px, (at.y * px).round() / px), galley, ink);
    let hint = match edge {
        Some(e) => format!("{}. Click to change how these two songs hand over", e.mode.hint()),
        None if auto => "Auto (DJ) picks how these two hand over, by their beats. Click to set this seam yourself".to_owned(),
        None => "Follows this list's own way between songs. Click to set this seam".to_owned(),
    };
    if hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), &hint).clicked() {
        mix.set_open(ui, if open { None } else { Some(row) });
    }
}

/// The editor of the seam after `row`, open in `room` between `from` and `to`: its way,
/// how long the two blend, where the first is left and the next started, a preview of
/// it, and a way back to the list's own. Each change is kept as it is made.
/// Returns the card rect and the inner content's used rect.
fn seam_editor(ui: &mut Ui, room: Rect, mix: &MixRows, row: usize, from: &Track, to: &Track) -> (Rect, Rect) {
    use crate::player::PreviewStage;
    use crate::transitions::{self as tr, TransitionEdge, TransitionMode};
    let p = pal();
    let slot = mix.slot(row);
    let key = mix.key(row);
    let kept = mix.mix.edge(&from.uri, &to.uri, slot).cloned();
    // A seam not made yet starts as the list's own way (or else Settings' crossfade).
    let global = (crate::player::crossfade_ms() / 1000) as u8;
    let own = mix.mix.resolve(&from.uri, &to.uri, slot);
    let mut e = kept.clone().or(own).unwrap_or(TransitionEdge { mode: crate::player::crossfade_mode(), fade_secs: if global > 0 { global } else { tr::DEFAULT_FADE_SECS }, ..Default::default() });
    // (Following Auto (DJ): it starts as what Auto picked for these two, once both are
    // read, else as a fade; set by hand, it is this seam's own from then on.)
    if e.mode == TransitionMode::Auto {
        e = crate::player::auto_seam(&from.uri, &to.uri).map_or(TransitionEdge { mode: TransitionMode::Fade, ..e }, |d| crate::analyze::to_edge(&d, &from.uri, &to.uri));
    }
    (e.from_uri, e.to_uri, e.from_slot) = (from.uri.clone(), to.uri.clone(), slot);
    let card = snap(ui, seam_editor_card(room));
    ui.painter().rect(card, 8.0, p.hover.gamma_multiply(0.55), Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card.shrink2(vec2(14.0, 12.0))).layout(Layout::top_down(Align::Min)));
    inner.set_clip_rect(inner.clip_rect().intersect(card));
    let ui = &mut inner;
    ui.spacing_mut().item_spacing = vec2(8.0, 7.0);
    let mut changed = false;
    // Which two songs, and a way to close it.
    ui.horizontal(|ui| {
        let words = format!("{}  \u{2192}  {}", from.name, to.name);
        let close_w = ui.painter().layout_no_wrap("Close".to_owned(), FontId::proportional(11.5), p.dim).size().x;
        let title_w = (ui.available_width() - close_w - ui.spacing().item_spacing.x - 2.0).max(40.0);
        let (at, _) = ui.allocate_exact_size(vec2(title_w, 16.0), Sense::hover());
        text_in(ui, at, &words, 12.0, p.dim);
        if ui.link(RichText::new("Close").size(11.5).color(p.dim)).clicked() {
            mix.set_open(ui, None);
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for mode in SEAM_MODES {
            if chip_response(ui, mode.name(), e.mode == mode).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(mode.hint()).clicked() && e.mode != mode {
                e.mode = mode;
                if mode != TransitionMode::HardCut && e.fade_secs == 0 {
                    e.fade_secs = if global > 0 { global } else { tr::DEFAULT_FADE_SECS };
                }
                changed = true;
            }
        }
    });
    let width = (ui.available_width() - 160.0).clamp(80.0, 280.0);
    egui::Grid::new(("seam-grid", &key)).num_columns(2).spacing(vec2(14.0, 5.0)).show(ui, |ui| {
        ui.spacing_mut().slider_width = width;
        let cut = e.mode == TransitionMode::HardCut;
        ui.label(RichText::new("Blend").size(12.0).color(if cut { p.dim.gamma_multiply(0.6) } else { p.text }));
        let mut secs = if cut { 0 } else { e.fade_secs };
        let blend = ui.add_enabled(!cut, egui::Slider::new(&mut secs, 0..=tr::MAX_FADE_SECS).suffix(" s"));
        let blend = if cut { blend.on_disabled_hover_text("No blend on this seam (Exit early and Start next at still apply)") } else { blend.on_hover_text("How long the two songs sound together") };
        if blend.changed() {
            e.fade_secs = secs;
            changed = true;
        }
        ui.end_row();
        for (label, hint, ms) in [("Exit early", "Leave this song this long before its end", &mut e.out_trim_ms), ("Start next at", "Start the next song this far in", &mut e.in_offset_ms)] {
            ui.label(RichText::new(label).size(12.0).color(p.text));
            let mut secs = half_secs(*ms);
            if ui.add(egui::Slider::new(&mut secs, 0.0..=tr::MAX_TRIM_MS as f32 / 1000.0).step_by(0.5).suffix(" s")).on_hover_text(hint).changed() {
                *ms = (secs * 1000.0).round() as u32;
                changed = true;
            }
            ui.end_row();
        }
    });
    if changed {
        tr::set_edge(mix.list, e.clone());
    }
    let note = mix.preview.note.as_deref().filter(|_| mix.preview.key == key);
    let mut note_below = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let trying = (mix.preview.key == key).then_some(mix.preview.stage).filter(|s| *s != PreviewStage::Idle);
        let (words, hint) = match trying {
            Some(PreviewStage::Loading) => ("Loading\u{2026}", "Getting both songs ready. Click to stop"),
            Some(_) => ("Stop", "Stop the preview"),
            None => ("Preview", "Hear this seam: a few seconds of this song into the next. What's playing pauses"),
        };
        let party = crate::along::following().is_some() || crate::along::started();
        if pill_enabled(ui, words, trying.is_some(), mix.player.is_some() && !party, hint, "Previews are off in a listening party").clicked() {
            if let Some(player) = mix.player {
                if trying.is_some() { player.stop_preview() } else { player.preview_transition(&key, from, to, &e) }
            }
        }
        if pill_enabled(ui, "Reset", false, kept.is_some(), "Back to this list's own way between songs", "This seam follows the list's own way").clicked() {
            tr::reset_edge(mix.list, &from.uri, &to.uri, slot);
        }
        if let Some(note) = note {
            let note_w = ui.painter().layout_no_wrap(note.to_owned(), FontId::proportional(11.5), p.dim).size().x;
            if note_w <= ui.available_width() {
                ui.label(RichText::new(note).size(11.5).color(p.dim));
            } else if room.width() < 600.0 {
                note_below = true;
            } else {
                ui.add(egui::Label::new(RichText::new(note).size(11.5).color(p.dim)).truncate()).on_hover_text(note);
            }
        }
    });
    if note_below {
        if let Some(note) = note {
            ui.add(egui::Label::new(RichText::new(note).size(11.5).color(p.dim)).truncate()).on_hover_text(note);
        }
    }
    (card, ui.min_rect())
}

/// The bar under a list's header while it plays as a mix: its own way between songs
/// (or Settings' crossfade), how many seams are made by hand, and a way to undo them all.
/// The ways a seam's own editor offers: every one, "No blend" among them.
const SEAM_MODES: [crate::transitions::TransitionMode; 5] = crate::transitions::TransitionMode::ALL;
/// The ways the playlist-wide Mix bar offers: those that blend (no blend at all is
/// Settings' crossfade off). A list kept from before that says "hard_cut" still shows
/// as "No blend", and its blend length is still hidden.
const MIX_BAR_MODES: [crate::transitions::TransitionMode; 5] = crate::player::CROSSFADE_MODES;

fn mix_bar(ui: &mut Ui, list: &str, m: &crate::transitions::PlaylistMix) {
    use crate::transitions::{self as tr, TransitionMode};
    let p = pal();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.0, p.accent);
        ui.label(RichText::new("Between songs").size(12.0).color(p.dim));
        let now = m.default_mode.map_or("Use global", TransitionMode::name);
        egui::ComboBox::from_id_salt(("mix-default", list)).selected_text(RichText::new(now).size(12.0)).width(104.0).show_ui(ui, |ui| {
            let global = crate::player::crossfade_ms() / 1000;
            let said = if global > 0 { format!("Settings' crossfade ({}, {global} s)", crate::player::crossfade_mode().name()) } else { "Settings' crossfade (off)".to_owned() };
            if ui.selectable_label(m.default_mode.is_none(), "Use global").on_hover_text(said).clicked() {
                tr::set_default(list, None, None);
            }
            for mode in MIX_BAR_MODES {
                if ui.selectable_label(m.default_mode == Some(mode), mode.name()).on_hover_text(mode.hint()).clicked() {
                    tr::set_default(list, Some(mode), m.default_fade_secs);
                }
            }
        });
        // (Auto (DJ) picks each seam's length by its beats: no length to set.)
        if m.default_mode == Some(TransitionMode::Auto) {
            ui.label(RichText::new("Auto-picks blend & beat timing per seam").size(12.0).color(p.dim));
        } else if let Some(mode) = m.default_mode.filter(|mode| *mode != TransitionMode::HardCut) {
            let mut secs = m.default_fade_secs.unwrap_or(tr::DEFAULT_FADE_SECS);
            ui.spacing_mut().slider_width = 110.0;
            if ui.add(egui::Slider::new(&mut secs, 1..=tr::MAX_FADE_SECS).suffix(" s")).on_hover_text("How long songs blend, where no seam says otherwise").changed() {
                tr::set_default(list, Some(mode), Some(secs));
            }
        }
        let n = m.edges.len();
        ui.label(RichText::new(if n == 0 { "No custom seams".to_owned() } else { format!("{n} custom seam{}", if n == 1 { "" } else { "s" }) }).size(12.0).color(p.dim));
        if m.custom() {
            let asking = egui::Id::unique(("mix-reset", list));
            if ui.data(|d| d.get_temp::<bool>(asking)).unwrap_or(false) {
                ui.label(RichText::new("Undo every seam and the list's own way?").size(12.0).color(p.text));
                if pill_danger(ui, "Reset all", "Every seam back to the list's own way, and the list back to Settings' crossfade") {
                    tr::clear(list);
                    ui.data_mut(|d| {
                        d.remove::<bool>(asking);
                    });
                }
                if ui.link(RichText::new("Cancel").size(12.0)).clicked() {
                    ui.data_mut(|d| {
                        d.remove::<bool>(asking);
                    });
                }
            } else if ui.link(RichText::new("Reset all").size(12.0)).on_hover_text("Every seam back to the list's own way").clicked() {
                ui.data_mut(|d| d.insert_temp(asking, true));
            }
        }
    });
}

/// The rows (`first..last`, of `n`) to draw of a table starting at `top`, a row each
/// `pitch`, with the seam editor (`editor_h` tall) open under row `open`'s seam strip,
/// for what is in view (`clip`, top to bottom). The row an open editor belongs to is
/// drawn as long as any of its editor is in view, even with the row itself above it.
fn rows_in_view(top: f32, pitch: f32, open: Option<usize>, editor_h: f32, clip: std::ops::RangeInclusive<f32>, n: usize) -> (usize, usize) {
    // Which row is at `y` (in rows, from the first).
    let row_at = |y: f32| {
        let mut rel = y - top;
        if let Some(o) = open.filter(|o| rel >= (o + 1) as f32 * pitch) {
            rel = (rel - editor_h).max((o + 1) as f32 * pitch);
        }
        rel / pitch
    };
    let (clip_top, clip_bottom) = (*clip.start(), *clip.end());
    let mut first = row_at(clip_top).floor().max(0.0) as usize;
    if let Some(o) = open.filter(|&o| {
        let ed_top = top + (o + 1) as f32 * pitch;
        clip_top < ed_top + editor_h && clip_bottom > ed_top
    }) {
        first = first.min(o);
    }
    let last = (row_at(clip_bottom).ceil().max(0.0) as usize).min(n);
    (first, last)
}

#[cfg(test)]
#[test]
fn an_open_seam_editor_stays_drawn_with_its_row_scrolled_above() {
    // Rows with the live Mix strip height, and the open editor's live height at normal width.
    let (top, pitch, editor_h, n) = (100.0, ROW_H + SEAM_H, seam_editor_h(800.0), 20);
    let ed_top = top + 4.0 * pitch;
    // Scrolled 10 below where row 3's editor starts: row 3 (and its editor) still drawn.
    let (first, last) = rows_in_view(top, pitch, Some(3), editor_h, ed_top + 10.0..=ed_top + 410.0, n);
    assert!(first <= 3 && 3 < last, "{first}..{last}");
    // Its last pixel still in view: still drawn.
    let (first, last) = rows_in_view(top, pitch, Some(3), editor_h, ed_top + editor_h - 1.0..=ed_top + editor_h + 200.0, n);
    assert!(first <= 3 && 3 < last, "{first}..{last}");
    // The editor scrolled past: the rows under it only.
    let (first, last) = rows_in_view(top, pitch, Some(3), editor_h, ed_top + editor_h + pitch + 10.0..=ed_top + editor_h + 6.0 * pitch, n);
    assert_eq!((first, last), (5, 10));
    // Mix off (no strip, no open editor): as ever.
    assert_eq!(rows_in_view(top, ROW_H, None, 0.0, top + 2.0 * ROW_H + 5.0..=top + 7.0 * ROW_H - 5.0, n), (2, 7));
}

#[cfg(test)]
#[test]
fn seam_pill_arrow_and_editor_fit_across_widths() {
    use crate::player::{PreviewStage, PreviewState};
    use crate::transitions::{PlaylistMix, TransitionEdge, TransitionMode};

    // Strip gives the 18 px pill clear breathing room above and below.
    assert!(SEAM_H >= 24.0, "SEAM_H too cramped: {SEAM_H}");
    // Pill flips its arrow while its editor is open.
    assert_eq!(seam_pill_words(None, false), "Mix \u{25b8}");
    assert_eq!(seam_pill_words(None, true), "Mix \u{25be}");
    let custom = TransitionEdge { mode: TransitionMode::BassSwap, fade_secs: 6, ..Default::default() };
    assert_eq!(seam_pill_words(Some(&custom), false), "Bass Swap \u{b7} 6s \u{25b8}");
    assert_eq!(seam_pill_words(Some(&custom), true), "Bass Swap \u{b7} 6s \u{25be}");

    // Narrow panes reserve more height than wide ones for wrapped chips and notes.
    assert!(seam_editor_h(360.0) > seam_editor_h(520.0));
    assert!(seam_editor_h(520.0) > seam_editor_h(800.0));

    // Rendered headless in egui across narrow and wide widths, with and without preview notes:
    // every control stays inside the card with generous bottom room and clear margin before row 2.
    let from = Track { uri: "spotify:track:a".into(), name: "First Track With A Long Title".into(), ..Default::default() };
    let to = Track { uri: "spotify:track:b".into(), name: "Second Track With A Long Title".into(), ..Default::default() };
    let list = "mix-ui-polish-test";
    let playlist_mix = PlaylistMix { enabled: true, ..Default::default() };
    let uris = vec![from.uri.as_str(), to.uri.as_str()];
    let key = format!("{list}\u{1f}0\u{1f}{:?}", uris.get(0..2));
    let notes = [
        None,
        Some("Download both songs to preview this seam."),
        Some("Couldn't preview this seam: a much longer error message that must never spill past the card edges"),
    ];
    for width in [360.0_f32, 420.0, 520.0, 600.0, 900.0] {
        for note in notes {
            let ctx = egui::Context::default();
            let h = seam_editor_h(width);
            let room = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, h));
            let mix = MixRows {
                list,
                mix: &playlist_mix,
                uris: uris.clone(),
                open: Some(0),
                preview: PreviewState { stage: PreviewStage::Idle, key: key.clone(), note: note.map(str::to_owned) },
                player: None,
            };
            let mut got = (Rect::NOTHING, Rect::NOTHING);
            // Run two frames so egui::Grid settles its measured column widths.
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width + 40.0, h + 40.0))), ..Default::default() }, |ui| {
                    got = seam_editor(ui, room, &mix, 0, &from, &to);
                });
                out.textures_delta.clear();
            }
            let (card, used) = got;
            assert!(room.bottom() - card.bottom() >= 8.0, "width={width} note={note:?}: bottom gap {} < 8", room.bottom() - card.bottom());
            assert!(card.bottom() - used.bottom() >= 12.0, "width={width} note={note:?}: inner bottom room {} < 12 (card={}, used={})", card.bottom() - used.bottom(), card.bottom(), used.bottom());
            assert!(used.right() <= card.right() - 10.0, "width={width} note={note:?}: horizontal overflow used.right()={} card.right()={}", used.right(), card.right());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn track_rows(ui: &mut Ui, tracks: &[Track], shown: &[usize], playing: Option<&str>, animate: bool, thumbs: bool, info: &RowInfo, act: &mut Option<Act>, mut mix: Option<&mut MixRows>) {
    const HEADER: f32 = 26.0;
    let p = pal();
    let width = ui.available_width();
    // (Compact: each song on one line, a small cover beside it.)
    let compact = info.view.compact;
    let row_h = if compact { COMPACT_ROW_H } else { ROW_H };
    // A list played as a mix has a slim strip between each two songs for the seam
    // between them, and the seam open in its editor right under it; else none of this.
    let seam_h = if mix.is_some() { SEAM_H } else { 0.0 };
    let open = mix.as_ref().and_then(|m| m.open).filter(|o| o + 1 < shown.len());
    let editor_h = if open.is_some() { seam_editor_h(width) } else { 0.0 };
    let pitch = row_h + seam_h;
    let height = shown.len() as f32 * row_h + shown.len().saturating_sub(1) as f32 * seam_h + editor_h;
    let head = if info.headless { 0.0 } else { HEADER };
    let (area, _) = ui.allocate_exact_size(vec2(width, head + height), Sense::hover());
    let clip = ui.clip_rect();
    let top = area.top() + head;
    // Where row `row` starts, and which row is at `y` (in rows, from the first).
    let row_y = |row: usize| top + row as f32 * pitch + if open.is_some_and(|o| row > o) { editor_h } else { 0.0 };
    let (first, last) = rows_in_view(top, pitch, open, editor_h, clip.top()..=clip.bottom(), shown.len());

    // Column edges: number, title (with artist beneath), album, date added, the heart,
    // duration, and the ⋯ of everything else.
    // A narrow table gives the album column's room to the titles, and before that
    // the date's (a playlist's) to both.
    let (with_album, date_w, cols) = if info.one_album { without_album(track_columns(width, info.dated)) } else { track_columns(width, info.dated) };
    // Songs from more than one place each say where they are from.
    let mixed = tracks.first().is_some_and(|first| tracks.iter().any(|t| source_name(t) != source_name(first)));
    let cell = |row: Rect, c: usize| Rect::from_min_max(pos2(row.left() + cols[c] + 10.0, row.top()), pos2(row.left() + cols[c + 1] - 8.0, row.bottom()));

    // The headers sort the list by their column: one way, the other, then back to the
    // list's own order. The one sorted by is lit, with which way it goes.
    use crate::arrange::Sort;
    let header = Rect::from_min_size(area.min, vec2(width, HEADER - 6.0));
    let sorts: &[(usize, &str, Sort)] = if info.headless { &[] } else { &[(1, "Title", Sort::Title), (2, "Album", Sort::Album), (3, "Date added", Sort::Added), (5, "Time", Sort::Duration)] };
    if !info.headless {
        text_in(ui, cell(header, 0), "#", 12.0, p.dim);
        ui.painter().hline(area.x_range(), header.bottom(), Stroke::new(1.0, p.border));
    }
    for &(c, label, sort) in sorts {
        if c == 2 && !with_album || c == 3 && date_w == 0.0 {
            continue;
        }
        let at = cell(header, c);
        let words = ui.painter().layout_no_wrap(label.to_owned(), FontId::proportional(12.0), p.dim);
        let hit = Rect::from_min_size(pos2(at.left() - 4.0, at.top()), vec2((words.size().x + 22.0).min(at.width() + 8.0), at.height()));
        let resp = ui.interact(hit, ui.scope_id().with(("sort", c)), Sense::click());
        let on = info.view.sort == sort;
        text_in(ui, at, label, 12.0, if on || resp.hovered() { p.text } else { p.dim });
        if on {
            let x = (at.left() + words.size().x + 9.0).min(at.right() - 4.0);
            icon_at(ui, pos2(x, at.center().y), if info.view.desc { "\u{f0d7}" } else { "\u{f0d8}" }, 10.0, p.accent);
        }
        let mut next = info.view;
        next.clicked(sort);
        let hint = if next.sort == Sort::Own { "Back to the list's own order".to_owned() } else { format!("Sort by {}, {}", label.to_lowercase(), next.sort.way(next.desc)) };
        if hover(resp.on_hover_cursor(egui::CursorIcon::PointingHand), &hint).clicked() {
            *act = Some(Act::Arrange(next));
        }
    }
    let now = crate::now_secs();

    // While YouTube refuses this computer, songs that would have to come from it are
    // dimmed: shuffle and Next pass them by until it answers again. So are songs that
    // need the internet while this PC is offline (see `net`).
    let offline = !crate::net::up();
    let refused = crate::youtube::refused() || offline;
    // (And stand-ins are looked for for the songs on screen, after what plays next.)
    if refused {
        crate::standin::want(crate::standin::Tier::Page, &shown[first..last].iter().map(|&i| tracks[i].clone()).collect::<Vec<_>>());
    }
    let stand_ins = refused || crate::standin::heard_from(&Track { uri: playing.unwrap_or_default().to_owned(), ..Default::default() }).is_some();
    // The rows on screen and where, for a song dragged among them.
    let mut on_screen: Vec<(usize, Rect)> = Vec::new();
    for row in first..last {
        let index = shown[row];
        let t = &tracks[index];
        let rect = snap(ui, Rect::from_min_size(pos2(area.left(), row_y(row)), vec2(width, row_h)));
        // The seam after this song, and its editor when open.
        if let Some(mix) = mix.as_deref_mut().filter(|_| row + 1 < shown.len()) {
            let strip = Rect::from_min_size(pos2(area.left() + cols[1] + 10.0, rect.bottom()), vec2((width - cols[1] - 10.0).max(0.0), seam_h));
            seam_pill(ui, strip, mix, row, &tracks[shown[row + 1]], t);
            if open == Some(row) {
                let room = Rect::from_min_size(pos2(area.left(), rect.bottom() + seam_h), vec2(width, editor_h));
                seam_editor(ui, room, mix, row, t, &tracks[shown[row + 1]]);
            }
        }
        if t.unloaded() {
            gap_row(ui, rect, row, t, index, &cell, info, act);
            continue;
        }
        // Where its songs can be dragged about, held and moved the row is picked up
        // (a press alone is still a click: see the queue's rows).
        let resp = ui.interact(rect, ui.scope_id().with(("track", index)), if info.drag.is_some() { Sense::click_and_drag() } else { Sense::click() });
        // The pointer is "on the row" even when it is over the row's own buttons.
        let hot = ui.rect_contains_pointer(rect);
        let mut held = false;
        if let Some(drag) = info.drag {
            on_screen.push((row, rect));
            if resp.drag_started() {
                drag.set(Some(row));
            }
            held = drag.get() == Some(row);
            // (Still one to click: a row that is also dragged isn't given the hand.)
            if drag.get().is_none() && resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
        }
        if held {
            ui.painter().rect_filled(rect, 4.0, p.hover.lerp_to_gamma(p.accent, 0.12));
        } else if hot || resp.context_menu_opened() || crate::songs::more_open(ui, ("row", index)) {
            ui.painter().rect_filled(rect, 4.0, p.hover);
        }
        let current = playing == Some(t.uri.as_str());
        // A local song whose file isn't where it was (nor found nearby) is dimmed too.
        let gone = crate::local::is_local(&t.uri) && crate::local::missing(&t.uri);
        let waits = gone || refused && !current && !crate::player::playable_now(t);
        if gone {
            resp.clone().on_hover_text("This file isn't where it was any more, and noobify couldn't find where it went. Right-click it and pick Locate file\u{2026}");
        } else if waits && offline {
            resp.clone().on_hover_text(concat!("Offline. This song isn't on ", crate::os::this_pc!(), ", so it's passed over until you're back online."));
        } else if waits {
            resp.clone().on_hover_text(format!(concat!("{}. This song isn't on ", crate::os::this_pc!(), ", and no stand-in that is the very same song was found, so it's passed over until then."), crate::limits::words("YouTube", crate::youtube::refused_minutes())));
        }
        // Hovering a row turns its number into a play (or pause) button.
        let number = Rect::from_min_max(rect.left_top(), pos2(rect.left() + 44.0, rect.bottom()));
        let button = ui.interact(number, ui.scope_id().with(("play", index)), Sense::click());
        if button.clicked() {
            *act = Some(if current { Act::Toggle } else { Act::Play(index) });
        }
        if hot && !current && act.is_none() {
            *act = Some(Act::Rest(index));
        }
        if hot {
            let (c, ink) = (pos2(rect.left() + 20.0, rect.center().y), if button.hovered() { p.accent } else { p.text });
            if current && animate {
                for dx in [-3.5, 3.5] {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(c.x + dx, c.y), vec2(3.5, 13.0)), 1.0, ink);
                }
            } else {
                let tri = vec![pos2(c.x - 4.5, c.y - 6.5), pos2(c.x + 6.5, c.y), pos2(c.x - 4.5, c.y + 6.5)];
                ui.painter().add(egui::Shape::convex_polygon(tri, ink, Stroke::NONE));
            }
            button.on_hover_text(if current && animate { "Pause" } else { "Play" });
        } else if current {
            // Little equaliser bars in place of the row number.
            let now = if animate { ui.input(|i| i.time) as f32 } else { 0.4 };
            for b in 0..4 {
                let h = 3.0 + 9.0 * (0.5 + 0.5 * (now * (5.0 + b as f32 * 1.7) + b as f32 * 2.1).sin());
                let x = rect.left() + 10.0 + b as f32 * 5.0;
                let eq = Rect::from_min_max(pos2(x, rect.center().y + 6.0 - h), pos2(x + 3.0, rect.center().y + 6.0));
                ui.painter().rect_filled(eq, 1.0, if b % 2 == 0 { p.accent } else { p.accent2 });
            }
        } else {
            text_in(ui, cell(rect, 0), &(row + 1).to_string(), 13.0, p.dim);
        }
        let mut title = cell(rect, 1);
        if thumbs {
            let side = if compact { 20.0 } else { 34.0 };
            let art = Rect::from_center_size(pos2(title.left() + side / 2.0, rect.center().y), vec2(side, side));
            cover(ui, art, t.art.as_deref(), 2.0, &t.album, Kind::Album);
            if waits {
                ui.painter().rect_filled(art, 2.0, p.bg.gamma_multiply(0.6));
            }
            title.set_left(art.right() + if compact { 8.0 } else { 10.0 });
        }
        // A song playing from its stand-in says where from, at the end of its title.
        if let Some(from) = stand_ins.then(|| crate::standin::heard_from(t)).flatten() {
            let words = ui.painter().layout_no_wrap(format!("from {from}"), FontId::proportional(11.0), p.accent2);
            let at = pos2(title.right() - words.size().x, rect.center().y - words.size().y / 2.0);
            ui.painter().galley(at, words, p.accent2);
            title.set_right(at.x - 8.0);
        }
        let ink = if current { p.accent } else if waits { theme::quiet(0.7) } else { p.text };
        let credits = if compact {
            // The title, then its artists after a dot, the title given at most two
            // thirds of the room so the artists always show.
            let said = ui.painter().layout_no_wrap(t.name.clone(), FontId::proportional(13.5), ink).size().x;
            let name = title.with_max_x((title.left() + said + 1.0).min(title.left() + title.width() * 0.66));
            text_in(ui, name, &t.name, 13.5, ink);
            text_in(ui, Rect::from_min_max(pos2(name.right() + 6.0, title.top()), title.max), "\u{b7}", 12.0, p.dim);
            Rect::from_min_max(pos2(name.right() + 16.0, title.top()), title.max)
        } else {
            let (upper, lower) = title.shrink2(vec2(0.0, 5.0)).split_top_bottom_at_fraction(0.54);
            title_in(ui, upper, &t.name, FontId::proportional(14.0), ink);
            lower
        };
        if let Some(nav) = credit_links(ui, credits, t, 12.0, index) {
            *act = Some(Act::Open(nav));
        }
        if with_album {
            // The album's name leads to the album.
            let mut at = cell(rect, 2);
            // (A local song always says so, even in a list of nothing else.)
            if mixed || crate::local::is_local(&t.uri) {
                // A small tag at the end of the column: a dot in the place's colour, and
                // its name, the tag as wide as the name needs.
                let (name, colour) = source_of(t);
                let words = ui.painter().layout_no_wrap(name.to_owned(), FontId::proportional(11.5), p.text);
                // (In a narrow column the tag is its dot alone, the name on hover: the
                // name beside it cut the album's to "Nig…".)
                let w = source_tag_w(at.width(), 9.0 + 6.0 + 6.0 + words.size().x + 9.0);
                let tag = snap(ui, Rect::from_min_max(pos2(at.right() - w, rect.center().y - 10.0), pos2(at.right(), rect.center().y + 10.0)));
                ui.painter().rect_filled(tag, 10.0, colour.gamma_multiply(if p.light() { 0.14 } else { 0.16 }));
                ui.painter().rect_stroke(tag, 10.0, Stroke::new(1.0, colour.gamma_multiply(0.32)), egui::StrokeKind::Inside);
                if w <= TAG_DOT {
                    ui.painter().circle_filled(tag.center(), 3.0, colour);
                    ui.interact(tag, ui.scope_id().with(("from", index)), Sense::hover()).on_hover_text(name);
                } else {
                    ui.painter().circle_filled(pos2(tag.left() + 12.0, tag.center().y), 3.0, colour);
                    let ink = words.mesh_bounds;
                    let y = if ink.is_finite() { tag.center().y - ink.center().y } else { tag.center().y - words.size().y / 2.0 };
                    ui.painter().galley(pos2(tag.left() + 21.0, (y * ui.pixels_per_point()).round() / ui.pixels_per_point()), words, p.text);
                }
                at.set_right(tag.left() - 8.0);
            }
            let link = (!t.album_id.is_empty()).then(|| ui.interact(at.shrink2(vec2(0.0, 12.0)), ui.scope_id().with(("album", index)), Sense::click()));
            text_in(ui, at, &t.album, 13.0, if link.as_ref().is_some_and(|l| l.hovered()) { p.text } else { p.dim });
            if link.is_some_and(|l| l.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()) {
                *act = Some(Act::Open(Nav::Album(t.album_id.clone())));
            }
        }
        let liked = (info.liked)(&t.uri);
        if date_w > 0.0 {
            text_in(ui, cell(rect, 3), &crate::arrange::added_words(t.added_at, now), 13.0, p.dim);
        }
        // Left of the duration, only ever the heart: filled on a liked song, an outline
        // on the others while the row is pointed at.
        let heart = Rect::from_center_size(pos2(cell(rect, 4).right() - 18.0, rect.center().y), vec2(26.0, 26.0));
        // On songs picked for the listener (Dig, a radio, a crate), Not interested a click
        // away beside the heart, as For You's rows have it.
        if info.picked && hot && crate::entity_menu::quick_allowed(crate::songs::SongAction::NotInterested, liked, crate::local::is_local(&t.uri)) {
            let pass = heart.translate(vec2(-26.0, 0.0));
            if crate::songs::quick(ui, pass, ("row-pass", index), crate::songs::SongAction::NotInterested).clicked() {
                *act = song_do(crate::songs::SongAction::NotInterested, t, &Place::default());
            }
        }
        // A small mark before the length says where the song stands on this PC: a dot
        // once it is here (it starts and seeks instantly), a ring while it is here from
        // SoundCloud for now, and, in a list kept on this PC, a faint ring while it
        // waits to come in and a dot in the warning colour when it couldn't.
        let spot = pos2(cell(rect, 5).left() - 5.0, rect.center().y);
        let mark = Rect::from_center_size(spot, vec2(12.0, 12.0));
        if crate::youtube::banked_stand_in(t) {
            ui.painter().circle_stroke(spot, 2.5, Stroke::new(1.4, p.accent2));
            if ui.rect_contains_pointer(mark) {
                resp.clone().on_hover_text("From SoundCloud for now: the very same release. Swaps to the YouTube copy later, by itself.");
            }
        } else if crate::youtube::is_banked(t) {
            ui.painter().circle_filled(spot, 2.5, p.accent2.gamma_multiply(0.9));
        } else if info.kept {
            match crate::youtube::source_for(t, true).and_then(|s| crate::downloads::failure(&crate::youtube::key_of(&s))) {
                Some(f) => {
                    ui.painter().circle_filled(spot, 2.5, theme::danger());
                    if ui.rect_contains_pointer(mark) {
                        resp.clone().on_hover_text(format!("Couldn't download: {}", crate::downloads::plain_reason(&f.why)));
                    }
                }
                None => {
                    ui.painter().circle_stroke(spot, 2.5, Stroke::new(1.0, p.dim.gamma_multiply(0.7)));
                }
            }
        }
        let length = if t.duration_ms == 0 { "–".to_owned() } else { time(t.duration_ms) };
        mono_in(ui, cell(rect, 5), &length, 12.0, p.dim);
        let spot = Site::in_playlist(info.surface, info.playlist_id);
        let more = Rect::from_center_size(pos2(cell(rect, 6).center().x - 4.0, rect.center().y), vec2(26.0, 26.0));
        if resp.double_clicked() {
            *act = Some(Act::Play(index));
        }
        // The heart left of the duration, the ⋯ at the row's end and the menu on a
        // right-click: the song's chrome, as everywhere (see `song_chrome`).
        if let Some(a) = chrome(ui, &spot, t, liked, info.playlists, ("row", index), Chrome { on: Some(&resp), heart: Some(heart), more: Some(more), hot: Some(hot), ..Default::default() }) {
            *act = Some(a);
        }
    }
    // A song being dragged: where it would land is marked by a line, and let go
    // there it is moved. (Asked of the pointer, not the row: the row may have been
    // scrolled out of sight, and is then not drawn to say it was let go.)
    if let Some((drag, from)) = info.drag.and_then(|drag| Some((drag, drag.get()?))) {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let pointer = ui.ctx().pointer_interact_pos();
        let to = pointer.and_then(|at| drop_row(&on_screen, at.y));
        if let Some((_, rect)) = to.filter(|to| *to != from).and_then(|to| on_screen.iter().find(|(row, _)| *row == to)) {
            let y = if to > Some(from) { rect.bottom() } else { rect.top() };
            ui.painter().hline(rect.x_range(), y, Stroke::new(2.0, p.accent));
        }
        let (down, released) = ui.input(|i| (i.pointer.any_down(), i.pointer.any_released()));
        if released || !down {
            if let Some(to) = to.filter(|to| released && *to != from) {
                *act = Some(Act::Move(from, to));
            }
            drag.set(None);
        } else if let Some(at) = pointer {
            // Near the top or bottom edge, the list scrolls to follow the dragged song.
            let step = if at.y < clip.top() + 24.0 { 8.0 } else if at.y > clip.bottom() - 24.0 { -8.0 } else { 0.0 };
            if step != 0.0 {
                ui.scroll_with_delta(vec2(0.0, step));
                ui.ctx().request_repaint();
            }
        }
    }
}

/// A number with thousands set apart: 12,480.
fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A song Spotify would not describe (see `Track::unloaded`): greyed out in its
/// place, with an × to take it out of the list. It is asked for again next time.
fn gap_row(ui: &mut Ui, rect: Rect, row: usize, t: &Track, index: usize, cell: &dyn Fn(Rect, usize) -> Rect, info: &RowInfo, act: &mut Option<Act>) {
    let p = pal();
    let faint = p.dim.gamma_multiply(0.6);
    let hot = ui.rect_contains_pointer(rect);
    text_in(ui, cell(rect, 0), &(row + 1).to_string(), 13.0, faint);
    if info.view.compact {
        text_in(ui, cell(rect, 1), "Couldn't get this song from Spotify; it's asked for again next time", 13.0, faint);
    } else {
        let (upper, lower) = cell(rect, 1).shrink2(vec2(0.0, 5.0)).split_top_bottom_at_fraction(0.54);
        text_in(ui, upper, "Couldn't get this song from Spotify", 14.0, faint);
        text_in(ui, lower, "It's asked for again next time", 12.0, faint);
    }
    // (In the ⋯'s place at the end: the heart's is only ever the heart.)
    let out = Rect::from_center_size(pos2(cell(rect, 6).center().x - 4.0, rect.center().y), vec2(26.0, 26.0));
    let take_out = match info.playlist_id {
        Some(id) => Some(Act::Edit(Edit::Remove(id.to_owned(), t.clone()))),
        None if (info.liked)(&t.uri) => Some(Act::Like(t.clone(), false)),
        None => None,
    };
    if let Some(take_out) = take_out.filter(|_| hot) {
        if ctl_at(ui, out, &format!("out{index}"), crate::songs::SongAction::RemoveFromPlaylist.icon(), 13.0, p.dim, "Take it out of this list").clicked() {
            *act = Some(take_out);
        }
    }
}

/// What a listener picked for a song from its chrome (see `song_chrome`), to be carried
/// out with `App::carry_out`.
pub(crate) struct Picked(Act);

/// Where a song's chrome is drawn (see `song_chrome`): the response that takes its
/// right-click, and the spots of its heart and its ⋯, each only where the row has one.
#[derive(Default)]
pub(crate) struct Chrome<'a> {
    pub on: Option<&'a egui::Response>,
    pub heart: Option<Rect>,
    pub more: Option<Rect>,
    /// The heart's outline and the ⋯ show without the pointer on the row.
    pub always: bool,
    /// Whether the row is pointed at, where the row says so itself (a row with more
    /// to it than `on`'s rect); else by the pointer on `on`.
    pub hot: Option<bool>,
    /// The heart's size where it is not a row's (the player bar's), and the shortcut
    /// its hint names there.
    pub heart_size: Option<f32>,
    pub keys: Option<crate::keys::Act>,
}

/// `song_chrome` for the pages here, which carry out what was picked themselves.
fn chrome(ui: &Ui, site: &Site, t: &Track, liked: bool, playlists: &[Card], id: impl std::hash::Hash + Copy, at: Chrome) -> Option<Act> {
    song_chrome(ui, site, t, liked, playlists, id, at).map(|picked| picked.0)
}

/// A song's chrome, the same wherever the song is drawn: its menu on a right-click, its
/// heart and its ⋯, with the surface's own menu (see `entity_menu`). Gives what was
/// picked, if anything.
pub(crate) fn song_chrome(ui: &Ui, site: &Site, t: &Track, liked: bool, playlists: &[Card], id: impl std::hash::Hash + Copy, at: Chrome) -> Option<Picked> {
    let mut pick = None;
    // (By where the pointer is, not what it hovers: on the row's heart it is still on the row.)
    // (And while its ⋯ has its menu open, the heart's outline stays beside it.)
    let hot = at.always || at.hot.unwrap_or(false) || at.on.is_some_and(|r| ui.rect_contains_pointer(r.rect) || r.context_menu_opened()) || (at.more.is_some() && crate::songs::more_open(ui, id));
    if let Some(more) = at.more {
        crate::songs::more(ui, more, id, hot, |ui| entity_menu(ui, site, EntityRef::Track(t), liked, playlists, &mut pick));
    }
    if let Some(heart) = at.heart {
        match crate::songs::heart(ui, heart, id, liked, hot, at.heart_size.unwrap_or(13.0), at.keys) {
            Some(crate::songs::HeartDo::Toggle) => pick = Some(Act::Like(t.clone(), !liked)),
            Some(crate::songs::HeartDo::SaveTo) => pick = Some(Act::SaveTo(t.clone(), heart)),
            None => {}
        }
    }
    if let Some(on) = at.on {
        crate::entity_menu::context(on, |ui| entity_menu(ui, site, EntityRef::Track(t), liked, playlists, &mut pick));
    }
    pick.map(Picked)
}

/// The menu of a song or a card at `spot`, on a right-click or its ⋯: the one way to a
/// song's menu from any surface (see `entity_menu`). A card's lines are picked with
/// `card_menu`, whose pick each place carries out its own way; here a card that is a
/// song (`entity_menu::song_of_card`) has the song's.
fn entity_menu(ui: &mut Ui, spot: &Site, entity: EntityRef, liked: bool, playlists: &[Card], act: &mut Option<Act>) {
    match entity {
        EntityRef::Track(t) => song_menu(ui, t, liked, &spot.place(), playlists, act),
        EntityRef::Card(kind, c) => {
            if let Some(t) = crate::entity_menu::song_of_card(kind, c) {
                let mut picked = None;
                song_menu(ui, &t, liked, &spot.place(), playlists, &mut picked);
                // Turned down from its card: the card goes too, by its own id (see
                // `dig::card_passes`), with the song by its artist and title.
                if let Some(Act::Pass(passes)) = &mut picked {
                    for pass in crate::dig::card_passes(c) {
                        if !passes.contains(&pass) {
                            passes.push(pass);
                        }
                    }
                }
                if picked.is_some() {
                    *act = picked;
                }
            }
        }
    }
}

/// A song's menu, on a right-click or its ⋯, wherever the song is: what's in it and in
/// what order is `songs::menu`'s. `playlists` are those it can be added to.
fn song_menu(ui: &mut Ui, t: &Track, liked: bool, place: &Place, playlists: &[Card], act: &mut Option<Act>) {
    use crate::songs::{Entry, SongAction as A};
    for entry in crate::songs::menu(&crate::songs::Song::of(t, liked), place) {
        let a = match entry {
            Entry::Line => {
                ui.separator();
                continue;
            }
            Entry::Do(a) => a,
        };
        match a {
            A::AddToPlaylist => {
                if let Some(Some(pick)) = crate::songs::submenu(ui, a, |ui| playlist_choices(ui, playlists, "", || vec![t.clone()])) {
                    *act = Some(pick);
                }
            }
            A::Download => {
                if let Some(Some(kind)) = crate::songs::submenu(ui, a, export_choices) {
                    *act = Some(Act::Export(t.clone(), kind));
                }
            }
            _ => {
                if crate::songs::item(ui, a).clicked() {
                    *act = song_do(a, t, place);
                    ui.close();
                }
            }
        }
    }
}

/// What a song action picked from its menu, or a row's own button, comes to.
fn song_do(a: crate::songs::SongAction, t: &Track, place: &Place) -> Option<Act> {
    use crate::songs::SongAction as A;
    let song = t.clone();
    let party = |i: usize, to: Option<usize>| Act::Party(match to {
        Some(to) => crate::along::Ask::Move(t.uri.clone(), i, to),
        None => crate::along::Ask::Drop(t.uri.clone(), i),
    });
    Some(match a {
        A::AddToQueue => Act::Enqueue(song, false),
        // In the party's queue, moved up to next.
        A::PlayNext => match place.queued {
            Some(i) if place.party => party(i, Some(0)),
            _ => Act::Enqueue(song, true),
        },
        A::Radio => Act::Open(Nav::Radio(crate::radio_card(t))),
        A::AddToPlaylist | A::Download => return None,
        A::Like => Act::Like(song, true),
        A::Unlike => Act::Like(song, false),
        A::GoToArtist => Act::Open(artist_nav(t)),
        // An upload's album is not known until it is looked up.
        A::GoToAlbum if t.album_id.is_empty() => Act::FindAlbum(song),
        A::GoToAlbum => Act::Open(Nav::Album(t.album_id.clone())),
        A::NotInterested => Act::Pass(crate::dig::song_passes(t)),
        A::Share => Act::Share(song),
        A::OpenOnSoundCloud => Act::Link(crate::youtube::sound_link(&t.uri)?),
        A::WrongVersion => Act::Rematch(song),
        A::RemoveFromPlaylist => Act::Edit(Edit::Remove(place.playlist?.to_owned(), song)),
        A::RemoveFromQueue if place.party => party(place.queued?, None),
        A::RemoveFromQueue => Act::Unqueue(place.queued?, t.uri.clone()),
        A::RemoveFromRecent => Act::Forget(song),
        A::EditDetails => Act::Local(song, LocalDo::Edit),
        A::ChangeCover => Act::Local(song, LocalDo::Cover),
        A::RemoveCover => Act::Local(song, LocalDo::NoCover),
        A::LocateFile | A::UseAnotherFile => Act::Local(song, LocalDo::Locate),
        A::ShowInFolder => Act::Local(song, LocalDo::Reveal),
    })
}

/// The songs a playlist's cover can be taken from: each cover once, as small as a
/// menu line, with the song it's from. Gives the one picked.
fn song_cover_choices(ui: &mut Ui, tracks: &[Track]) -> Option<Track> {
    let mut seen = std::collections::HashSet::new();
    let with: Vec<&Track> = tracks.iter().filter(|t| t.art_big.as_ref().or(t.art.as_ref()).is_some_and(|a| seen.insert(a.clone()))).collect();
    if with.is_empty() {
        ui.label(RichText::new("None of its songs has a cover yet").color(pal().dim));
        return None;
    }
    let mut picked = None;
    // Long titles end in "…" (in full on hover) rather than widening the menu.
    ui.set_max_width(240.0);
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for t in with {
            let url = t.art.as_deref().or(t.art_big.as_deref()).unwrap_or_default();
            let thumb = egui::Image::new(crate::art::sized(url, 24.0 * ui.pixels_per_point())).fit_to_exact_size(vec2(24.0, 24.0)).corner_radius(2.0);
            let words = format!("{} \u{b7} {}", t.name, t.artists);
            if ui.add(egui::Button::new((thumb, words.as_str())).truncate()).on_hover_text(&words).clicked() {
                picked = Some(t.clone());
                ui.close();
            }
        }
    });
    picked
}

/// The inside of an "add to playlist" menu: a new playlist, or one of the listener's
/// own. Gives back what to do once something is picked.
/// With a list this long (`saveto::FIND_FROM` as well), a playlist picker gets a box
/// to find one by name.
pub(crate) const PLAYLIST_FIND_FROM: usize = 6;

/// What a playlist picker's find box says when nothing is called that.
pub(crate) const NO_MATCHING_PLAYLISTS: &str = "No matching playlists";

/// Whether a playlist called `name` is shown for the words typed in a picker's find
/// box: any case, anywhere in the name; every one for no words.
pub(crate) fn playlist_matches(name: &str, find: &str) -> bool {
    let find = find.trim();
    find.is_empty() || name.to_lowercase().contains(&find.to_lowercase())
}

/// The playlists shown for `find`, in their own order (all of them for no words).
fn playlists_found<'a>(playlists: &'a [Card], find: &str) -> Vec<&'a Card> {
    playlists.iter().filter(|c| playlist_matches(&c.name, find)).collect()
}

fn playlist_choices(ui: &mut Ui, playlists: &[Card], name: &str, songs: impl Fn() -> Vec<Track>) -> Option<Act> {
    let mut act = None;
    if ui.button("+  New playlist").clicked() {
        act = Some(Act::Ask(NameDialog { heading: "New playlist", text: name.to_owned(), rename: None, with: songs(), mix: None, just_opened: true }));
        ui.close();
    }
    ui.separator();
    if playlists.is_empty() {
        ui.label(RichText::new("No playlists yet").color(pal().dim));
        return act;
    }
    // A long list: a box to find one by name. Its words go with the menu: kept only
    // while it stays open (shown the frame before), else it opens empty.
    let mut find = String::new();
    let key = ui.scope_id().with("playlist-find");
    if playlists.len() >= PLAYLIST_FIND_FROM {
        let frame = ui.ctx().cumulative_frame_nr();
        let kept = ui.ctx().data(|d| d.get_temp::<(u64, String)>(key)).filter(|(seen, _)| seen + 1 >= frame);
        let just_opened = kept.is_none();
        if let Some((_, words)) = kept {
            find = words;
        }
        let field = search_field(ui, &mut find, "Find a playlist", ui.available_width().max(200.0));
        if just_opened {
            field.request_focus();
        }
        ui.ctx().data_mut(|d| d.insert_temp(key, (frame, find.clone())));
        ui.add_space(4.0);
    }
    let shown = playlists_found(playlists, &find);
    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        if shown.is_empty() {
            ui.label(RichText::new(NO_MATCHING_PLAYLISTS).color(pal().dim));
        }
        for list in shown {
            if ui.button(&list.name).clicked() {
                act = Some(Act::Edit(Edit::Add(list.clone(), songs())));
                ui.close();
            }
        }
    });
    act
}

/// A cover with a title and subtitle underneath. Returns true when clicked.
/// A cover with its name underneath. Some(false) when it was clicked (open it),
/// Some(true) when the play button on a video's cover was (play it right here).
/// A card: its cover, name and subtitle. Gives `Some(true)` when its play button was
/// clicked, `Some(false)` when the card was, and the page of an artist named in the
/// subtitle when that was.
fn card(ui: &mut Ui, c: &Card, kind: Kind, width: f32) -> (Option<bool>, egui::Response, Option<Nav>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, width + 46.0), Sense::click());
    let rect = snap(ui, rect);
    if !ui.is_rect_visible(rect) {
        return (None, resp, None);
    }
    let p = pal();
    // The artists, when the subtitle is their names, link to their pages (drawn over
    // the card, so a click on one does not also open it).
    let line = Rect::from_min_size(pos2(rect.left(), rect.top() + width + 26.0), vec2(width, 16.0));
    let names = c.by.iter().map(|b| b.0.as_str()).collect::<Vec<_>>().join(", ");
    let linked = !c.by.is_empty() && c.by.iter().any(|b| !b.1.is_empty()) && names == c.sub;
    // (Over an artist's name the card is still the one hovered.)
    let hovered = resp.hovered() || (linked && ui.rect_contains_pointer(line));
    if hovered {
        ui.painter().rect_filled(rect.expand(7.0), 6.0, p.hover);
    }
    let art = Rect::from_min_size(rect.min, vec2(width, width));
    let round = if kind == Kind::Artist { width / 2.0 } else { 4.0 };
    card_cover(ui, art, c, round, kind);
    // The cover lightens a touch under the pointer, so the card plainly answers it.
    if hovered {
        ui.painter().rect_filled(art, round, p.lift());
    }
    text_in(ui, Rect::from_min_size(pos2(rect.left(), art.bottom() + 7.0), vec2(width, 18.0)), &c.name, 14.0, p.text);
    let to_artist = if linked { name_links(ui, line, &c.by, 12.0, ("card", resp.id), "") } else { text_in(ui, line, &c.sub, 12.0, p.dim); None };
    // Anything with songs behind it can be played from its cover: the button shows
    // while the pointer is on the card, and a click on it does not open the page.
    let playable = plays_from_card(kind, c);
    // Offline (see `net`), a radio or a crate is greyed: its songs come from the internet.
    if (kind == Kind::Radio || crate::dig::card_needs_net(&c.id)) && !crate::net::up() {
        ui.painter().rect_filled(art, round, p.bg.gamma_multiply(0.6));
        let resp = resp.on_hover_text(crate::net::NEEDS);
        return (None, resp, None);
    }
    if playable && (hovered || resp.is_pointer_button_down_on()) {
        let button = Rect::from_center_size(art.right_bottom() - vec2(26.0, 26.0), vec2(36.0, 36.0));
        let over = ui.rect_contains_pointer(button);
        round_play(ui, button.center(), 18.0, over);
        if over {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                return (Some(true), resp, None);
            }
        }
    }
    (resp.clicked().then_some(false), resp, to_artist)
}

/// Home's "On repeat" leaves out what the listener turned down, as its other rows do:
/// a song (also under another id), or its artist.
#[cfg(test)]
#[test]
fn on_repeat_leaves_out_what_was_turned_down() {
    let song = |uri: &str, name: &str, by: &str| Track { uri: uri.into(), name: name.into(), artists: by.into(), ..Default::default() };
    let (gone, same, theirs, kept) = (song("spotify:track:RepeatGone01", "Repeat Gone", "Repeat Band"), song("deezer:9900001", "Repeat Gone", "Repeat Band"), song("spotify:track:RepeatArtist1", "Other", "Repeat Passed Artist"), song("spotify:track:RepeatKept01", "Repeat Kept", "Repeat Band"));
    let mut row = crate::shelf("On repeat", Kind::YtVideo, Vec::new());
    row.row = crate::HOME_ROW_REPEAT;
    row.tracks = vec![gone.clone(), same, theirs, kept.clone()];
    let mut passed = crate::dig::song_passes(&gone);
    passed.push((1, crate::lyrics::norm("Repeat Passed Artist"), "Repeat Passed Artist".into()));
    let uris: Vec<String> = without_passed(&row, &passed).tracks.iter().map(|t| t.uri.clone()).collect();
    assert_eq!(uris, [kept.uri]);
}

#[cfg(test)]
#[test]
fn counts_set_thousands_apart() {
    assert_eq!([count(0), count(999), count(1000), count(12480), count(1234567)], ["0", "999", "1,000", "12,480", "1,234,567"]);
}

#[cfg(test)]
#[test]
fn the_download_question_counts_in_plain_english() {
    assert_eq!(ask_songs(1, 6), "1 song (5 of 6 are here already)");
    assert_eq!(ask_songs(5, 6), "5 songs (1 of 6 is here already)");
    assert_eq!(ask_songs(1, 1), "1 song");
    assert_eq!(ask_songs(1200, 1200), "1,200 songs");
    assert_eq!(ask_songs(2, 1502), "2 songs (1,500 of 1,502 are here already)");
}

#[cfg(test)]
mod fit_title_tests {
    use super::fit_title;
    use unicode_segmentation::UnicodeSegmentation;

    /// A face where each character as seen is one wide, a wide one (kana, hangul,
    /// emoji) two, and "…" one.
    fn width(s: &str) -> f32 {
        s.graphemes(true).map(|g| if g == "…" || g.starts_with(|c: char| (c as u32) < 0x1100) { 1.0 } else { 2.0 }).sum()
    }

    fn fit(title: &str, room: f32) -> String {
        let shown = fit_title(title, room, width);
        assert!(width(&shown) <= room.max(1.0), "{title:?} in {room}: {shown:?} is too wide");
        shown
    }

    #[test]
    fn titles_are_cut_after_noise_then_at_a_whole_word() {
        let table: &[(&str, f32, &str)] = &[
            // Whole when it fits, noise and all.
            ("Kanye West - Dark Matter", 30.0, "Kanye West - Dark Matter"),
            ("Kanye West - Dark Matter (Official Music Video)", 60.0, "Kanye West - Dark Matter (Official Music Video)"),
            // The upload's noise goes first.
            ("Kanye West - Dark Matter (Official Music Video)", 30.0, "Kanye West - Dark Matter"),
            ("Avicii - Wake Me Up (Official Video) | HD", 19.0, "Avicii - Wake Me Up"),
            ("Juice WRLD - Lucid Dreams (Lyrics)", 30.0, "Juice WRLD - Lucid Dreams"),
            // Then after a whole word, the dash before it dropped too.
            ("Kanye West - Dark Matter", 20.0, "Kanye West - Dark…"),
            ("Kanye West - Dark Matter", 15.0, "Kanye West…"),
            ("Kanye West - Dark Matter (Official Music Video)", 20.0, "Kanye West - Dark…"),
            // Mid-word when a whole word would leave more than 30% of the room empty.
            ("Supercalifragilistic expialidocious", 30.0, "Supercalifragilistic…"),
            ("Supercalifragilistic expialidocious", 32.0, "Supercalifragilistic expialidoc…"),
            ("Pneumonoultramicroscopicsilicovolcanoconiosis", 10.0, "Pneumonou…"),
            // feat., remixes and live takes are never noise.
            ("Kids See Ghosts - Feel The Love (feat. Pusha T) [Official Audio]", 47.0, "Kids See Ghosts - Feel The Love (feat. Pusha T)"),
            ("Kids See Ghosts - Feel The Love (feat. Pusha T) [Official Audio]", 44.0, "Kids See Ghosts - Feel The Love (feat.…"),
            ("Old Town Road (Remix) (Official Video)", 22.0, "Old Town Road (Remix)"),
            ("Nirvana - About a Girl (Live) [HD]", 30.0, "Nirvana - About a Girl (Live)"),
            ("Song (Sped Up) [Official Audio]", 15.0, "Song (Sped Up)"),
            ("Song (Slowed + Reverb) (Official Audio)", 22.0, "Song (Slowed + Reverb)"),
            ("Here Comes The Sun (Remastered 2019)", 24.0, "Here Comes The Sun…"),
            ("Here Comes The Sun (Remastered 2019)", 30.0, "Here Comes The Sun (Remastere…"),
            // Non-Latin text: no spaces to end at, so between characters.
            ("【MV】YOASOBI「アイドル」Official Music Video", 20.0, "YOASOBI「アイドル」"),
            ("【MV】YOASOBI「アイドル」Official Music Video", 14.0, "YOASOBI「アイ…"),
            ("Sigur Rós - Hoppípolla", 13.0, "Sigur Rós…"),
            ("BTS (방탄소년단) 'Dynamite' Official MV", 18.0, "BTS (방탄소년단)…"),
            // Emoji stay whole: a family, a skin tone, a flag.
            ("Family 👨‍👩‍👧‍👦👨‍👩‍👧‍👦 Song", 11.0, "Family 👨‍👩‍👧‍👦…"),
            ("Thumbs 👍🏽👍🏽👍🏽 up", 12.0, "Thumbs 👍🏽👍🏽…"),
            ("Flags 🇯🇵🇰🇷🇫🇷 tour", 11.0, "Flags 🇯🇵🇰🇷…"),
            ("Daft Punk - One More Time (Official Video) 🎵✨", 30.0, "Daft Punk - One More Time 🎵✨"),
            // An accent made of two characters stays on its letter.
            ("Cafe\u{301}tacvba", 5.0, "Cafe\u{301}…"),
            // A title of nothing but brackets is cut like any other.
            ("(Official Music Video)", 12.0, "(Official…"),
            // Nothing, or no room at all.
            ("", 10.0, ""),
            ("", 0.0, ""),
            ("Kanye West", 0.5, "…"),
        ];
        for (title, room, shown) in table {
            assert_eq!(fit(title, *room), *shown, "{title:?} in {room}");
        }
    }
}

/// A song added to the queue is said as what became of it: Play next only where it does
/// play next (in a party only its host steers it is added at the end), and nothing when
/// the party takes no more of this listener's for now (it says so itself).
#[cfg(test)]
#[test]
fn a_song_queued_in_a_party_is_said_as_what_became_of_it() {
    assert_eq!(queued_words(true, true, None), Some("Playing next"));
    assert_eq!(queued_words(false, true, None), Some("Added to queue"));
    assert_eq!(queued_words(true, false, Some(3)), Some("Added to queue"));
    assert_eq!(queued_words(false, false, Some(1)), Some("Added to queue"));
    assert_eq!(queued_words(true, false, Some(0)), None);
    assert_eq!(queued_words(false, false, Some(0)), None);
}

/// The side panel for a party's guest: a song played from the party's queue or from For
/// You is asked of the host as the guest may (skipped to, or they're asked about
/// leaving), For You leaves out what waits in the party's queue, and its Not interested
/// is only where the song's menu has it.
#[cfg(test)]
#[test]
fn the_side_panel_s_songs_play_for_a_party_s_guest_as_the_host_allows() {
    assert!(for_you_passes(false, false));
    assert!(!for_you_passes(true, false) && !for_you_passes(false, true));
    let src = include_str!("views.rs");
    let code = &src[..src.find("#[cfg(test)]").unwrap()];
    // The party's queue: its cover's play button and a double-click do something.
    let queue = &code[code.find("id_salt((\"room-queue\"").unwrap()..code.find("Picked for you").unwrap()];
    assert!(queue.contains("if did.play {\n                        play = Some((i, t.clone()));"));
    assert!(queue.contains("if crate::along::capability().outcome(crate::along::Action::QueueClick) != crate::along::Outcome::Party {\n                    player.play_tracks(vec![t], 0);"));
    assert!(queue.contains("crate::along::ask(crate::along::Ask::Move(t.uri.clone(), i, 0))"));
    // For You.
    let for_you = &code[code.find("fn suggested_ui").unwrap()..code.find("fn for_you_passes").unwrap()];
    assert!(for_you.contains("match crate::along::room_queue() {"));
    assert!(for_you.contains("if crate::along::capability().outcome(crate::along::Action::ForYou) == crate::along::Outcome::Leave {"));
    assert!(for_you.contains("player.play_tracks(vec![fresh[i].clone()], 0);"));
    assert!(!for_you.contains("&[crate::songs::SongAction::NotInterested], &mut"));
}

#[cfg(test)]
#[test]
fn a_party_guest_cannot_change_repeat_and_the_host_and_solo_still_can() {
    for repeat in [Repeat::Off, Repeat::All, Repeat::Track] {
        assert!(repeat_after(repeat, true).is_none());
    }
    assert!(repeat_after(Repeat::Off, false) == Some(Repeat::All));
    assert!(repeat_after(Repeat::All, false) == Some(Repeat::Track));
    assert!(repeat_after(Repeat::Track, false) == Some(Repeat::Off));
}

impl App {
    /// What this frame shows, for `--speed` (see `speed`).
    fn speed_seen(&self) -> crate::speed::Seen {
        let page = match &self.nav {
            Some(Nav::Home) => "home",
            Some(Nav::Liked) => "liked",
            Some(Nav::Playlist(_)) => "playlist",
            Some(Nav::Album(_)) => "album",
            Some(Nav::Artist(_)) => "artist",
            Some(Nav::Search(_)) => "search",
            Some(Nav::Radio(_)) => "radio",
            Some(Nav::NowPlaying) => "now",
            Some(Nav::YouTube(link)) if link.starts_with("crates:") => "dig",
            Some(Nav::YouTube(_)) => "youtube",
            Some(Nav::Shelf(_)) => "shelf",
            Some(Nav::Settings) => "settings",
            Some(Nav::Stats) => "stats",
            None => "",
        };
        let mut seen = crate::speed::Seen { page, visit: self.visit, done: !self.loading && self.page_error.is_none(), tracks: self.page.tracks.len(), sections: self.page.sections.len(), library: !self.lib_hidden, ..Default::default() };
        if let Some(p) = &self.player {
            let s = p.state.locked();
            seen.song = s.current().map(|t| t.uri.clone());
            seen.sounding = s.playing && !s.loading;
            seen.picked = s.queue.iter().filter(|t| s.picked(&t.uri)).count();
            let pos = s.position_ms();
            seen.chapter = self.chapters.as_ref().filter(|(uri, list)| seen.song.as_ref() == Some(uri) && !list.is_empty()).and_then(|(_, list)| list.iter().rposition(|(ms, _)| *ms <= pos));
            if self.queue_tab == 1 && self.side_open() {
                let suggested = self.suggested.as_ref().filter(|(uri, _)| seen.song.as_ref() == Some(uri)).and_then(|(_, list)| list.as_ref());
                seen.foryou = suggested.map_or(0, Vec::len);
            }
        }
        seen.video = crate::speed::video_drawn();
        seen
    }
}

#[cfg(test)]
#[test]
fn the_visualiser_across_the_app_is_whole_at_every_step_between_its_depths() {
    // Behind the tiles at rest on the pages, over them the moment it leaves, and never
    // less than the whole of it between the two.
    assert_eq!(wide_viz_depths(0.0, true), (1.0, 0.0));
    assert_eq!(wide_viz_depths(1.0, true), (0.0, 1.0));
    for i in 0..=100 {
        let (behind, front) = wide_viz_depths(i as f32 / 100.0, true);
        assert!((behind + front - 1.0).abs() < 1e-6 && behind >= 0.0 && front >= 0.0, "{i}");
    }
}

/// The visualiser across the app passes from behind the tiles to over the page on the
/// one curve its place and strength move on: steadily, not all of it over the page a
/// third of the way there (which showed it whole over every tile at once).
#[cfg(test)]
#[test]
fn the_visualiser_across_the_app_changes_depth_on_the_curve_it_moves_on() {
    let mut last = 0.0;
    for i in 0..=100 {
        let forward = i as f32 / 100.0;
        let (behind, front) = wide_viz_depths(forward, true);
        assert_eq!(front, egui::emath::easing::cubic_in_out(forward), "{i}");
        assert_eq!(front, wide_viz_near(forward), "{i}");
        assert!(front >= last && behind == 1.0 - front, "{i}");
        last = front;
    }
    // Where the old one was already all over the page, most of it is still behind.
    let (behind, front) = wide_viz_depths(0.35, true);
    assert!(front < 0.2 && behind > 0.8, "{front}");
    assert_eq!(wide_viz_depths(0.5, true), (0.5, 0.5));
    assert_eq!((wide_viz_near(-1.0), wide_viz_near(2.0)), (0.0, 1.0));
}

/// With no place on Now Playing to go to (Theater, a video, no visualiser there) the
/// visualiser across the app never comes over the page: it stays behind the tiles.
#[cfg(test)]
#[test]
fn the_visualiser_across_the_app_stays_behind_with_no_place_on_now_playing() {
    for i in 0..=100 {
        assert_eq!(wide_viz_depths(i as f32 / 100.0, false), (1.0, 0.0), "{i}");
    }
}

/// In a short window Now Playing's visualiser gives way to the cover and the words
/// under it, and is left out rather than drawn as a sliver; with room it is as tall
/// as it always was.
#[cfg(test)]
#[test]
fn now_playing_s_visualiser_gives_way_to_the_cover_and_its_words() {
    for (wide, has_words, stacked) in [(false, false, false), (false, true, false), (false, true, true), (true, false, false), (true, true, false), (true, true, true)] {
        let least = now_art_least(wide, has_words, stacked);
        for fact_lines in 0..=3 {
            let text_h = now_text_h(false, fact_lines);
            for full_h in 150..=1400 {
                let full_h = full_h as f32;
                let tall = now_viz_fit(full_h, has_words, least, text_h, f32::INFINITY);
                let said = format!("{wide} {has_words} {stacked} {fact_lines} {full_h}");
                assert!(tall == 0.0 || tall >= NOW_VIZ_LEAST, "{said}");
                assert!(tall <= now_viz_height(full_h, has_words), "{said}");
                // What is left above it holds the switches, the cover and its words.
                if tall > 0.0 {
                    assert!(full_h - tall - NOW_VIZ_GAP - NOW_SWITCHES >= least + text_h - 1e-3, "{said}");
                }
                // From the usual page up, as tall as ever, whatever the picture's room.
                if full_h >= NOW_USUAL_H {
                    assert_eq!(tall, now_viz_height(full_h, has_words), "{said}");
                }
                // Below it, the picture keeps the share of the page it has there, at
                // most half, wherever the visualiser is drawn; where the width holds the
                // picture back, nothing is given way for it.
                if tall > 0.0 && full_h < NOW_USUAL_H {
                    let usual = (NOW_USUAL_H - NOW_SWITCHES - NOW_VIZ_GAP - now_viz_height(NOW_USUAL_H, has_words) - text_h) / NOW_USUAL_H;
                    assert!(full_h - tall - NOW_VIZ_GAP - NOW_SWITCHES - text_h >= full_h * usual.min(0.5) - 1e-3, "{said}");
                }
                let held = now_viz_fit(full_h, has_words, least, text_h, least);
                assert_eq!(held, { let t = now_viz_height(full_h, has_words).min((full_h - NOW_SWITCHES - NOW_VIZ_GAP - least - text_h).max(0.0)); if t < NOW_VIZ_LEAST { 0.0 } else { t } }, "{said}");
            }
        }
    }
    // About the page's room in a window at its least height (540 points): the plain
    // height would leave the cover and its words short; fitted, it is shorter. (With
    // the cover held to its least by the width.)
    let (full_h, text_h) = (344.0, now_text_h(false, 1));
    assert!(full_h - now_viz_height(full_h, false) - NOW_VIZ_GAP - NOW_SWITCHES < 90.0 + text_h);
    assert_eq!(now_viz_fit(full_h, false, 90.0, text_h, 90.0), 97.0);
    // With the width to grow, the cover keeps its share of the page (43% without
    // lyrics and a line of facts) and the visualiser, with too little left, steps out.
    assert_eq!(now_viz_fit(full_h, false, 90.0, text_h, 460.0), 0.0);
    // With less room still, it is left out rather than squeezed under its least.
    assert_eq!(now_viz_fit(290.0, false, 90.0, text_h, 90.0), 0.0);
    // The usual window at Larger (a 403-point room): beside lyrics the cover was 160
    // points over a 105-point visualiser; now it keeps half the page, 201.5 points,
    // over a 63.5-point one.
    let (full_h, text_h) = (403.0, now_text_h(false, 0));
    let tall = now_viz_fit(full_h, true, 110.0, text_h, 520.0);
    assert!((tall - 63.5).abs() < 1e-3, "{tall}");
    assert!((full_h - tall - NOW_VIZ_GAP - NOW_SWITCHES - text_h - full_h / 2.0).abs() < 1e-3);
    // And in the usual window, in every layout and with any lines of facts, nothing
    // moves.
    for has_words in [false, true] {
        for fact_lines in 0..=3 {
            for most in [0.0, 297.0, 520.0, f32::INFINITY] {
                assert_eq!(now_viz_fit(NOW_USUAL_H, has_words, 90.0, now_text_h(false, fact_lines), most), now_viz_height(NOW_USUAL_H, has_words));
            }
        }
    }
}

/// The lyrics come out the size they always were in JetBrains Mono, and about as wide
/// in another font, a narrow one held to a quarter larger.
#[cfg(test)]
#[test]
fn lyrics_are_sized_for_the_font_s_letters() {
    assert_eq!(lyric_sizes(false, 0.6), (22.0, 17.0));
    // Segoe UI and Bahnschrift: held to the most.
    assert_eq!(lyric_sizes(false, 0.454), (21.25 * 22.0 / 17.0, 21.25));
    assert_eq!(lyric_sizes(false, 0.465), (21.25 * 22.0 / 17.0, 21.25));
    // Cascadia Code: within half a point of JetBrains Mono (the sung line's half
    // point grown with it, 22/17).
    let (big, small) = lyric_sizes(false, 0.586);
    assert!((small - 17.0).abs() < 0.5 && (big - 22.0).abs() < 0.5 * 22.0 / 17.0, "{big} {small}");
    // A wider face than JetBrains Mono is never set smaller than it.
    assert_eq!(lyric_sizes(false, 0.7), (22.0, 17.0));
    for em in [0.3, 0.454, 0.586, 0.6, 0.8] {
        assert_eq!(lyric_sizes(true, em), (18.0, 15.0));
    }
}

/// The room under Now Playing's switches in the usual window (1280 by 800, library
/// folded, queue shut, visualiser on, beside lyrics): 1122 by 381 points.
#[cfg(test)]
fn usual_now_top() -> Rect {
    let full = Rect::from_min_size(pos2(98.0, 68.0), vec2(1122.0, 588.0));
    let viz = now_viz_height(full.height(), true);
    Rect::from_min_max(pos2(full.left(), full.top() + NOW_SWITCHES), pos2(full.right(), full.bottom() - viz - NOW_VIZ_GAP))
}

/// One pill for the video: a click goes Off, Video, Theater, Off; in a narrow window
/// Off, Video, Off. Its label is "Video" (dim) while off.
#[cfg(test)]
#[test]
fn the_video_pill_cycles_off_video_theater() {
    use VideoMode::*;
    assert_eq!((Off.next(true), Video.next(true), Theater.next(true)), (Video, Theater, Off));
    assert_eq!((Off.next(false), Video.next(false)), (Video, Off));
    assert_eq!((VideoMode::of(false, true, true), VideoMode::of(true, false, true), VideoMode::of(true, true, true), VideoMode::of(true, true, false)), (Off, Video, Theater, Video));
    assert_eq!((Off.label(), Video.label(), Theater.label()), ("Video", "Video", "Theater"));
    // Three clicks from where the settings start (video on, Theater off) come back to it.
    let start = VideoMode::of(config::Config::default().video, config::Config::default().theater, true);
    assert_eq!(start.next(true).next(true).next(true), start);
}

/// Sync shows only with a video showing or lyrics that follow the song.
#[cfg(test)]
#[test]
fn sync_shows_only_with_a_video_or_synced_lyrics() {
    assert!(sync_shown(true, false) && sync_shown(false, true) && sync_shown(true, true));
    assert!(!sync_shown(false, false));
}

/// The video starts at 0.65 of the width beside the lyrics, and a drag holds it to
/// 0.3-0.75 of it: laid out, it takes that share, and tempo, key and samples are
/// behind the pill unless pinned.
#[cfg(test)]
#[test]
fn the_video_takes_065_at_first_and_drags_between_030_and_075() {
    assert!(!config::Config::default().pin_track_info);
    let top = Rect::from_min_size(pos2(0.0, 0.0), vec2(1244.0, 2000.0));
    let at = |share: f32| now_layout_in(top, true, true, false, share, 0, NOW_LYRICS_MOST).art.width() / top.width();
    assert!((at(config::Config::default().video_share) - 0.65).abs() < 0.01, "{}", at(0.65));
    assert!(at(config::video_share_held(0.1)) > 0.29 && at(config::video_share_held(0.99)) < 0.76);
    // Dragged a little either way, the video moves with it: no step, no snap.
    assert!(at(0.66) > at(0.65) && at(0.64) < at(0.65) && (at(0.651) - at(0.65)).abs() < 0.005);
}

/// In the usual window the cover and the video sit where they always have, to the
/// point: beside the lyrics, a 297-point cover leaves the lyrics 785 points, and the
/// video at half the width is held to 528 by the height and leaves them 554.
#[cfg(test)]
#[test]
fn now_playing_s_usual_layout_is_where_it_always_was() {
    let top = usual_now_top();
    assert!((top.height() - 381.12).abs() < 1e-3, "{top:?}");
    let text_h = now_text_h(false, 0);
    let cover = now_layout(top, false, true, false, 0.5, 0);
    let side = top.height() - text_h;
    assert!((side - 297.12).abs() < 1e-3);
    let info = Rect::from_min_size(top.min, vec2(side, side + text_h));
    assert_eq!(
        cover,
        NowLayout {
            side,
            art: Rect::from_min_size(top.min, vec2(side, side)),
            info,
            text: Rect::from_min_max(pos2(top.left(), top.top() + side + 12.0), info.max),
            lyrics: Rect::from_min_max(pos2(top.left() + side + 40.0, top.top()), pos2(top.right(), info.bottom())),
            stacked: false,
        }
    );
    assert!((cover.lyrics.width() - 784.88).abs() < 1e-2, "{}", cover.lyrics.width());
    let video = now_layout(top, true, true, false, 0.5, 0);
    let side = side * 16.0 / 9.0;
    let info = Rect::from_min_size(top.min, vec2(side, side * 9.0 / 16.0 + text_h));
    assert_eq!(
        video,
        NowLayout {
            side,
            art: Rect::from_min_size(top.min, vec2(side, side * 9.0 / 16.0)),
            info,
            text: Rect::from_min_max(pos2(top.left(), top.top() + side * 9.0 / 16.0 + 12.0), info.max),
            lyrics: Rect::from_min_max(pos2(top.left() + side + 40.0, top.top()), pos2(top.right(), info.bottom())),
            stacked: false,
        }
    );
    assert!((video.side - 528.21).abs() < 1e-2 && (video.lyrics.width() - 553.79).abs() < 1e-2, "{video:?}");
    // Nor with lines of samples under the cover, or the video at its least share: the
    // lyrics stay short of their measure, from the cover to the page's right edge.
    for (wide, share, fact_lines) in [(false, 0.5, 1), (false, 0.5, 2), (true, 0.3, 0), (true, 0.3, 2)] {
        let l = now_layout(top, wide, true, false, share, fact_lines);
        assert!(l.lyrics.width() < NOW_LYRICS_MOST && l.info.left() == top.left() && l.lyrics.right() == top.right(), "{l:?}");
    }
}

/// In a wide window the lyrics are held to a measure and centred with the picture;
/// Theater and a narrow (stacked) page are as before.
#[cfg(test)]
#[test]
fn now_playing_s_lyrics_are_held_to_a_measure_in_a_wide_window() {
    // A maximised 2560 by 1440 window: a page some 2400 points wide.
    let top = Rect::from_min_size(pos2(98.0, 104.0), vec2(2400.0, 1000.0));
    let l = now_layout(top, false, true, false, 0.5, 0);
    assert_eq!(l.side, 520.0);
    assert_eq!(l.lyrics.width(), NOW_LYRICS_MOST);
    let margin = (2400.0 - 520.0 - 40.0 - NOW_LYRICS_MOST) / 2.0;
    assert_eq!(l.art.left(), top.left() + margin);
    assert_eq!(l.lyrics.right(), top.right() - margin);
    assert_eq!(l.art.top(), top.top());
    // The video too, at its share of the page.
    let v = now_layout(top, true, true, false, 0.5, 0);
    assert_eq!(v.lyrics.width(), NOW_LYRICS_MOST);
    assert!((v.info.left() - top.left() - (top.right() - v.lyrics.right())).abs() < 1e-3);
    // Theater keeps the lyrics running to the edge.
    let t = now_layout(top, true, true, true, 0.7, 0);
    assert_eq!((t.info.left(), t.lyrics.right()), (top.left(), top.right()));
    // Stacked, as before.
    let narrow = Rect::from_min_size(top.min, vec2(600.0, 700.0));
    let st = now_layout(narrow, false, true, false, 0.5, 0);
    assert!(st.stacked && st.lyrics.left() == narrow.left() && st.lyrics.right() == narrow.right());
}

/// However wide or tall the page, Now Playing's picture, its words and the lyrics
/// stay inside it and clear of each other, a narrow page stacks them, and each kept to
/// its least and most. (Where the room is shorter than the least picture and its words,
/// which the visualiser gives way to keep, only the sizes are held.)
#[cfg(test)]
#[test]
fn now_playing_s_layout_holds_on_any_page() {
    let overlap = |a: Rect, b: Rect| (a.right().min(b.right()) - a.left().max(b.left())).max(0.0) * (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0);
    let inside = |r: Rect, top: Rect| r.left() >= top.left() - 1e-3 && r.right() <= top.right() + 1e-3 && r.top() >= top.top() - 1e-3 && r.bottom() <= top.bottom() + 1e-3;
    for w in (300..=2600).step_by(13) {
        for h in (250..=1400).step_by(17) {
            let top = Rect::from_min_size(pos2(40.0, 30.0), vec2(w as f32, h as f32));
            for (wide, has_words, theater) in [(false, false, false), (false, true, false), (true, false, false), (true, true, false), (true, false, true), (true, true, true)] {
                for fact_lines in 0..=3 {
                    for share in [0.3, 0.5, 0.8] {
                        let l = now_layout(top, wide, has_words, theater, share, fact_lines);
                        let said = format!("{w}x{h} wide {wide} words {has_words} theater {theater} facts {fact_lines} share {share}: {l:?}");
                        assert_eq!(l.stacked, has_words && top.width() < 620.0, "{said}");
                        let (least, most) = match (wide, has_words, l.stacked) {
                            (true, false, _) => (160.0, 3200.0),
                            (true, true, true) => (70.0 * 16.0 / 9.0, 200.0 * 16.0 / 9.0),
                            (true, true, false) => (200.0, 2400.0),
                            (false, false, _) => (90.0, 460.0),
                            (false, true, true) => (70.0, 200.0),
                            (false, true, false) => (110.0, 520.0),
                        };
                        assert!(l.side >= least - 1e-3 && l.side <= most + 1e-3, "{said}");
                        assert!((l.art.width() - l.side).abs() < 1e-3, "{said}");
                        assert!((l.art.height() - if wide { l.side * 9.0 / 16.0 } else { l.side }).abs() < 1e-3, "{said}");
                        // The picture, its words and the lyrics never overlap.
                        assert!(overlap(l.art, l.text) < 1e-3, "{said}");
                        if has_words {
                            for r in [l.art, l.text, l.info] {
                                assert!(overlap(r, l.lyrics) < 1e-3, "{said}");
                            }
                        } else {
                            assert_eq!(l.lyrics, Rect::NOTHING, "{said}");
                        }
                        // (As before this test: a stacked video is sized by the page's height
                        // alone, so in a page narrower than that it runs past the right edge.)
                        // Beside the picture (outside Theater) the lyrics are held to their
                        // measure, and the two are centred in the page; in Theater they
                        // run to its right edge.
                        if has_words && !l.stacked {
                            if theater {
                                assert_eq!(l.lyrics.right(), top.right(), "{said}");
                            } else {
                                assert!(l.lyrics.width() <= NOW_LYRICS_MOST + 1e-3, "{said}");
                                assert!(((l.info.left() - top.left()) - (top.right() - l.lyrics.right())).abs() < 1e-2, "{said}");
                                assert!((l.lyrics.left() - l.info.right() - 40.0).abs() < 1e-3, "{said}");
                            }
                        }
                        let fits = top.height() >= now_art_least(wide, has_words, l.stacked) + now_text_h(theater, fact_lines) && !(l.stacked && wide && l.side > top.width());
                        if fits {
                            for r in [l.art, l.info, l.text] {
                                assert!(inside(r, top), "{said}");
                            }
                            if has_words {
                                assert!(inside(l.lyrics, top), "{said}");
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The party's head count is drawn only where it clears the menu button beside it.
#[cfg(test)]
#[test]
fn the_party_s_head_count_is_left_out_where_it_would_run_into_the_menu() {
    assert!(party_count_fits(120.0, 36.0, 172.0));
    assert!(!party_count_fits(120.0, 36.0, 171.0));
    assert!(!party_count_fits(150.0, 44.0, 180.0));
}

/// Search's All tab: SoundCloud's songs too, after YouTube's and the records', so a
/// search only SoundCloud answers shows them; the other tabs only their own.
#[cfg(test)]
#[test]
fn search_s_all_tab_has_soundcloud_s_songs_after_the_rest() {
    let of = [1u8, 2, 3, 2, 1];
    let tab_of = |i: usize| of[i];
    assert_eq!(search_tab_shows((0..5).collect(), 0, true, tab_of), [0, 2, 4, 1, 3]);
    assert_eq!(search_tab_shows(vec![3, 1, 0], 0, false, tab_of), [3, 1, 0]);
    assert_eq!(search_tab_shows((0..5).collect(), 2, true, tab_of), [1, 3]);
    assert_eq!(search_tab_shows((0..5).collect(), 1, true, tab_of), [0, 4]);
    assert_eq!(search_tab_shows(vec![1, 3], 0, true, tab_of), [1, 3]);
}

/// Share is on lists of songs, not on an artist's, a search's or Home's; and what the
/// listener is told says how many of their own files were left out, or why nothing was
/// shared.
#[cfg(test)]
#[test]
fn share_is_on_lists_and_says_what_was_left_out() {
    let card = Card::default();
    for nav in [Nav::Playlist(card.clone()), Nav::Liked, Nav::Album("x".into()), Nav::Radio(card.clone()), Nav::YouTube("crate:Amapiano".into()), Nav::YouTube(format!("{}AbCdEfGh_-", crate::SHARED_LIST))] {
        assert!(shares_as_list(Some(&nav), "", false));
    }
    assert!(shares_as_list(Some(&Nav::YouTube("https://www.youtube.com/playlist?list=PL1".into())), "youtube", true));
    assert!(!shares_as_list(Some(&Nav::YouTube("https://www.youtube.com/watch?v=x".into())), "youtube", false));
    assert!(!shares_as_list(Some(&Nav::artist(card.clone())), "", false) && !shares_as_list(Some(&Nav::Home), "", false) && !shares_as_list(None, "", false));
    use crate::share::Shared;
    let l = crate::share::Link { id: "AbCdEfGh_-".into(), url: "L".into(), expires_at: crate::now_secs() + 86_400, delete_token: "t".repeat(32) };
    assert_eq!(share_said("Friday", &Shared::Link(l.clone(), 0)).0.map(|l| l.url).as_deref(), Some("L"));
    assert!(share_said("Friday", &Shared::Link(l.clone(), 2)).1.contains("2 songs from your own files were left out"));
    assert!(share_said("Friday", &Shared::Link(l, 1)).1.contains("1 song from your own files was left out"));
    let (link, said) = share_said("Mine", &Shared::OnlyOwn);
    assert!(link.is_none() && said.contains("aren't uploaded as links"));
}

#[cfg(test)]
mod hero_layout_tests {
    use super::{HERO_HEIGHT, HERO_PAD, hero_layout};
    use eframe::egui::{Rect, pos2, vec2};

    /// Every part of the top result card is inside its padding, whatever its width, and
    /// the play button overlaps none of the rest.
    #[test]
    fn hero_card_parts_stay_inside_and_clear_of_the_play_button() {
        for width in [260.0, 320.0, 380.0, 420.0] {
            let card = Rect::from_min_size(pos2(40.0, 300.0), vec2(width, HERO_HEIGHT));
            let l = hero_layout(card);
            let inside = card.shrink(HERO_PAD - 0.5);
            for (name, r) in [("art", l.art), ("title", l.title), ("meta", l.meta), ("play", l.play)] {
                assert!(inside.contains_rect(r), "{name} {r:?} outside {inside:?} at {width}");
                assert!(r.width() > 0.0 && r.height() > 0.0, "{name} empty at {width}");
            }
            for (name, r) in [("art", l.art), ("title", l.title), ("meta", l.meta)] {
                assert!(!l.play.intersects(r), "play overlaps {name} at {width}");
            }
            assert!(l.title.top() >= l.art.bottom() && l.meta.top() >= l.title.bottom());
        }
    }
}

#[cfg(test)]
mod popups_part1_tests {
    use super::*;

    #[test]
    fn any_overlay_open_guards_every_previously_missing_surface() {
        let ctx = egui::Context::default();
        assert!(!overlay_is_open(OverlayFlags::default(), &ctx, true));

        // Previously missing App fields must all report open.
        for (name, flags) in [
            ("download_ask", OverlayFlags { download_ask: true, ..Default::default() }),
            ("export_ask", OverlayFlags { export_ask: true, ..Default::default() }),
            ("download_fails", OverlayFlags { download_fails: true, ..Default::default() }),
            ("video_full", OverlayFlags { video_full: true, ..Default::default() }),
            ("popup_was_open", OverlayFlags { popup_was_open: true, ..Default::default() }),
            ("shortcuts", OverlayFlags { shortcuts: true, ..Default::default() }),
            ("feedback", OverlayFlags { feedback: true, ..Default::default() }),
        ] {
            assert!(overlay_is_open(flags, &ctx, true), "{name} should be guarded");
        }
        // Shortcuts is excluded when checking `include_shortcuts = false` so Ctrl+/ can close it.
        assert!(!overlay_is_open(OverlayFlags { shortcuts: true, ..Default::default() }, &ctx, false));

        // Floating member_stats card must be guarded.
        let m = crate::along::Member { id: "peer-1".into(), name: "Alex".into(), status: String::new(), lead: true, who: String::new() };
        crate::member_stats::open(&ctx, &m);
        assert!(crate::member_stats::is_open(&ctx));
        assert!(overlay_is_open(OverlayFlags::default(), &ctx, true));

        // Any open egui::Popup (Sync popover, Settings ComboBox, etc.) must be guarded.
        let ctx2 = egui::Context::default();
        assert!(!overlay_is_open(OverlayFlags::default(), &ctx2, true));
        let pid = egui::Id::unique("test-sync-popup");
        egui::Popup::open_id(&ctx2, pid);
        assert!(egui::Popup::is_any_open(&ctx2));
        assert!(overlay_is_open(OverlayFlags::default(), &ctx2, true));
        egui::Popup::close_id(&ctx2, pid);
        assert!(!overlay_is_open(OverlayFlags::default(), &ctx2, true));
    }

    /// The toast's height is stamped with its frame inside a real frame without hanging
    /// (egui's context lock isn't reentrant), and a toast is dismissed only once its time
    /// is up: not on the frame it was made on, where it is still fading in.
    #[test]
    fn toast_height_is_stamped_without_deadlock_and_a_fresh_toast_stays() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let ctx = egui::Context::default();
            let mut stamps = Vec::new();
            for h in [30.0f32, 42.0] {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let ctx = ui.ctx().clone();
                    record_toast_height(&ctx, h);
                    stamps.push((ctx.cumulative_frame_nr(), ctx.data(|d| d.get_temp::<(u64, f32)>(egui::Id::unique("toast-h")))));
                });
                out.textures_delta.clear();
            }
            let _ = tx.send(stamps);
        });
        let stamps = rx.recv_timeout(Duration::from_secs(10)).expect("recording the toast's height hung: a reentrant egui lock");
        assert_eq!(stamps.len(), 2);
        for (frame, stamp) in &stamps {
            assert_eq!(*stamp, Some((*frame, if *frame == stamps[0].0 { 30.0 } else { 42.0 })));
        }
        assert_eq!(stamps[1].0, stamps[0].0 + 1);

        for ttl in [8.0, 20.0] {
            assert!(!toast_expired(0.0, ttl), "a fresh toast is not dismissed");
            assert_eq!(toast_alpha(0.0, ttl), 0.0, "it starts its fade-in from nothing");
            assert!(!toast_expired(ttl - 0.01, ttl));
            assert!(toast_expired(ttl, ttl));
            assert!(toast_expired(ttl + 1.0, ttl));
        }
    }

    #[test]
    fn floating_toast_fades_clamps_renders_outside_page_ui_and_dismisses() {
        // Smooth fade-in, steady plateau, fade-out, and expiry.
        assert_eq!(toast_alpha(-0.1, 8.0), 0.0);
        assert_eq!(toast_alpha(0.0, 8.0), 0.0);
        assert!((toast_alpha(0.09, 8.0) - 0.5).abs() < 1e-3);
        assert_eq!(toast_alpha(1.0, 8.0), 1.0);
        assert_eq!(toast_alpha(7.0, 8.0), 1.0);
        assert!(toast_alpha(7.85, 8.0) > 0.0 && toast_alpha(7.85, 8.0) < 1.0);
        assert_eq!(toast_alpha(8.0, 8.0), 0.0);
        assert_eq!(toast_alpha(12.0, 20.0), 1.0);
        assert_eq!(toast_alpha(20.0, 20.0), 0.0);

        // Width clamping across narrow & wide windows.
        assert_eq!(toast_width(240.0), 220.0);
        assert_eq!(toast_width(400.0), 352.0);
        assert_eq!(toast_width(1400.0), 520.0);

        // Headless egui render (not tied to page_ui: works identically on Now Playing / Settings / Stats).
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(900.0, 600.0));
        let anchor = pos2(450.0, 490.0);
        let mut toast_rect = Rect::NOTHING;
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            let (act, h) = render_floating_toast(ui.ctx(), anchor, toast_width(900.0), 1.0, "Invite link copied", false, false, false, false);
            assert_eq!(act, None);
            assert!(h > 20.0);
        });
        out.textures_delta.clear();
        // Verify the floating toast layer/area is positioned inside the viewport.
        if let Some(r) = ctx.memory(|m| m.area_rect(egui::Id::unique("app-toast"))) {
            toast_rect = r;
        }
        assert!(toast_rect.width() > 40.0 && toast_rect.height() > 20.0);
        assert!(screen.contains_rect(toast_rect), "toast {toast_rect:?} escaped screen {screen:?}");

        // Clicking the right-edge × dismiss control returns ToastAct::Dismiss.
        let x_pos = pos2(toast_rect.right() - 22.0, toast_rect.center().y);
        let mut dismissed = false;
        for events in [
            vec![egui::Event::PointerMoved(x_pos)],
            vec![
                egui::Event::PointerMoved(x_pos),
                egui::Event::PointerButton { pos: x_pos, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() },
            ],
            vec![
                egui::Event::PointerMoved(x_pos),
                egui::Event::PointerButton { pos: x_pos, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() },
            ],
        ] {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                let (act, _) = render_floating_toast(ui.ctx(), anchor, toast_width(900.0), 1.0, "Invite link copied", false, false, false, false);
                dismissed |= act == Some(ToastAct::Dismiss);
            });
            out.textures_delta.clear();
        }
        assert!(dismissed, "clicking dismiss × should return ToastAct::Dismiss");
    }

    #[test]
    fn dialog_width_clamping_and_local_edit_blank_title_validation() {
        // Narrow viewport clamps to min_w; wide viewport clamps to max_w; mid viewport tracks margin.
        assert_eq!(modal_width(260.0, 40.0, 280.0, 400.0), 280.0);
        assert_eq!(modal_width(380.0, 40.0, 280.0, 400.0), 340.0);
        assert_eq!(modal_width(1920.0, 40.0, 280.0, 400.0), 400.0);
        assert_eq!(modal_width(300.0, 32.0, 260.0, 340.0), 268.0);
        assert_eq!(modal_width(200.0, 32.0, 260.0, 380.0), 260.0);
        assert_eq!(modal_width(1200.0, 48.0, 280.0, 520.0), 520.0);

        // local_edit_ui blank-title validation blocks saving empty or whitespace-only titles.
        assert!(!local_edit_can_save(""));
        assert!(!local_edit_can_save("   "));
        assert!(!local_edit_can_save("\t\n "));
        assert!(local_edit_can_save("Nights"));
        assert!(local_edit_can_save("  Nights  "));
    }
}

#[cfg(test)]
mod popups_part2_tests {
    use super::*;

    fn seen(visit: u64) -> crate::ShareSeen {
        crate::ShareSeen { key: "k".into(), kept: 3, skipped: 0, link: None, busy: false, copied_at: None, visit }
    }

    /// The Share popover opened on one page is never shown (nor its Delete link acted
    /// on) on the next: its state is the visit's own, and its button's id too.
    #[test]
    fn share_popover_state_never_carries_over_to_another_page() {
        let s = seen(4);
        assert!(share_shown(Some(&s), 4).is_some());
        assert!(share_shown(Some(&s), 5).is_none(), "a share from the page left showed on the next");
        assert!(share_shown(None, 4).is_none());
        assert_ne!(egui::Id::unique(share_button_salt(4)), egui::Id::unique(share_button_salt(5)));
        // Its popup is another's once the visit changes: the one left open isn't this page's.
        let ctx = egui::Context::default();
        let open = egui::Id::unique(share_button_salt(4)).with("popup");
        egui::Popup::open_id(&ctx, open);
        assert!(!egui::Popup::is_id_open(&ctx, egui::Id::unique(share_button_salt(5)).with("popup")));
    }

    #[test]
    fn share_popover_says_working_then_link_copied_for_two_seconds() {
        let now = std::time::Instant::now();
        assert_eq!(share_status(&crate::ShareSeen { busy: true, ..seen(1) }, now), ShareStatus::Working);
        assert_eq!(share_status(&seen(1), now), ShareStatus::Idle);
        let link = crate::share::Link { id: "AbCdEfGh_-".into(), url: "L".into(), expires_at: crate::now_secs() + 86_400, delete_token: "t".repeat(32) };
        let copied = crate::ShareSeen { link: Some(link), copied_at: Some(now), ..seen(1) };
        assert!(matches!(share_status(&copied, now + std::time::Duration::from_millis(500)), ShareStatus::Copied(left) if (left - 1.5).abs() < 0.01));
        assert_eq!(share_status(&copied, now + std::time::Duration::from_millis(2100)), ShareStatus::Idle);
        // Busy again (deleting it): working, not copied.
        assert_eq!(share_status(&crate::ShareSeen { busy: true, ..copied }, now), ShareStatus::Working);
    }

    /// On a narrow window the queue opens as a drawer over the page (not nowhere), and
    /// while it's open it counts as over the app, so Escape closes it and no more.
    #[test]
    fn narrow_windows_open_the_queue_as_a_drawer_that_counts_as_an_overlay() {
        // (Asked for there: on its own it stays shut, see the test below.)
        assert_eq!(queue_as(false, true, 700.0, false), QueueAs::Hidden);
        assert_eq!(queue_as(true, true, 999.0, false), QueueAs::Drawer);
        assert_eq!(queue_as(true, true, 1000.0, false), QueueAs::Side);
        assert_eq!(queue_as(true, true, 759.0, true), QueueAs::Drawer);
        assert_eq!(queue_as(true, true, 760.0, true), QueueAs::Side);
        assert_eq!(queue_as(true, true, 900.0, true), QueueAs::Side);
        assert_eq!(queue_as(true, false, 999.0, false), QueueAs::Hidden);
        assert_eq!(queue_as(true, false, 759.0, true), QueueAs::Hidden);
        for room in [200.0, 300.0, 340.0, 900.0] {
            let w = queue_drawer_width(room);
            assert!((260.0..=340.0).contains(&w), "drawer {w} for {room}");
        }
        let ctx = egui::Context::default();
        assert!(!overlay_is_open(OverlayFlags::default(), &ctx, true));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| mark_queue_drawer(ui.ctx()));
        out.textures_delta.clear();
        assert!(queue_drawer_shown(&ctx));
        assert!(overlay_is_open(OverlayFlags::default(), &ctx, true));
        assert!(overlay_is_open(OverlayFlags::default(), &ctx, false));
        // Not drawn for two frames: closed, and no longer over the app.
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
            out.textures_delta.clear();
        }
        assert!(!queue_drawer_shown(&ctx) && !overlay_is_open(OverlayFlags::default(), &ctx, true));
    }

    /// A new window too narrow for the queue beside the page starts with its drawer shut
    /// (it covered half the playlist's header until closed), a wide one with the queue
    /// docked as ever. The drawer opens when asked for, stays through a resize, and one
    /// that was closed is not opened again by widening or narrowing the window.
    #[test]
    fn a_narrow_window_starts_with_the_queue_drawer_shut_and_a_wide_one_docks_it() {
        // As the app starts: the queue wanted, no drawer asked for.
        let (show, drawer) = QUEUE_AT_START;
        assert!(show && !drawer);
        for w in [860.0, 999.0, 400.0] {
            assert_eq!(queue_as(show, drawer, w, false), QueueAs::Hidden, "{w}");
            assert!(!side_open(show, drawer, true));
        }
        for w in [1000.0, 1280.0] {
            assert_eq!(queue_as(show, drawer, w, false), QueueAs::Side, "{w}");
        }
        assert!(side_open(show, drawer, false));
        // Narrowed and widened without being touched: docked again, never a drawer.
        assert_eq!(queue_as(show, drawer, 1280.0, false), QueueAs::Side);
        // Asked for on the narrow window (the Queue button): the drawer, kept through
        // a resize there and back.
        let asked = |open: bool, narrow: bool| (open, open && narrow);
        let (show, drawer) = asked(true, true);
        assert_eq!(queue_as(show, drawer, 860.0, false), QueueAs::Drawer);
        assert!(side_open(show, drawer, true));
        assert_eq!(queue_as(show, drawer, 1280.0, false), QueueAs::Side);
        assert_eq!(queue_as(show, drawer, 860.0, false), QueueAs::Drawer);
        // Closed: it stays closed, however wide the window gets.
        let (show, drawer) = asked(false, true);
        for w in [860.0, 1280.0, 860.0] {
            assert_eq!(queue_as(show, drawer, w, false), QueueAs::Hidden, "{w}");
        }
        // Opened beside the page of a wide window, it is not a drawer when narrowed.
        let (show, drawer) = asked(true, false);
        assert_eq!(queue_as(show, drawer, 1280.0, false), QueueAs::Side);
        assert_eq!(queue_as(show, drawer, 860.0, false), QueueAs::Hidden);
        assert_eq!(queue_as(show, drawer, 1280.0, false), QueueAs::Side);
    }

    #[test]
    fn playlist_find_matches_any_case_and_keeps_the_whole_list_for_no_words() {
        let card = |name: &str| Card { id: name.to_lowercase(), name: name.into(), ..Default::default() };
        let lists = [card("Late Night Drive"), card("GYM"), card("Sunday morning"), card("night shift")];
        assert_eq!(playlists_found(&lists, "").len(), 4);
        assert_eq!(playlists_found(&lists, "   ").len(), 4);
        let night: Vec<&str> = playlists_found(&lists, "NIGHT").iter().map(|c| c.name.as_str()).collect();
        assert_eq!(night, ["Late Night Drive", "night shift"]);
        assert_eq!(playlists_found(&lists, " gym ").len(), 1);
        assert!(playlists_found(&lists, "polka").is_empty());
        assert!(playlist_matches("Sunday morning", "MORN") && !playlist_matches("Sunday morning", "evening"));
        assert_eq!(PLAYLIST_FIND_FROM, 6);
    }

    /// The Audio popover names the equalizer as Settings does (the one setting), and
    /// its device list falls back to System default, never panicking, when the pick
    /// is empty, unplugged or there are no devices at all.
    #[test]
    fn audio_popover_presets_match_settings_and_devices_fall_back_to_the_default() {
        assert_eq!(crate::settings::eq_named(false, &crate::eq::PRESETS[1].1), "Off");
        for (name, shape) in crate::eq::PRESETS.iter().filter(|(n, _)| *n != "Flat") {
            assert_eq!(crate::settings::eq_named(true, shape), *name);
        }
        let mut odd = [0.0; 10];
        odd[3] = 4.5;
        assert_eq!(crate::settings::eq_named(true, &odd), "Custom");

        let listed = vec!["Speakers".to_owned(), "Headphones".to_owned()];
        let on = |rows: &[DeviceRow]| rows.iter().filter(|r| r.on).map(|r| r.label.clone()).collect::<Vec<_>>();
        // No pick: System default, then each device.
        let rows = device_rows("", "", &listed);
        assert_eq!(rows.len(), 3);
        assert_eq!(on(&rows), ["System default"]);
        assert_eq!(rows[0].name, "");
        // Picked and plugged in: lit.
        assert_eq!(on(&device_rows("Headphones", "Headphones", &listed)), ["Headphones"]);
        // Picked but unplugged: System default lit, the pick said not to be there.
        let gone = device_rows("USB DAC", "USB DAC", &listed);
        assert_eq!(on(&gone), ["System default"]);
        assert_eq!(gone.last().map(|r| (r.label.as_str(), r.note.as_deref())), Some(("USB DAC", Some("not plugged in"))));
        // Failed to open (the pick let go of for this run): System default, the pick noted.
        let failed = device_rows("", "Headphones", &listed);
        assert_eq!(on(&failed), ["System default"]);
        assert_eq!(failed[2].note.as_deref(), Some("couldn't be opened"));
        // No devices at all: still System default, alone and lit.
        assert_eq!(on(&device_rows("Headphones", "", &[])), ["System default"]);
        assert_eq!(device_rows("", "", &[]).len(), 1);
        // Listing the PC's devices never panics, whatever there is.
        let _ = crate::output::output_devices();
    }

    #[test]
    fn asks_over_the_bar_never_stack_more_than_three_cards() {
        assert_eq!(asks_fit(0, 0), (0, 0));
        assert_eq!(asks_fit(0, 2), (2, 0));
        assert_eq!(asks_fit(0, 5), (3, 2));
        assert_eq!(asks_fit(1, 5), (2, 3));
        assert_eq!(asks_fit(2, 1), (1, 0));
        assert_eq!(asks_fit(3, 4), (0, 4));
        for ours in 0..=3 {
            for asks in 0..8 {
                let (fit, more) = asks_fit(ours, asks);
                assert!(ours + fit <= ASK_CARDS_MOST && fit + more == asks);
            }
        }
    }

    #[test]
    fn the_sort_menus_caret_is_drawn_inside_its_row() {
        let row = Rect::from_min_size(pos2(10.0, 20.0), vec2(170.0, 22.0));
        let caret = Rect::from_center_size(sort_caret_at(row), vec2(11.0, 11.0));
        assert!(row.contains_rect(caret), "caret {caret:?} outside {row:?}");
    }

    #[test]
    fn full_screen_video_controls_show_for_two_and_a_half_seconds() {
        assert!(video_hud_shows(0.0) && video_hud_shows(2.4));
        assert!(!video_hud_shows(2.5) && !video_hud_shows(10.0) && !video_hud_shows(-1.0));
    }
}

#[cfg(test)]
mod popups_part2_review_tests {
    use super::*;
    use egui::Pos2;

    const AT: egui::Modifiers = egui::Modifiers::NONE;

    /// One frame with these events, drawing `ui_fn` on a fixed-size screen.
    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, ui_fn: &mut dyn FnMut(&mut Ui)) {
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| ui_fn(ui));
        out.textures_delta.clear();
    }

    fn press(at: Pos2) -> Vec<egui::Event> {
        vec![egui::Event::PointerMoved(at), egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: AT }]
    }

    fn release(at: Pos2) -> Vec<egui::Event> {
        vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: AT }]
    }

    /// Where a menu's parts were drawn last frame, and whether it was drawn at all.
    #[derive(Clone, Copy)]
    struct Seen {
        button: Rect,
        find: Rect,
        pick: Rect,
        drawn: bool,
    }

    impl Default for Seen {
        fn default() -> Self {
            Seen { button: Rect::NOTHING, find: Rect::NOTHING, pick: Rect::NOTHING, drawn: false }
        }
    }

    /// What a playlist menu holds: a find box, then a playlist that closes it on a click.
    fn contents(ui: &mut Ui, seen: &mut Seen) {
        let mut words = String::new();
        seen.find = ui.add(egui::TextEdit::singleline(&mut words).hint_text("Find a playlist")).rect;
        let pick = ui.button("Late Night Drive");
        seen.pick = pick.rect;
        if pick.clicked() {
            ui.close();
        }
        seen.drawn = true;
    }

    /// Clicks `at` over two frames, then draws one more; whether the menu was drawn then.
    fn click(ctx: &egui::Context, at: Pos2, draw: &mut dyn FnMut(&mut Ui, &mut Seen), seen: &mut Seen) -> bool {
        for events in [press(at), release(at), vec![]] {
            seen.drawn = false;
            frame(ctx, events, &mut |ui| draw(ui, seen));
        }
        seen.drawn
    }

    /// Draws a `+` and its picker (`sticky`: as the page's `+` has it; else egui's
    /// default menu, which closes on any click).
    fn picker(sticky: bool) -> impl FnMut(&mut Ui, &mut Seen) {
        move |ui, seen| {
            let plus = ui.button("+");
            seen.button = plus.rect;
            let popup = if sticky { playlist_picker(&plus) } else { egui::Popup::menu(&plus) };
            popup.show(|ui| contents(ui, seen));
        }
    }

    #[test]
    fn the_pages_playlist_picker_stays_open_for_clicks_inside_it() {
        let ctx = egui::Context::default();
        let mut seen = Seen::default();
        let mut draw = picker(true);
        frame(&ctx, vec![], &mut |ui| draw(ui, &mut seen));
        assert!(!seen.drawn);
        assert!(click(&ctx, seen.button.center(), &mut draw, &mut seen), "the + didn't open its picker");
        // The find box: still open (it closed here before).
        assert!(click(&ctx, seen.find.center(), &mut draw, &mut seen), "clicking the find box closed the picker");
        // A playlist picked: closed.
        assert!(!click(&ctx, seen.pick.center(), &mut draw, &mut seen), "picking a playlist left the picker open");
        // Open again, then a click outside it: closed.
        assert!(click(&ctx, seen.button.center(), &mut draw, &mut seen));
        assert!(!click(&ctx, pos2(700.0, 550.0), &mut draw, &mut seen), "a click outside left the picker open");

        // The control: egui's default menu does close on the same click, so the test
        // above tells the two apart.
        let ctx = egui::Context::default();
        let mut seen = Seen::default();
        let mut plain = picker(false);
        frame(&ctx, vec![], &mut |ui| plain(ui, &mut seen));
        assert!(click(&ctx, seen.button.center(), &mut plain, &mut seen));
        assert!(!click(&ctx, seen.find.center(), &mut plain, &mut seen), "egui's default menu no longer closes on inside clicks");
    }

    #[test]
    fn a_songs_add_to_playlist_submenu_stays_open_for_clicks_inside_it() {
        let ctx = egui::Context::default();
        let mut seen = Seen::default();
        let row = std::cell::Cell::new(Rect::NOTHING);
        let parent_open = std::cell::Cell::new(false);
        let mut draw = |ui: &mut Ui, seen: &mut Seen| {
            let more = ui.button("More");
            seen.button = more.rect;
            parent_open.set(false);
            egui::Popup::menu(&more).show(|ui| {
                parent_open.set(true);
                let r = ui.scope(|ui| crate::songs::submenu(ui, crate::songs::SongAction::AddToPlaylist, |ui| contents(ui, seen)));
                row.set(r.response.rect);
            });
        };
        frame(&ctx, vec![], &mut |ui| draw(ui, &mut seen));
        let more = seen.button;
        click(&ctx, more.center(), &mut draw, &mut seen);
        assert!(parent_open.get(), "the song menu didn't open");
        let open_sub = |draw: &mut dyn FnMut(&mut Ui, &mut Seen), seen: &mut Seen, row: Rect| {
            for _ in 0..3 {
                seen.drawn = false;
                frame(&ctx, vec![egui::Event::PointerMoved(row.center())], &mut |ui| draw(ui, seen));
            }
            seen.drawn
        };
        // Hovering Add to playlist opens its submenu.
        assert!(open_sub(&mut draw, &mut seen, row.get()), "hovering Add to playlist didn't open its submenu");
        // Its find box clicked: the submenu (and the song menu) stay.
        assert!(click(&ctx, seen.find.center(), &mut draw, &mut seen), "clicking the submenu's find box closed it");
        assert!(parent_open.get());
        // A playlist picked: closed.
        assert!(!click(&ctx, seen.pick.center(), &mut draw, &mut seen), "picking a playlist left the submenu open");

        // Open again, then a click outside every menu: all closed.
        click(&ctx, more.center(), &mut draw, &mut seen);
        assert!(parent_open.get());
        assert!(open_sub(&mut draw, &mut seen, row.get()));
        assert!(!click(&ctx, pos2(700.0, 550.0), &mut draw, &mut seen), "a click outside left the submenu open");
        assert!(!parent_open.get());
        assert!(matches!(crate::songs::sticky_menu().close_behavior, egui::PopupCloseBehavior::CloseOnClickOutside));
    }

    /// A party member's row: its status stays clear of the host's ⋯ (it ran 24 points
    /// under it), and a click anywhere on the row opens their stats card, as a click on
    /// their picture did.
    #[test]
    fn a_party_members_row_keeps_its_status_clear_of_the_more_button_and_opens_their_card() {
        let m = crate::along::Member { id: "peer-row".into(), name: "Alexandria Ocasio the Third of Her Name".into(), status: "Playing from SoundCloud, a status long enough to reach the end".into(), lead: false, who: String::new() };
        for width in [220.0f32, 280.0, 340.0] {
            let texts = crate::poster::guard::drawn(vec2(width, 60.0), |ui| member_row(ui, &m, true, false, true));
            assert!(texts.iter().any(|t| t.text == crate::songs::MORE), "{width}: the ⋯ is drawn");
            let over = crate::poster::guard::overlaps(&texts);
            assert!(over.is_empty(), "{width}: {over:#?}");
        }
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let screen = Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 60.0)));
        let at = pos2(150.0, 22.0);
        let press = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        assert!(!crate::member_stats::is_open(&ctx));
        for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: screen, events, ..Default::default() }, |ui| member_row(ui, &m, false, false, false));
            out.textures_delta.clear();
        }
        assert!(crate::member_stats::is_open(&ctx), "a click on the row opens the card");
    }

    /// One's own stats card over the window (Share my stats card, on the Stats page)
    /// holds Escape and Back (Escape went back a page under it, the Stats page gone
    /// from behind the card) and every shortcut (Space paused the music under it), as
    /// a dialog does; closed, they are the app's again.
    #[test]
    fn ones_own_stats_card_holds_escape_and_the_shortcuts() {
        let ctx = egui::Context::default();
        let none = OverlayFlags::default();
        assert!(!overlay_is_open(none, &ctx, true) && !shortcuts_held(none, &ctx));
        crate::member_stats::open_own(&ctx, None);
        assert!(crate::member_stats::own_is_open(&ctx));
        assert!(overlay_is_open_above_drawer(none, &ctx), "Escape and Back are the card's");
        assert!(overlay_is_open(none, &ctx, true) && overlay_is_open(none, &ctx, false));
        assert!(!drawer_takes_escape(true, none, &ctx), "nor the queue's drawer's under it");
        assert!(shortcuts_held(none, &ctx), "Space and the rest are held");
        // As the app says it each frame: Space under the card is no shortcut.
        let space = egui::RawInput { events: vec![egui::Event::Key { key: Key::Space, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE }], ..Default::default() };
        let mut acts = None;
        let mut out = ctx.run_ui(space, |ui| {
            keys::hold(ui.ctx(), shortcuts_held(none, ui.ctx()));
            acts = Some(keys::pressed(ui.ctx()));
        });
        out.textures_delta.clear();
        assert_eq!(acts, Some(Vec::new()), "Space reached the player under the card");
        // Closed (its own Escape, or a click outside), the app has them back.
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("own-stats-card-open"), false));
        assert!(!crate::member_stats::own_is_open(&ctx) && !shortcuts_held(none, &ctx) && !overlay_is_open(none, &ctx, true));
    }

    /// Every dialog and sheet keeps the shortcuts from what is under it (`keys::hold`,
    /// said once a frame in `App::ui` and read by every `keys::pressed` and `keys::hit`);
    /// a menu, the video filling the screen and nothing at all don't.
    #[test]
    fn every_dialog_holds_the_shortcuts_and_a_menu_does_not() {
        let none = OverlayFlags::default();
        let ctx = egui::Context::default();
        assert!(!shortcuts_held(none, &ctx));
        let windows: [(&str, OverlayFlags); 11] = [
            ("dialog", OverlayFlags { dialog: true, ..none }),
            ("shortcuts", OverlayFlags { shortcuts: true, ..none }),
            ("end_party_ask", OverlayFlags { end_party_ask: true, ..none }),
            ("local_edit", OverlayFlags { local_edit: true, ..none }),
            ("versions", OverlayFlags { versions: true, ..none }),
            ("news", OverlayFlags { news: true, ..none }),
            ("feedback", OverlayFlags { feedback: true, ..none }),
            ("save_to", OverlayFlags { save_to: true, ..none }),
            ("download_ask", OverlayFlags { download_ask: true, ..none }),
            ("export_ask", OverlayFlags { export_ask: true, ..none }),
            ("download_fails", OverlayFlags { download_fails: true, ..none }),
        ];
        for (name, f) in windows {
            assert!(shortcuts_held(f, &ctx), "shortcuts reached under {name}");
        }
        assert!(!shortcuts_held(OverlayFlags { popup_was_open: true, ..none }, &ctx));
        assert!(!shortcuts_held(OverlayFlags { video_full: true, ..none }, &ctx));
        // Every flag is on one side or the other: `shortcuts_held` names them all, with
        // no `..`, so a new one is a build error there until it is decided.
        let held = &include_str!("views.rs")[include_str!("views.rs").find("fn shortcuts_held(f: OverlayFlags, ctx: &egui::Context) -> bool {").unwrap()..];
        let held = &held[..held.find("\n}\n").unwrap()];
        assert!(held.contains("let OverlayFlags {") && !held.contains(".."));
        // One place says it, before anything reads a key; and only `keys` (which
        // closes the sheet by its own shortcut) reads past it.
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        let said = code.find("keys::hold(&ctx, shortcuts_held(self.overlay_flags(), &ctx));").expect("said each frame");
        for read in ["crate::scale::keep(&ctx, self.mini);", "self.top_bar(ui)", "self.player_bar(ui)", "self.keys(&ctx);"] {
            assert!(code.find(read).unwrap() > said, "{read} reads the keys before the hold is said");
        }
        let past = concat!("keys::pressed_", "anywhere(");
        assert_eq!(code.matches(past).count(), 1, "only `App::keys` reads past the hold");
        for other in [include_str!("main.rs"), include_str!("settings.rs"), include_str!("scale.rs"), include_str!("stats.rs")] {
            assert!(!other.contains(past));
        }
    }

    /// Escape closes the queue drawer only when nothing is over it: not when a menu
    /// opened from it was open (and Escape just closed it), nor under any dialog.
    #[test]
    fn escape_leaves_the_queue_drawer_open_under_a_menu_or_a_dialog() {
        let ctx = egui::Context::default();
        let none = OverlayFlags::default();
        assert!(drawer_takes_escape(true, none, &ctx));
        assert!(!drawer_takes_escape(false, none, &ctx));
        let over: [(&str, OverlayFlags); 12] = [
            ("popup_was_open", OverlayFlags { popup_was_open: true, ..none }),
            ("dialog", OverlayFlags { dialog: true, ..none }),
            ("shortcuts", OverlayFlags { shortcuts: true, ..none }),
            ("end_party_ask", OverlayFlags { end_party_ask: true, ..none }),
            ("local_edit", OverlayFlags { local_edit: true, ..none }),
            ("versions", OverlayFlags { versions: true, ..none }),
            ("news", OverlayFlags { news: true, ..none }),
            ("save_to", OverlayFlags { save_to: true, ..none }),
            ("download_ask", OverlayFlags { download_ask: true, ..none }),
            ("export_ask", OverlayFlags { export_ask: true, ..none }),
            ("download_fails", OverlayFlags { download_fails: true, ..none }),
            ("video_full", OverlayFlags { video_full: true, ..none }),
        ];
        for (name, f) in over {
            assert!(!drawer_takes_escape(true, f, &ctx), "Escape closed the drawer under {name}");
        }
        // A menu open now (opened from inside the drawer).
        egui::Popup::open_id(&ctx, egui::Id::unique("a-menu-in-the-drawer"));
        assert!(!drawer_takes_escape(true, none, &ctx));
        egui::Popup::close_all(&ctx);
        assert!(drawer_takes_escape(true, none, &ctx));
        // The drawer itself doesn't count as over the drawer, though it still counts as
        // over the app.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| mark_queue_drawer(ui.ctx()));
        out.textures_delta.clear();
        assert!(!overlay_is_open_above_drawer(none, &ctx) && overlay_is_open(none, &ctx, false));
        assert!(drawer_takes_escape(true, none, &ctx));
        // The shortcuts sheet counts as over the app only when asked, as before.
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
            out.textures_delta.clear();
        }
        let keys = OverlayFlags { shortcuts: true, ..none };
        assert!(overlay_is_open(keys, &ctx, true) && !overlay_is_open(keys, &ctx, false));
    }
}

#[cfg(test)]
mod mix_mode_tests {
    use super::{MIX_BAR_MODES, SEAM_MODES};
    use crate::transitions::TransitionMode;

    /// The Mix bar offers only the ways that blend; a seam's editor offers "No blend" too.
    #[test]
    fn the_mix_bar_hides_no_blend_and_a_seam_keeps_it() {
        assert!(!MIX_BAR_MODES.contains(&TransitionMode::HardCut));
        assert_eq!(MIX_BAR_MODES.map(TransitionMode::name), ["Fade", "Bass Swap", "Overlap", "Rise", "Auto (DJ)"]);
        assert_eq!(SEAM_MODES.map(TransitionMode::name), ["Fade", "Bass Swap", "Overlap", "Rise", "No blend"]);
        // (Still written and read as it always was.)
        assert_eq!(TransitionMode::HardCut.key(), "hard_cut");
        assert_eq!(TransitionMode::from_key("hard_cut"), TransitionMode::HardCut);
    }
}

#[cfg(test)]
mod playlist_header_tests {
    use super::*;

    /// The filter looks through the list as it is: a song taken out and another put in
    /// (as many as before) has the words made again, as does a name filled in.
    #[test]
    fn the_filter_follows_a_list_changed_without_changing_length() {
        let song = |uri: &str, name: &str| Track { uri: uri.into(), name: name.into(), ..Default::default() };
        let mut tracks = vec![song("youtube:aaaaaaaaaaa", "Low Tide"), song("youtube:bbbbbbbbbbb", "Static Bloom")];
        let stamp = |tracks: &[Track]| crate::arrange::stamp(tracks) as usize;
        let lowered = (stamp(&tracks), 3u64, vec!["low tide".to_owned(), "static bloom".to_owned()]);
        assert!(!lowered_is_stale(&lowered, stamp(&tracks), 2, 3));
        // One out, one in: as long as it was, and not the same.
        tracks.remove(0);
        tracks.push(song("youtube:ccccccccccc", "Ember Line"));
        assert!(lowered_is_stale(&lowered, stamp(&tracks), 2, 3));
        // A name filled in where it is.
        let mut named = vec![song("youtube:aaaaaaaaaaa", "Low Tide"), song("youtube:bbbbbbbbbbb", "Static Gloom")];
        assert!(lowered_is_stale(&lowered, stamp(&named), 2, 3));
        named[1].name = "Static Bloom".into();
        assert!(!lowered_is_stale(&lowered, stamp(&named), 2, 3));
        // Another page, or (as `Msg::Filled` says it) told to be made again.
        assert!(lowered_is_stale(&lowered, lowered.0, 2, 4));
        assert!(lowered_is_stale(&(usize::MAX, 3, lowered.2.clone()), lowered.0, 2, 3));
        // (Never trusted for a list of another length: it is read by each song's place.)
        assert!(lowered_is_stale(&lowered, lowered.0, 3, 3));
    }

    /// A toast keeps clear of "Save to" when the panel stands where it would be (opened
    /// from the player bar's heart): beside it, or above it on a narrow window.
    #[test]
    fn a_toast_keeps_clear_of_the_save_to_panel() {
        let (left, right, bottom) = (8.0, 980.0, 686.0);
        let usual = toast_place(left, right, bottom, None);
        assert_eq!(usual, (494.0, 686.0, 972.0));
        // The panel over the bar's heart: the toast goes to its right, where the room is.
        let panel = Rect::from_min_max(pos2(170.0, 300.0), pos2(536.0, 650.0));
        let (cx, y, span) = toast_place(left, right, bottom, Some(panel));
        assert_eq!((y, span), (bottom, right - 548.0));
        let pill = toast_width(span) + 30.0;
        assert!(cx - pill / 2.0 >= panel.right() && cx + pill / 2.0 <= right, "the toast is beside the panel, inside the page");
        // More room on its left: there.
        let panel = Rect::from_min_max(pos2(600.0, 300.0), pos2(966.0, 650.0));
        let (cx, _, span) = toast_place(left, right, bottom, Some(panel));
        assert!(cx + (toast_width(span) + 30.0) / 2.0 <= panel.left());
        // No room on either side (a narrow window): above the panel.
        let panel = Rect::from_min_max(pos2(150.0, 300.0), pos2(516.0, 650.0));
        assert_eq!(toast_place(left, 600.0, bottom, Some(panel)), (304.0, 292.0, 592.0));
        // A panel well above the bar (opened under a row's heart), or off the page's
        // span, is in no toast's way.
        assert_eq!(toast_place(left, right, bottom, Some(Rect::from_min_max(pos2(170.0, 100.0), pos2(536.0, 400.0)))), usual);
        assert_eq!(toast_place(left, right, bottom, Some(Rect::from_min_max(pos2(1000.0, 300.0), pos2(1366.0, 650.0)))), usual);
    }

    /// A playlist's row of buttons never runs past the page's edge, however many it
    /// has (Continue export and Export folder among them) and however narrow the
    /// page: it wraps. The filter, sort, chips, check and count are beside the buttons
    /// while they fit there, else on a row of their own under them, whole: on one row
    /// they were squeezed out at 1280 and 1440 wide, and the overflow widened the
    /// page, pushing the list's last columns off the window.
    #[test]
    fn the_playlist_header_wraps_inside_the_page() {
        let labels = ["Download", "Mix", "Save to library", "Share", "Continue export", "Export folder"];
        // (A long Spotify playlist: the filter box, sort, chips, check and "1234 songs".)
        let need = list_tools_w(1234, true, 80.0);
        assert_eq!(need, 150.0 + 10.0 + 58.0 + 10.0 + 30.0 + 10.0 + 80.0);
        assert_eq!(list_tools_w(1, false, 0.0), 0.0);
        assert_eq!(list_tools_w(12, false, 60.0), 58.0 + 10.0 + 60.0);
        assert!(list_tools_beside(need, need) && !list_tools_beside(need - 1.0, need));
        let mut beside_at = Vec::new();
        for width in [330.0_f32, 380.0, 460.0, 560.0, 700.0, 900.0, 1400.0] {
            let ctx = egui::Context::default();
            let (mut row, mut tools, mut right) = (Rect::NOTHING, Rect::NOTHING, 0.0);
            let mut buttons: Vec<Rect> = Vec::new();
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(2000.0, 600.0))), ..Default::default() }, |ui| {
                right = ui.cursor().left() + width;
                row = actions_row(ui, right, 38.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    buttons.push(ui.allocate_exact_size(vec2(38.0, 38.0), Sense::click()).0);
                    for label in labels {
                        buttons.push(chip_response(ui, label, false).rect);
                    }
                    buttons.push(round_more(ui, "page-more", "More").rect);
                    tools = list_tools(ui, need, |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        // (As the row draws them: all of it, at its narrowest.)
                        for w in [150.0, 24.0, 24.0, 30.0, 80.0] {
                            ui.allocate_exact_size(vec2(w, 28.0), Sense::hover());
                        }
                    });
                });
            });
            out.textures_delta.clear();
            assert!(row.right() <= right + 0.5, "width={width}: the row runs {} past the page", row.right() - right);
            for (i, b) in buttons.iter().enumerate() {
                assert!(b.right() <= right + 0.5 && b.left() >= row.left() - 0.5, "width={width}: button {i} is off the page: {b:?}");
                assert!(buttons[..i].iter().all(|a| !a.shrink(0.5).intersects(b.shrink(0.5))), "width={width}: button {i} is over another");
            }
            // All of the list's tools, inside the page and over no button.
            assert!(tools.right() <= right + 0.5 && tools.left() >= row.left() - 0.5, "width={width}: tools off the page: {tools:?}");
            assert!(tools.width() >= need - 0.5, "width={width}: tools squeezed to {}", tools.width());
            assert!(buttons.iter().all(|b| !b.shrink(0.5).intersects(tools.shrink(0.5))), "width={width}: tools over a button");
            let last = buttons.last().unwrap();
            beside_at.push((width, tools.top() < last.bottom() && tools.bottom() > last.top()));
        }
        // On a row of their own on a narrow page, beside the buttons on a wide one.
        assert_eq!(beside_at.first().map(|b| b.1), Some(false), "{beside_at:?}");
        assert_eq!(beside_at.last().map(|b| b.1), Some(true), "{beside_at:?}");
    }

    /// The header says how long the whole list plays for, after its count: hours and
    /// minutes, of the songs whose length is known. It is said only where it fits in
    /// the room left on its row (else the count alone, else nothing), so it never
    /// makes the row wider than the page.
    #[test]
    fn the_header_says_how_long_the_list_plays_for() {
        let song = |secs: u32| Track { duration_ms: secs * 1000, ..Default::default() };
        let said = |secs: &[u32]| length_said(&secs.iter().map(|s| song(*s)).collect::<Vec<_>>());
        assert_eq!(said(&[3 * 3600 + 12 * 60 + 59]).as_deref(), Some("3 hr 12 min"));
        assert_eq!(said(&[1800, 1800, 1799, 7200 - 1799]).as_deref(), Some("3 hr"));
        assert_eq!(said(&[200, 215, 185]).as_deref(), Some("10 min"));
        assert_eq!(said(&[59, 60]).as_deref(), Some("1 min"));
        assert_eq!(said(&[40]).as_deref(), Some("40 sec"));
        assert_eq!(said(&[3600 * 30]).as_deref(), Some("30 hr"));
        // Songs of no known length count for nothing; a list of only those says none.
        assert_eq!(said(&[0, 600, 0, 660]).as_deref(), Some("21 min"));
        assert_eq!((said(&[0, 0]), said(&[])), (None, None));
        // Nor do lengths known that come to under a second say "0 sec".
        let short = |ms: &[u32]| length_said(&ms.iter().map(|ms| Track { duration_ms: *ms, ..Default::default() }).collect::<Vec<_>>());
        assert_eq!((short(&[400]), short(&[400, 599, 0])), (None, None));
        assert_eq!(short(&[400, 600]).as_deref(), Some("1 sec"));
        // Milliseconds add up before they are rounded down, and a long list's don't overflow.
        assert_eq!(length_said(&[Track { duration_ms: 59_500, ..Default::default() }, Track { duration_ms: 500, ..Default::default() }]).as_deref(), Some("1 min"));
        assert_eq!(length_said(&vec![Track { duration_ms: u32::MAX, ..Default::default() }; 3]).as_deref(), Some("3579 hr 8 min"));
        // In the room there is: both, the count alone, or neither. (7 a letter, here.)
        let width = |words: &str| words.len() as f32 * 7.0;
        let (counted, timed) = ("60 songs", "60 songs, 3 hr 12 min");
        assert_eq!(counted_words(counted, Some(timed), 147.0, width), Some(timed));
        assert_eq!(counted_words(counted, Some(timed), 146.0, width), Some(counted));
        assert_eq!(counted_words(counted, Some(timed), 56.0, width), Some(counted));
        assert_eq!(counted_words(counted, Some(timed), 55.0, width), None);
        assert_eq!(counted_words(counted, None, 147.0, width), Some(counted));
        for room in [0.0_f32, 40.0, 56.0, 100.0, 147.0, 400.0] {
            assert!(counted_words(counted, Some(timed), room, width).is_none_or(|words| width(words) <= room));
        }
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        // The row is measured for the count with its length, and what is said is what fits.
        assert!(code.contains("let timed = length_said(&self.page.tracks).filter(|_| !view.only.any()).map(|length| format!(\"{counted}, {length}\"));"));
        assert!(code.contains("let counted_w = if artist.is_none() { said_w(ui, timed.as_deref().unwrap_or(&counted)) } else { 0.0 };"));
        assert!(code.contains("let words = counted_words(&counted, timed.as_deref(), room, |words| said_w(ui, words));"));
    }

    /// A playlist made here has its songs dragged into a new order, only while its
    /// rows are its songs' places: all of it in, unsorted and unfiltered. A song let
    /// go on a row takes that row; the page lists it so at once, the order is kept,
    /// and the message offers to undo it.
    #[test]
    fn songs_are_dragged_into_a_new_order_in_a_playlist_made_here() {
        use crate::arrange::{Only, Sort, View};
        let own = View::default();
        assert!(reorders(Some("own:1700000000000"), &own, "", 4, 4, false));
        assert!(reorders(Some("own:1700000000000"), &own, "  ", 4, 4, false));
        // One of Spotify's, an album or a search; sorted, filtered, typed into the
        // filter box; songs still coming in or left out; nothing to move.
        assert!(!reorders(Some("37i9dQZF1DXcBWIGoYBM5M"), &own, "", 4, 4, false));
        assert!(!reorders(None, &own, "", 4, 4, false));
        assert!(!reorders(Some("own:1"), &View { sort: Sort::Title, ..own }, "", 4, 4, false));
        assert!(!reorders(Some("own:1"), &View { only: Only { downloaded: true, ..Default::default() }, ..own }, "", 4, 4, false));
        assert!(!reorders(Some("own:1"), &own, "vela", 4, 4, false));
        assert!(!reorders(Some("own:1"), &own, "", 4, 4, true));
        assert!(!reorders(Some("own:1"), &own, "", 3, 4, false));
        assert!(!reorders(Some("own:1"), &own, "", 1, 1, false));
        // Where it lands: the row under the pointer, the nearest past either end.
        let rows: Vec<(usize, Rect)> = (5..9).map(|row| (row, Rect::from_min_size(pos2(0.0, 100.0 + (row - 5) as f32 * 60.0), vec2(400.0, 56.0)))).collect();
        assert_eq!(drop_row(&rows, 20.0), Some(5));
        assert_eq!(drop_row(&rows, 130.0), Some(5));
        assert_eq!(drop_row(&rows, 158.0), Some(6));
        assert_eq!(drop_row(&rows, 290.0), Some(8));
        assert_eq!(drop_row(&rows, 2000.0), Some(8));
        assert_eq!(drop_row(&[], 130.0), None);
        // Taken out and put in there: down, up, to either end; nowhere, nothing.
        let songs: Vec<Track> = ["a", "b", "c", "d"].iter().map(|u| Track { uri: (*u).into(), ..Default::default() }).collect();
        let moved = |from, to| moved_order(&songs, from, to).map(|o| o.join(""));
        assert_eq!(moved(0, 2).as_deref(), Some("bcad"));
        assert_eq!(moved(3, 1).as_deref(), Some("adbc"));
        assert_eq!(moved(0, 3).as_deref(), Some("bcda"));
        assert_eq!(moved(3, 0).as_deref(), Some("dabc"));
        assert_eq!((moved(2, 2), moved(4, 0), moved(0, 4)), (None, None, None));
        // The page follows, and the order kept is undone from the message.
        let mut page = songs.clone();
        crate::library::put_in_order(&mut page, &moved_order(&songs, 0, 2).unwrap());
        assert_eq!(page.iter().map(|t| t.uri.as_str()).collect::<String>(), "bcad");
        // Drawn and dragged for real: pressed on the first song, moved onto the third
        // and let go there. A press let go where it was is a click, and moves nothing;
        // nor does a drag in a list that isn't to be reordered.
        let tracks: Vec<Track> = ["a", "b", "c", "d"].iter().map(|u| Track { uri: format!("youtube:drag{u}{u}{u}{u}{u}{u}{u}"), name: (*u).into(), duration_ms: 60_000, ..Default::default() }).collect();
        let shown: Vec<usize> = (0..tracks.len()).collect();
        let dragged = |reorder: bool, to_row: usize| {
            let ctx = egui::Context::default();
            let held = std::cell::Cell::new(None);
            let at = |row: usize| pos2(200.0, 26.0 + row as f32 * ROW_H + ROW_H / 2.0);
            let (from, to) = (at(0), at(to_row));
            let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let frames = [vec![egui::Event::PointerMoved(from)], vec![button(from, true)], vec![egui::Event::PointerMoved(to)], vec![egui::Event::PointerMoved(to)], vec![button(to, false)]];
            let (mut moved, mut picked_up) = (None, false);
            for events in frames {
                let liked = |_: &str| false;
                let info = RowInfo { liked: &liked, playlist_id: Some("own:1700000000000"), view: own, dated: true, picked: false, playlists: &[], kept: false, drag: reorder.then_some(&held), one_album: false, surface: Surface::Playlist, headless: false };
                let mut act = None;
                let mut out = ctx.run_ui(egui::RawInput { events, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 600.0))), ..Default::default() }, |ui| {
                    track_rows(ui, &tracks, &shown, None, false, false, &info, &mut act, None);
                });
                out.textures_delta.clear();
                picked_up |= held.get() == Some(0);
                if let Some(Act::Move(from, to)) = act {
                    moved = Some((from, to));
                }
            }
            (moved, picked_up, held.get())
        };
        assert_eq!(dragged(true, 2), (Some((0, 2)), true, None));
        assert_eq!(dragged(true, 0), (None, false, None));
        assert_eq!(dragged(false, 2), (None, false, None));
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("drag: reorder.then_some(&drag)") && code.contains("self.edit(&ctx, Edit::Order(id, order, name));"));
        // (The table is drawn further down the file, past the first tests.)
        let rows = &src[src.find("\nfn track_rows(").unwrap()..src.find("\n/// A number with thousands set apart").unwrap()];
        assert!(rows.contains("if info.drag.is_some() { Sense::click_and_drag() } else { Sense::click() }") && rows.contains("*act = Some(Act::Move(from, to));"));
        let main_src = include_str!("main.rs");
        let edit = &main_src[main_src.find("            Edit::Order(id, order, name) => {").unwrap()..main_src.find("            Edit::Cover(id, pick) => {").unwrap()];
        assert!(edit.contains("library::reorder(&id, &order)") && edit.contains("library::put_in_order(&mut page.tracks, &order);") && edit.contains("undo = Some(Undo::Order(id, before));"));
        assert!(main_src.contains("Undo::Order(id, before) => drop(library::reorder(&id, &before)),"));
        // A drag never outlives its page: gone to another playlist made here with the
        // button still down, the row held was the first page's, not a place in this one.
        let go = &main_src[main_src.find("    fn go(&mut self, ctx: &egui::Context, nav: Nav) {").unwrap()..];
        let go = &go[..go.find("        // Pages that need no network.").unwrap()];
        assert!(go.contains("self.list_drag = None;"));
    }

    /// "Save to library" waits for all of a page's songs (clicked mid-load it saved
    /// only those in so far), and says "In your library" for what was saved from this
    /// very link, not for any playlist that happens to share its name.
    #[test]
    fn save_to_library_waits_for_the_songs_and_knows_what_it_saved() {
        assert_eq!(save_whole(false, false), ("Save to library", true, "Keeps all of it as a playlist of your own"));
        let (words, ready, _) = save_whole(false, true);
        assert!(words == "Save to library" && !ready);
        for loading in [false, true] {
            let (words, ready, _) = save_whole(true, loading);
            assert!(words == "In your library" && !ready);
        }
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("let kept = crate::library::kept_as(&source).is_some();"));
        assert!(code.contains("let (words, ready, hint) = save_whole(kept, self.loading);"));
        assert!(!code.contains("self.playlists.iter().any(|c| c.name == name)"));
        // Greyed while it waits, and its click does nothing then.
        let ctx = egui::Context::default();
        let (mut waiting, mut lit) = (true, false);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            waiting = chip_enabled(ui, "Save to library", false, false).enabled();
            lit = chip_enabled(ui, "In your library", true, true).enabled();
        });
        out.textures_delta.clear();
        assert!(!waiting && lit);
        // The whole page goes with it: its cover and what it was opened by.
        assert!(code.contains("Edit::Keep(crate::Kept { name, songs: self.page.tracks.clone(), mix: self.page.shared_mix.clone(), art: self.page.art.clone(), source })"));
    }

    /// An album's page has Save, and Saved once it is in the library (saved here or
    /// on Spotify): one click each way, on the album the page carries, and taking one
    /// out from the library's own list unsaves one saved here rather than hiding it.
    #[test]
    fn an_albums_page_saves_it_and_takes_it_out() {
        let album = |id: &str| Card { id: id.into(), ..Default::default() };
        let library = [album("deezer:1"), album("4aawyAB9vmqN3uQ7FjRGTy")];
        assert!(album_saved(&library, "deezer:1") && album_saved(&library, "4aawyAB9vmqN3uQ7FjRGTy"));
        assert!(!album_saved(&library, "deezer:2") && !album_saved(&[], "deezer:1"));
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("let saved = album_saved(&self.albums, &album.id);"));
        assert!(code.contains("act = Some(Act::SaveAlbum(album.clone(), !saved));"));
        assert!(code.contains("Some(Act::SaveAlbum(album, on)) => self.save_album(&ctx, album, on),"));
        let hide = &code[code.find("        if let Some(c) = hide {").unwrap()..];
        let (unsave, hidden) = (hide.find("self.save_album(&ctx, c, false);").unwrap(), hide.find("self.hide_from_library(&ctx, &c);").unwrap());
        assert!(unsave < hidden);
        // Nothing is asked of Spotify: one saved there is only hidden here.
        let main_src = include_str!("main.rs");
        let save = &main_src[main_src.find("    fn save_album(&mut self, ctx: &egui::Context, album: Card, on: bool) {").unwrap()..main_src.find("    fn go_back(&mut self, ctx: &egui::Context) {").unwrap()];
        assert!(save.contains("library::save_album(&album, on);") && save.contains("self.hide_from_library(ctx, &album);") && !save.contains("api"));
    }

    /// An emptied playlist keeps its row of buttons: its menu (rename, cover, pin,
    /// delete) and the check for changes were out of reach without it. Only what needs
    /// songs is left out of it.
    #[test]
    fn an_empty_playlist_keeps_its_menu_and_its_check_for_changes() {
        // Any list with songs; a playlist of the library's or one Spotify is asked about, empty.
        assert!(actions_row_shows(3, false, false, false));
        assert!(actions_row_shows(0, true, false, false));
        assert!(actions_row_shows(0, false, true, false));
        // An album or a search with nothing in it: no row.
        assert!(!actions_row_shows(0, false, false, false));
        // An artist's or a channel's page with no songs listed still has Follow, Artist
        // radio and its menu; a list from a link, Save to library; a pinned page, its pin.
        assert!(actions_row_shows(0, false, false, true));
        let src = include_str!("views.rs");
        let code = &src[..src.find("#[cfg(test)]").unwrap()];
        assert!(code.contains("if actions_row_shows(self.page.tracks.len(), self.page.playlist_id.is_some(), spotify_list && !self.loading, of_its_own) {"));
        assert!(code.contains("let of_its_own = followable(self.nav.as_ref(), &self.page).is_some() || (self.page.keepable && !self.loading) || self.page_pin().is_some() || !self.page.kin.is_empty();"));
        // (None of them asks for songs.)
        for free in ["if let Some(own) = &followable {", "if let Some(source) = crate::kept_source(self.nav.as_ref()).filter(|_| self.page.keepable) {", "if list.is_some() || pin.is_some() || radio.is_some() || kin_menu {"] {
            assert!(code.contains(free), "{free}");
        }
        assert!(!code.contains("if !self.page.tracks.is_empty() {\n                        ui.add_space(6.0);\n                        ui.horizontal(|ui| {"), "the row is no longer only for a list with songs");
        assert!(code.contains("actions_row(ui, page_right, if has_songs { 38.0 } else { 28.0 }, |ui| {") && code.contains("list_tools(ui, list_tools_w(n, spotify_list, counted_w), |ui| {"));
        // What plays, keeps or shares the songs is there only with some.
        for needs_songs in ["if has_songs && self.page.playlist_id.is_none() {", "if has_songs && play_button(ui, \"Play\")", "if has_songs && icon_button(ui, icons().shuffle", "if has_songs && !search_all && self.download_button(ui)", "mix_now.as_ref().filter(|_| has_songs)", "if has_songs && !self.loading && shares_as_list("] {
            assert!(code.contains(needs_songs), "{needs_songs}");
        }
    }
}
