use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub client_id: String,
    /// The version whose news was last shown (see `news`).
    pub seen_version: String,
    /// The Client ID of the listener's own Spotify developer app, for signing in
    /// through it; empty for nearly everyone, who sign in directly.
    pub own_app_id: String,
    /// The name the listener goes by here: set, it is used over Spotify's.
    pub profile_name: String,
    /// The tour was seen (finished or skipped). Settings from before it was there
    /// (0.5.0-beta.8 and earlier) say no: a returning listener is shown it once too.
    /// (beta.9 wrote yes for them unshown; that can't be told from a real finish, so
    /// it stands.)
    pub tour_seen: bool,
    /// The Spotify sign-in, and the Spotify session's own (librespot's credentials).
    /// These and the other tokens below are kept in secrets.bin, sealed, and never
    /// written here (see `secrets`); only read from here, from before that.
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub refresh_token: String,
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub spotify_session: String,
    /// Written by a noobify that seals them: an older one rewrites config.json without
    /// this, which says that what it signed out of is to be forgotten (see `secrets`).
    pub secrets_sealed: bool,
    /// Read from a config.json that was there and made sense; not when there was none,
    /// or it was set aside as damaged and they started afresh. Only then does a missing
    /// `secrets_sealed` say an older noobify wrote it.
    #[serde(skip, default = "yes")]
    pub from_file: bool,
    pub volume: f32,
    /// Show lyrics in the Now Playing view.
    pub lyrics: bool,
    /// How the line being sung is lit: 0 the whole line at once, 1 word by word where
    /// the words' times are known from what is heard (and the whole line where not).
    pub lyric_words: u8,
    /// Genius's notes on lines of the lyrics, marked under them and read by pointing
    /// at one (see `genius`): asked for in the background once the words show.
    pub genius_notes: bool,
    /// Even out loudness between songs that come from YouTube ("Volume normalization"
    /// on). How loud is `level_loud`; both together are `Config::level`.
    pub level_volume: bool,
    /// With `level_volume` on, level to -11 LUFS ("Loud") rather than -14 ("Normal").
    /// A field of its own, so settings from before it (and an older noobify reading
    /// these) keep the on/off they had: on is Normal until Loud is picked.
    pub level_loud: bool,
    /// "Work offline" (Settings): noobify stays off the internet (see `net`).
    pub work_offline: bool,
    /// How much disk the song bank may use, in GB.
    pub bank_gb: u32,
    /// Pages downloaded on purpose (their `page_key`s): their songs stay in the bank,
    /// like saved and liked ones, and songs added to them later come in too.
    pub kept_pages: Vec<String>,
    /// How much is got ready before it is played (see `playfirst`).
    pub fetching: crate::playfirst::Mode,
    /// The bank's size was picked in Settings (not left at the default): a bigger
    /// default later does not change it.
    pub bank_set: bool,
    /// Where the song bank is kept (see `bank_place`); empty for the default,
    /// `songbank` beside the settings. Only the bank moves: the profile stays put.
    pub bank_dir: String,
    /// A bank moved away from, with songs still in it that were in use when it moved:
    /// they follow on the next look (see `bank_place::drain`). Empty once all came.
    pub bank_from: String,
    /// When the song bank is full: 0 the least wanted songs make room, 1 everything but
    /// saved and liked songs goes.
    pub bank_full: u8,
    /// The keyboard's play/pause, next and previous keys control noobify.
    pub media_keys: bool,
    /// The shortcuts in `keys::GLOBAL` work from any app.
    pub global_keys: bool,
    /// The keys for them the listener picked; the rest are the defaults.
    pub anywhere_keys: crate::keys::Chosen,
    /// Visualiser look: 0 stage, 2 aurora, 3 classic, 4 off, 6 liquid horizon, 7 harmonic phase (see `scenes::LOOKS`).
    /// Aurora until one is chosen (`scenes::DEFAULT`); a choice saved stays.
    pub viz_style: u8,
    /// The visualiser is also drawn faintly behind every page while a song plays.
    pub viz_wide: bool,
    /// 1 once the visualiser across the app was switched on for everyone (from
    /// 0.5.0-beta.20 it starts on; see `viz_wide_once`).
    pub viz_wide_rev: u8,
    /// Before 0.3.5: whether the player bar had its spectrum (see `bar_viz`).
    pub viz_in_bar: bool,
    /// The player bar's visualiser: 1 a wave, 2 bars, 3 none, and from 0.5.9 the others of
    /// `barviz::BarVizKind`; 0 until it was moved over from `viz_in_bar`.
    pub bar_viz: u8,
    /// Colour theme, by its number in `theme::THEMES`: 1 dark, 2 midnight, 3 light, 4 ember, 6 clear, 8 sakura, 11 abyss. (0, 5, 7, 9 and 10 were others: see `settle_theme`.)
    #[serde(deserialize_with = "theme_number")]
    pub theme: u8,
    /// What the listener changed of the theme's colours (Settings, Theme colors):
    /// only what was changed, and not written at all until something is, so settings
    /// without it read as before and an older noobify passes over it.
    #[serde(default, skip_serializing_if = "crate::theme::ThemeOverrides::is_default")]
    pub theme_colors: crate::theme::ThemeOverrides,
    /// What is behind the tiles, on whichever theme.
    pub backdrop: crate::theme::Behind,
    /// The theme's colours are picked up from the picture behind it, as the theme Desktop
    /// had them (see `settle_theme`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub picture_colors: bool,
    /// How the accents move (see `hue`), and whether Party Mode is on.
    #[serde(skip_serializing_if = "crate::hue::ColorMotion::is_default")]
    pub color_motion: crate::hue::ColorMotion,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub party_mode: bool,
    /// The saved theme last picked (see `themes`), changed since or not; the look there was
    /// before it, where that is saved nowhere else; and whether a theme no longer offered
    /// was put with the saved ones.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub saved_theme: String,
    #[serde(deserialize_with = "crate::themes::lenient", skip_serializing_if = "Option::is_none")]
    pub look_before: Option<crate::themes::Look>,
    /// What the look above is made of: the theme beneath, and what the listener set over it
    /// (see `layers`, which keeps these and the fields together); and what there was before
    /// the last reset, remix or theme's text, to go back to.
    #[serde(deserialize_with = "crate::layers::lenient", skip_serializing_if = "Option::is_none")]
    pub layers: Option<Box<crate::layers::Layers>>,
    #[serde(deserialize_with = "crate::layers::lenient_before", skip_serializing_if = "Option::is_none")]
    pub layers_before: Option<Box<crate::layers::Before>>,
    /// Corners, spacing and borders (see `feel`).
    #[serde(skip_serializing_if = "crate::feel::Feel::is_default")]
    pub feel: crate::feel::Feel,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept_shelved: bool,
    /// The accents are the playing song's cover's, not the theme's (see
    /// `theme::song_accents`).
    pub song_accent: bool,
    /// The listener's own picture or loop, how it is framed and how it moves. Not written
    /// until there is one.
    #[serde(default, skip_serializing_if = "crate::own_wallpaper::OwnBackdrop::is_default")]
    pub own_wallpaper: crate::own_wallpaper::OwnBackdrop,
    /// When the queue is on its last song, add similar songs so the music carries on.
    pub autoplay: bool,
    /// Shuffle as last left: 0 off, 1 shuffle, 2 smart shuffle (see `player::State::modes`).
    pub shuffle: u8,
    /// Repeat as last left: 0 off, 1 all, 2 this song only.
    pub repeat: u8,
    /// Before 0.5.9: where the mini player was last left on the screen, where the overlay
    /// first comes.
    pub mini_pos: Option<[f32; 2]>,
    /// The overlay (see `overlay`): on, how it looks, and where on each monitor. Not written
    /// until something of it is picked.
    #[serde(deserialize_with = "crate::overlay::look::lenient", skip_serializing_if = "crate::overlay::look::Kept::is_default")]
    pub overlay: crate::overlay::look::Kept,
    /// The minimize button puts the window away in the system tray.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub to_tray: bool,
    /// The window is pinned (see `pin`): what that does, and where it was left.
    pub pin: bool,
    pub pin_top: bool,
    pub pin_lock: bool,
    pub pin_at: Option<[f32; 2]>,
    /// Text font: 0 Segoe UI with monospace accents, 1 JetBrains Mono (the default),
    /// 2 Cascadia Code, 3 Bahnschrift with monospace accents.
    pub font: u8,
    /// The text font by name where it is another (see `fonts`); `font` is what stands in for
    /// it, here and in a noobify that knows only those.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font_name: String,
    /// JetBrains Mono was picked by hand, not only what noobify comes in: the overlay is in it
    /// too then (see `fonts::install`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub font_mono: bool,
    /// 1 once the font list has Bahnschrift where Consolas was: a Consolas setting
    /// from before is moved to JetBrains Mono once, a monospace font like it.
    pub font_list: u8,
    /// Interface size: 0 the usual, 1 Large, 2 Larger (see `scale`).
    pub ui_size: u8,
    /// The equaliser: whether it is on, and each band's gain in dB (31 Hz to 16 kHz).
    pub eq_on: bool,
    pub eq: [f32; 10],
    /// Show the music video in Now Playing for songs that have an official one.
    pub video: bool,
    /// "Music video audio": what a song with no Sync choice of its own plays under its
    /// video (Auto, Always studio, Always video).
    pub video_audio: crate::video::MvAudio,
    /// Theater: the music video takes Now Playing, the details down to a line.
    pub theater: bool,
    /// What was searched for last, newest first (see `search::remembered`): kept here
    /// on this PC with the rest of the settings, and sent nowhere.
    pub recent_searches: Vec<String>,
    /// How much of Now Playing's width the music video takes beside the lyrics, dragged
    /// between `VIDEO_SHARE_LEAST` and `VIDEO_SHARE_MOST` (see `video_share_once`).
    pub video_share: f32,
    /// 1 once `video_share` has been moved to the wider default (see `video_share_once`).
    pub video_share_rev: u8,
    /// Tempo, key and samples kept under the title, rather than behind "Track info".
    pub pin_track_info: bool,
    /// How tall (in pixels) the last music video was watched: the next is fetched
    /// that sharp from the start, rather than again once it's made bigger.
    pub video_px: u32,
    /// Music videos only while noobify has the focus (the cover shows otherwise).
    pub video_focus: bool,
    /// 1 once music videos were switched on for everyone (from 0.3.5 they start on).
    pub video_rev: u8,
    /// Visualisers rest while another window has the focus.
    pub calm: bool,
    /// Reduce motion (no fades, slides or eased scrolling), as set in Settings; until
    /// it is, as the system has it (see `theme::system_still`).
    pub reduce_motion: Option<bool>,
    /// Draw the reactions sent in a listening party (see `reactions`).
    pub reactions: bool,
    /// A listening party's chat comes up by itself nowhere: no bubbles (see `party_chat`).
    pub chat_muted: bool,
    /// Desktop with a Wallpaper Engine video wallpaper: the video plays behind noobify
    /// too. Off, its still preview shows.
    pub moving_wallpaper: bool,
    /// Desktop's wallpaper brightens a little with the bass of what is playing.
    pub wallpaper_beat: bool,
    /// Hold lyrics and video back by this many ms, for sound that reaches the ears late
    /// (through a mixer or wireless headphones). Negative brings them forward.
    pub sound_delay: i32,
    /// How long each song blends into the next (s, 0 to 12; 0: off), Repeat one into
    /// itself too (see `player::crossfade_for`). Off in a config from before it.
    #[serde(default)]
    pub crossfade_secs: u8,
    /// How Settings' crossfade blends (Fade, Bass Swap, Overlap or Rise): Fade in a config
    /// from before it, or one that says something this noobify can't blend by.
    #[serde(default, deserialize_with = "crossfade_mode")]
    pub crossfade_mode: crate::transitions::TransitionMode,
    /// Shuffle with Auto (DJ) blending leans its order on the songs' tempos, keys and
    /// energy, as far as they're read already (see `player::flow_order`). On in a
    /// config from before it.
    #[serde(default = "yes")]
    pub flow_shuffle: bool,
    /// Playlists, albums and artists the user does not want to see in noobify (id and
    /// name). Hidden here only: nothing about them changes on Spotify.
    pub hidden: Vec<(String, String)>,
    /// Run as a YouTube player only, without a Spotify account.
    pub youtube_only: bool,
    /// The folders whose music is kept in the library and in step with them (see
    /// `folders`), as picked.
    #[serde(default)]
    pub folders: Vec<String>,
    /// Where "Download this song as a file" and playlist exports save; empty for a
    /// Noobify folder in Music.
    pub download_dir: String,
    /// Where portable playlist folder exports are saved; `None` falls back to `download_dir`.
    #[serde(default)]
    pub export_dir: Option<String>,
    /// A shared playlist's link names the listener's own files in it too (see
    /// `share::list_share_as`). Off until asked for.
    pub share_names: bool,
    /// The visualiser takes each song's own vibe (see `vibe`); off, the theme's colours.
    pub drift: bool,
    /// One vibe the visualisers keep, by name (see `vibe::VIBES`), whatever plays,
    /// instead of each song's. Empty: each song's.
    pub viz_vibe: String,
    /// How far Up next goes from the artist of the song it follows: 0 stays with the
    /// artist and album, 1 mixes in neighbouring artists, 2 mostly moves on.
    pub reach: u8,
    /// Songs skipped early again and again are no longer suggested.
    pub skip_memory: bool,
    /// Home ends with scenes and crates to dig through.
    pub home_crates: bool,
    /// The library folded into a narrow rail of covers.
    pub lib_rail: bool,
    /// The library closed altogether (the icon at the top left brings it back).
    pub lib_hidden: bool,
    /// The queue's panel as it was last left; `None` until it is opened, folded or put
    /// away by hand: it then stays out of the way until there is something in it.
    #[serde(deserialize_with = "side_or_none")]
    pub side: Option<crate::fluid::Side>,
    /// How wide it is open.
    pub side_w: f32,
    /// How wide the library is open.
    pub lib_w: f32,
    /// How the library lists what isn't pinned.
    pub lib_sort: crate::arrange::LibSort,
    /// What the Dig page is kept to (see `dig::Filter`).
    pub dig: crate::dig::Filter,
    /// Which list of themes `theme` counts in (see `theme::migrated`); a setting from an
    /// earlier list is moved over once.
    #[serde(default)]
    pub theme_list: u8,
    /// 0 for settings from before the dig started as "For You": a dig left on the
    /// plain shuffle then is moved to "For You" once.
    pub dig_list: u8,
    /// Show the playing song on the listener's Discord profile (see `discord`).
    pub discord: bool,
    /// 1 once the Discord status was switched on for everyone (from 0.3.5 it starts on).
    pub discord_rev: u8,
    /// With the Discord status on, "Browsing music" while nothing plays and the listener
    /// is looking around noobify (see `discord::browsing`).
    pub discord_browsing: bool,
    /// The SoundCloud profile whose likes and playlists show in the library (its name
    /// as in its links), and optionally that account's token, for private ones.
    pub soundcloud_user: String,
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub soundcloud_token: String,
    /// Last.fm: the API key and shared secret of an API account, then the listener's
    /// own account once connected, and whether plays are sent to it.
    pub lastfm_key: String,
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub lastfm_secret: String,
    pub lastfm_user: String,
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub lastfm_session: String,
    pub scrobble: bool,
    /// Discogs: the listener's personal access token, which unlocks digging through
    /// its catalogue, and what that dig is kept to (see `discogs::Wanted`).
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub discogs_token: String,
    /// The Discord profile widget (see `discord_link`): the listener's Discord
    /// sign-in for noobify, sealed with the rest, and what is kept of it besides.
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub discord_access: String,
    #[serde(skip_serializing_if = "crate::secrets::kept_apart")]
    pub discord_refresh: String,
    pub discord_link: crate::discord_link::Linked,
    /// What friends in a listening party are shown of this listener's stats, asked of
    /// this noobify each time (see `member_stats`).
    pub party_stats: crate::member_stats::Sharing,
    pub discogs: crate::discogs::Wanted,
    /// Updates: download a newer version when one is found (true), or only say so.
    pub update_auto: bool,
    /// Experimental updates: early versions (0.5.0-beta.1) as well as stable ones,
    /// whichever is newer. Turned off on an experimental version, it goes back to the
    /// newest stable one (see `update::going_back`). On by default only for a profile
    /// an experimental version makes first (someone who installed a beta from the site):
    /// off there would mean "take me back to stable" before they ever chose anything.
    /// A saved settings file always has this written, so it never changes anyone's choice.
    pub update_experimental: bool,
    /// What the last look for an update found.
    pub update_seen: Option<crate::update::Manifest>,
    /// The version that didn't download or install, and when it is tried again.
    pub update_retry: crate::update::Retry,
    /// The version whose setup Windows refused to run (Smart App Control): it is
    /// installed by hand from the release page, not downloaded and tried again.
    pub update_blocked: String,
    /// The version the listener chose (Settings, Versions), and the one they chose it on:
    /// it is installed, and stays. Newer ones are only offered, never fetched by
    /// themselves, until another or the latest is chosen. Empty when updates come as usual.
    pub pinned_version: String,
    pub pinned_from: String,
    /// While another version is on its way: the one running, if it was itself chosen before.
    /// It is again the one chosen if the other isn't wanted after all, or can't be had.
    pub pinned_before: String,
    /// The newer version whose offer was dismissed on the one chosen: it isn't offered
    /// again, only an even newer one is.
    pub dismissed_version: String,
    /// `pinned_version` while it is the one running, by the name noobify up to 0.5.8 knows
    /// it by: gone back to one of those, it stays there too.
    pub update_hold: String,
    /// Spotify's recently played (listens on the account from its other apps, a phone
    /// say) is added to the listening stats here (see `stats::keep_recent`). On by
    /// default, settings from before it was a choice included.
    pub keep_spotify_recent: bool,
    // (`legacy_spotify_stream`, Premium's songs streamed through librespot, is gone: a
    // config that still says it is read as ever, the key let go of unread.)
    /// The sound device picked by name in the player bar's Audio popover (see
    /// `output::choose_device`). Empty: whichever Windows plays through, as before.
    pub output_device: String,
    /// The linked phone's pairing key (see `sync`), as 32 hex characters; empty while
    /// none is linked. Kept sealed with the sign-ins (see `secrets`), and never read
    /// from nor written to config.json, not even when they can't be sealed: then it
    /// lasts only until noobify closes, and the phone is linked again.
    #[serde(skip)]
    pub sync_key: String,
    /// The revision of the library this PC last put at the relay, and when (unix
    /// seconds; 0 never). Neither is a secret.
    pub sync_rev: u64,
    pub sync_at: u64,
    /// Whether the linked phone may copy the listener's own songs from this computer
    /// over the network (see `lan`). Linking a phone turns it on, and nothing listens
    /// before; Settings turns it off.
    pub lan_on: bool,
}

/// `Config::crossfade_mode` as read: never a hard cut, and a fade for anything not
/// known (so a config is never refused for it).
fn crossfade_mode<'de, D: serde::Deserializer<'de>>(d: D) -> Result<crate::transitions::TransitionMode, D::Error> {
    let read = serde_json::Value::deserialize(d)?;
    let mode = read.as_str().map(crate::transitions::TransitionMode::from_key).unwrap_or_default();
    Ok(crate::player::crossfade_mode_of(mode))
}

/// `Config::theme` as read: a number, or `NO_THEME` for anything else in its place (a
/// theme's name, say, "Skyline"), so a config is never refused for it.
fn theme_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let read = serde_json::Value::deserialize(d)?;
    Ok(read.as_u64().and_then(|n| u8::try_from(n).ok()).unwrap_or(NO_THEME))
}

/// No theme's number: the default is taken instead (see `settle_theme`).
const NO_THEME: u8 = u8::MAX;

/// The list of themes `Config::theme` counts in now.
pub const THEME_LIST: u8 = 3;

/// Settings saved in Skyline, a theme there was, or with no number for a theme, start
/// again from the default one, as any change of theme does (see
/// `ThemeOverrides::on_new_theme`). Under an earlier list of themes 5 was another
/// one's (see `theme::migrated`).
///
/// Up to list 2 what is behind the tiles was the theme's own to say, and there were four
/// more themes. Each of those is what it was, only said in two parts: Desktop is Dark over
/// the desktop with its colours picked up from there, Clear is over the glass, and Dusk,
/// Moss and Nord are kept with the listener's colours (see `theme::now`).
pub(crate) fn settle_theme(cfg: &mut Config) {
    if cfg.theme == NO_THEME || cfg.theme == crate::theme::RETIRED && cfg.theme_list >= 2 {
        let glass = crate::theme::glass::possible();
        (cfg.theme, cfg.theme_list, cfg.backdrop) = (fresh_theme(glass), THEME_LIST, fresh_backdrop(glass));
        cfg.theme_colors = cfg.theme_colors.on_new_theme();
    }
    // (An earlier list is brought to the second first: see `main`.)
    if cfg.theme_list < 2 {
        return;
    }
    let now = crate::theme::now(cfg.theme);
    if cfg.theme_list == 2 {
        cfg.backdrop = now.backdrop.unwrap_or_default();
    } else if now.theme != cfg.theme {
        cfg.backdrop = now.backdrop.unwrap_or(cfg.backdrop);
    }
    if cfg.theme_list == 2 || now.theme != cfg.theme {
        use crate::theme::Behind;
        // (Their own picture was in the desktop's place, on Clear too where there is no glass.)
        let stood_in = cfg.backdrop == Behind::Desktop || cfg.backdrop == Behind::Glass && !crate::theme::glass::possible();
        if stood_in && cfg.own_wallpaper.picked() {
            cfg.backdrop = Behind::Media;
        }
        cfg.picture_colors = now.picture_colors || stood_in;
        if now.kept.is_some() {
            cfg.theme_colors.kept = now.kept;
        }
        cfg.theme = now.theme;
    }
    cfg.theme_list = THEME_LIST;
}

/// What is behind the tiles on a fresh install: Clear's glass, where it starts in that.
fn fresh_backdrop(glass: bool) -> crate::theme::Behind {
    if glass { crate::theme::Behind::Glass } else { crate::theme::Behind::Theme }
}

impl Default for Config {
    fn default() -> Self {
        Self { lyric_words: 1, genius_notes: true, client_id: String::new(), seen_version: String::new(), own_app_id: String::new(), profile_name: String::new(), tour_seen: false, refresh_token: String::new(), spotify_session: String::new(), secrets_sealed: false, from_file: false, volume: 0.55, lyrics: true, level_volume: true, level_loud: false, work_offline: false, bank_gb: 10, kept_pages: Vec::new(), fetching: Default::default(), bank_set: false, bank_dir: String::new(), bank_from: String::new(), bank_full: 0, media_keys: true, global_keys: true, anywhere_keys: Default::default(), viz_style: crate::scenes::DEFAULT, viz_in_bar: true, bar_viz: 0, theme: fresh_theme(crate::theme::glass::possible()), theme_colors: Default::default(), backdrop: fresh_backdrop(crate::theme::glass::possible()), picture_colors: false, color_motion: Default::default(), party_mode: false, saved_theme: String::new(), look_before: None, layers: None, layers_before: None, feel: Default::default(), font_name: String::new(), font_mono: false, kept_shelved: false, song_accent: false, own_wallpaper: Default::default(), autoplay: true, shuffle: 0, repeat: 0, mini_pos: None, overlay: Default::default(), to_tray: false, pin: false, pin_top: true, pin_lock: true, pin_at: None, font: 1, font_list: 0, ui_size: 0, eq_on: false, eq: [0.0; 10], drift: true, viz_vibe: String::new(), theme_list: THEME_LIST, discord: true, discord_rev: 0, discord_browsing: true, dig_list: 1, video: true, video_audio: Default::default(), video_focus: false, video_rev: 0, calm: false, reduce_motion: None, reactions: true, chat_muted: false, moving_wallpaper: false, wallpaper_beat: false, sound_delay: 0, crossfade_secs: 0, crossfade_mode: Default::default(), flow_shuffle: true, download_dir: String::new(), export_dir: None, share_names: false, youtube_only: false, folders: Vec::new(), hidden: Vec::new(), reach: 1, skip_memory: true, home_crates: true, dig: Default::default(), soundcloud_user: String::new(), soundcloud_token: String::new(), lastfm_key: String::new(), lastfm_secret: String::new(), lastfm_user: String::new(), lastfm_session: String::new(), scrobble: true, update_auto: true, update_experimental: crate::update::experimental(crate::update::CURRENT), update_seen: None, update_retry: Default::default(), update_blocked: String::new(), pinned_version: String::new(), pinned_from: String::new(), pinned_before: String::new(), dismissed_version: String::new(), update_hold: String::new(), discogs_token: String::new(), discord_access: String::new(), discord_refresh: String::new(), discord_link: Default::default(), party_stats: Default::default(), discogs: Default::default(), lib_rail: false, lib_hidden: false, side: None, side_w: crate::fluid::SIDE_USUAL, lib_w: crate::fluid::LIBRARY_USUAL, lib_sort: Default::default(), viz_wide: true, viz_wide_rev: 0, theater: false, recent_searches: Vec::new(), video_share: VIDEO_SHARE, video_share_rev: 0, pin_track_info: false, video_px: 0, keep_spotify_recent: true, output_device: String::new(), sync_key: String::new(), sync_rev: 0, sync_at: 0, lan_on: false }
    }
}

fn yes() -> bool {
    true
}

/// The theme a fresh install starts in: Clear (6) where its frosted glass can be
/// drawn (`glass`: Windows 11), and Midnight (2) everywhere else, where Clear could
/// only look like Desktop and say so. Only what a setting never saved starts as: a
/// saved theme is read as it was written, Clear included.
pub(crate) fn fresh_theme(glass: bool) -> u8 {
    if glass { 6 } else { 2 }
}

/// Volume normalization: off, levelled to -14 LUFS (Normal), or to -11 (Loud).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Off,
    Normal,
    Loud,
}

impl Config {
    /// Settings' folder for exported song files picked: single songs and playlist
    /// exports both save there from now on (a playlist export's own folder from
    /// before no longer wins over it).
    pub fn export_to(&mut self, folder: &std::path::Path) {
        self.download_dir = folder.display().to_string();
        self.export_dir = None;
    }

    /// A song saved as a file in `folder`, picked in the Save dialog: it becomes the
    /// default only while none was picked, never taking the place of Settings' choice.
    pub fn seed_exports(&mut self, folder: &std::path::Path) {
        if self.download_dir.trim().is_empty() {
            self.download_dir = folder.display().to_string();
        }
    }

    /// The normalization picked, from `level_volume` and `level_loud`.
    pub fn level(&self) -> Level {
        match (self.level_volume, self.level_loud) {
            (false, _) => Level::Off,
            (true, false) => Level::Normal,
            (true, true) => Level::Loud,
        }
    }

    /// Picks one. Off keeps whether it was Loud, for an older noobify that only knows on/off.
    pub fn set_level(&mut self, level: Level) {
        match level {
            Level::Off => self.level_volume = false,
            Level::Normal => (self.level_volume, self.level_loud) = (true, false),
            Level::Loud => (self.level_volume, self.level_loud) = (true, true),
        }
    }
}

/// The visualiser across the app starts on from 0.5.0-beta.20, also for those who had
/// never touched it: once (`viz_wide_rev`), so turned off after that it stays off.
pub fn viz_wide_once(c: &mut Config) {
    if c.viz_wide_rev == 0 {
        (c.viz_wide, c.viz_wide_rev) = (true, 1);
    }
}

/// The share of Now Playing's width the music video takes beside the lyrics at first,
/// and the least and most it can be dragged to.
pub const VIDEO_SHARE: f32 = 0.65;
pub const VIDEO_SHARE_LEAST: f32 = 0.3;
pub const VIDEO_SHARE_MOST: f32 = 0.75;

/// The queue's panel as kept. One this version doesn't know (a later one's, gone back
/// from) is as if never picked, and not a settings file that can't be read.
fn side_or_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<crate::fluid::Side>, D::Error> {
    let kept = <serde_json::Value as Deserialize>::deserialize(d)?;
    Ok(serde_json::from_value(kept).unwrap_or_default())
}

/// A share dragged to, held to what it can be.
pub fn video_share_held(share: f32) -> f32 {
    if share.is_finite() { share.clamp(VIDEO_SHARE_LEAST, VIDEO_SHARE_MOST) } else { VIDEO_SHARE }
}

/// The video was half the width at first until the Track info pill took tempo, key and
/// samples from under the title: a share left at that half becomes the new one, once
/// (`video_share_rev`), and one dragged elsewhere is kept (held to what it can be).
pub fn video_share_once(c: &mut Config) {
    if c.video_share_rev == 0 {
        let share = if (c.video_share - 0.5).abs() < 1e-3 { VIDEO_SHARE } else { c.video_share };
        (c.video_share, c.video_share_rev) = (video_share_held(share), 1);
    }
}

/// Folder holding everything Noobify remembers.
pub fn dir() -> PathBuf {
    // A test never sees the listener's own profile, whichever test asks first and
    // whether or not it thought to ask for the test one: before, only tests that
    // called `store::test_profile` themselves were kept off it, and any that ran
    // ahead of the first of those read (and could write) the real settings folder.
    #[cfg(test)]
    return crate::store::test_profile().join("noobify");
    #[cfg(not(test))]
    profile_dir()
}

#[cfg(not(test))]
fn profile_dir() -> PathBuf {
    profile_in(|name| std::env::var_os(name))
}

/// The settings folder for an environment read through `var`: under `APPDATA`
/// (Windows), else `XDG_CONFIG_HOME`, else the home folder's usual place. One set but
/// empty counts as not set (as the XDG rules say): read as a folder it is the empty
/// path, and `noobify` joined to that is a folder in whichever one noobify was
/// started from, where the settings, the tokens and the tools then went.
fn profile_in(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> PathBuf {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let base = set("APPDATA").or_else(|| set("XDG_CONFIG_HOME")).or_else(|| set("HOME").map(home_base)).unwrap_or_else(|| PathBuf::from("."));
    base.join("noobify")
}

/// Where programs keep their settings under the home folder `home`, when nothing else
/// says: `Library/Application Support` on macOS, `.config` elsewhere.
fn home_base(home: PathBuf) -> PathBuf {
    if cfg!(target_os = "macos") { home.join("Library").join("Application Support") } else { home.join(".config") }
}

/// The listener's home folder: `USERPROFILE` on Windows (else `HOME`), `HOME` on macOS
/// and Linux. One set but empty counts as not set, as for the settings folder.
pub fn home_dir() -> Option<PathBuf> {
    home_in(cfg!(windows), |name| std::env::var_os(name))
}

fn home_in(windows: bool, var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if windows { set("USERPROFILE").or_else(|| set("HOME")) } else { set("HOME") }
}

/// The name the listener signed in to this computer with: `USERNAME` on Windows,
/// `USER` (else `LOGNAME`) on macOS and Linux. `None` when it can't be told.
pub fn user_name() -> Option<String> {
    user_in(cfg!(windows), |name| std::env::var(name).ok())
}

fn user_in(windows: bool, var: impl Fn(&str) -> Option<String>) -> Option<String> {
    let set = |name: &str| var(name).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    if windows { set("USERNAME") } else { set("USER").or_else(|| set("LOGNAME")) }
}

fn path() -> PathBuf {
    dir().join("config.json")
}

/// The settings, kept in memory and changed one change at a time (see `store`). A file
/// that makes no sense is set aside as config.damaged.json before they start afresh.
static SETTINGS: crate::store::Store<Config> = crate::store::Store::pretty(path, "the settings");

/// The old default (3 GB) was too small to keep a library's songs: a bank never set
/// by hand grows to the new one.
fn migrated(cfg: &mut Config) {
    if !cfg.bank_set && cfg.bank_gb == 3 {
        cfg.bank_gb = Config::default().bank_gb;
    }
    video_share_once(cfg);
    settle_theme(cfg);
    if cfg.layers.is_none() {
        crate::layers::settle(cfg);
    }
}

pub fn load() -> Config {
    loaded(&SETTINGS, &crate::secrets::file())
}

/// The settings with the tokens filled in from `secrets`; any still in plain text in
/// config.json are sealed, and it is written again without them.
fn loaded(settings: &crate::store::Store<Config>, secrets: &std::path::Path) -> Config {
    let mut cfg = settings
        .edit_if(|cfg| {
            let moved = crate::secrets::settle(cfg, secrets);
            (cfg.clone(), moved)
        })
        .unwrap_or_default();
    migrated(&mut cfg);
    cfg
}

/// Changes the settings, one change at a time, so background threads never clobber
/// each other's fields. Settings that can't be read just now are left as they are.
pub fn update(f: impl FnOnce(&mut Config)) {
    changed(&SETTINGS, &crate::secrets::file(), f);
}

fn changed(settings: &crate::store::Store<Config>, secrets: &std::path::Path, f: impl FnOnce(&mut Config)) {
    settings.edit(|cfg| {
        crate::secrets::settle_again(cfg, secrets);
        migrated(cfg);
        f(cfg);
        crate::layers::settle(cfg);
        // (Before config.json is written without them.)
        crate::secrets::keep(cfg, secrets);
    });
}

/// Writes a file whole or not at all: to a temporary file beside it, which then takes
/// its place. Written directly, a crash or power cut mid-save leaves half a file,
/// which reads as no settings (or history, or saved songs) at all.
pub fn save(file: impl AsRef<std::path::Path>, contents: impl AsRef<[u8]>) -> std::io::Result<()> {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let file = file.as_ref();
    let mut name = file.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}-{}.tmp", std::process::id(), COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    let temp = file.with_file_name(name);
    let done = std::fs::write(&temp, contents).and_then(|()| std::fs::rename(&temp, file));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

#[cfg(test)]
mod tests {
    /// What a listener never asked for isn't given away: a link names their own files
    /// only once they turn that on, on a new PC and with settings from before there was
    /// such a thing.
    #[test]
    fn own_files_are_named_in_links_only_once_turned_on() {
        assert!(!super::Config::default().share_names);
        assert!(!serde_json::from_str::<super::Config>("{}").unwrap().share_names);
        assert!(!serde_json::from_str::<super::Config>(r#"{"tour_seen":true}"#).unwrap().share_names);
    }

    /// The home folder and the sign-in name, as each system names them.
    #[test]
    fn home_and_user_are_read_as_each_system_names_them() {
        use std::path::PathBuf;
        let vars = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| (*v).to_owned());
        let os = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| vars(pairs)(name).map(std::ffi::OsString::from);
        // Windows: the profile folder, else HOME (Git Bash, MSYS); an empty one is unset.
        assert_eq!(super::home_in(true, os(&[("USERPROFILE", r"C:\Users\kim"), ("HOME", "/c/x")])), Some(PathBuf::from(r"C:\Users\kim")));
        assert_eq!(super::home_in(true, os(&[("USERPROFILE", ""), ("HOME", "/c/Users/kim")])), Some(PathBuf::from("/c/Users/kim")));
        // macOS, Linux: HOME alone (a stray USERPROFILE is not theirs).
        assert_eq!(super::home_in(false, os(&[("USERPROFILE", r"C:\Users\kim"), ("HOME", "/Users/kim")])), Some(PathBuf::from("/Users/kim")));
        assert_eq!(super::home_in(false, os(&[("USERPROFILE", r"C:\Users\kim")])), None);
        assert_eq!(super::home_in(false, os(&[("HOME", "")])), None);
        assert_eq!(super::user_in(true, vars(&[("USERNAME", "kim"), ("USER", "x")])).as_deref(), Some("kim"));
        assert_eq!(super::user_in(false, vars(&[("USERNAME", "x"), ("USER", "kim")])).as_deref(), Some("kim"));
        assert_eq!(super::user_in(false, vars(&[("USER", " "), ("LOGNAME", "kim")])).as_deref(), Some("kim"));
        assert_eq!(super::user_in(false, vars(&[("USERNAME", "kim")])), None);
    }

    /// An `XDG_CONFIG_HOME` (or `APPDATA`, or `HOME`) that is set but empty is not a
    /// folder to keep the settings in: it read as the empty path, and everything went
    /// into `./noobify`, wherever noobify happened to be started from.
    #[test]
    fn an_empty_settings_folder_variable_counts_as_not_set() {
        const HOME_DIR: &str = if cfg!(windows) { r"C:\Users\kim" } else { "/home/kim" };
        let env = |pairs: &'static [(&'static str, &'static str)]| move |name: &str| pairs.iter().find(|(n, _)| *n == name).map(|(_, v)| std::ffi::OsString::from(v));
        let home = super::home_base(HOME_DIR.into()).join("noobify");
        assert!(home.is_absolute());
        assert_eq!(super::profile_in(env(&[("XDG_CONFIG_HOME", ""), ("HOME", HOME_DIR)])), home);
        assert_eq!(super::profile_in(env(&[("APPDATA", ""), ("XDG_CONFIG_HOME", ""), ("HOME", HOME_DIR)])), home);
        assert_eq!(super::profile_in(env(&[("HOME", HOME_DIR)])), home);
        assert_eq!(super::profile_in(env(&[("XDG_CONFIG_HOME", "/cfg"), ("HOME", HOME_DIR)])), std::path::PathBuf::from("/cfg/noobify"));
        assert_eq!(super::profile_in(env(&[("APPDATA", "/roaming"), ("XDG_CONFIG_HOME", "/cfg")])), std::path::PathBuf::from("/roaming/noobify"));
        // (With no home at all there is nowhere better than here, as before.)
        assert_eq!(super::profile_in(env(&[("XDG_CONFIG_HOME", ""), ("HOME", "")])), std::path::PathBuf::from("./noobify"));
    }

    /// "Music video audio" is kept beside the Video switch, and a config from before it
    /// existed reads as Auto.
    #[test]
    fn music_video_audio_is_kept_and_starts_on_auto() {
        use crate::video::MvAudio;
        let old: super::Config = serde_json::from_str(r#"{"video": true}"#).unwrap();
        assert_eq!(old.video_audio, MvAudio::Auto);
        assert_eq!(super::Config::default().video_audio, MvAudio::Auto);
        let set = super::Config { video_audio: MvAudio::Studio, ..Default::default() };
        let back: super::Config = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!(back.video_audio, MvAudio::Studio);
    }

    /// Settings as 0.5.0 wrote them (`update::FLOOR`): its own fields, and none of
    /// what came after.
    const FROM_0_5_0: &str = r#"{"client_id": "", "seen_version": "0.5.0", "profile_name": "kyl", "tour_seen": true, "secrets_sealed": true, "volume": 0.5, "lyrics": true, "lyric_words": 1, "level_volume": true, "level_loud": false, "bank_gb": 10, "viz_style": 2, "viz_wide": true, "viz_wide_rev": 1, "bar_viz": 1, "theme": 4, "theme_list": 2, "autoplay": true, "shuffle": 1, "repeat": 0, "font": 1, "font_list": 1, "ui_size": 0, "eq_on": false, "eq": [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], "video": true, "drift": true, "viz_vibe": "", "reach": 1, "discord": true, "update_auto": true, "update_experimental": false, "output_device": ""}"#;

    #[test]
    fn settings_from_before_theme_colors_read_as_they_were_and_are_written_without_them() {
        use crate::theme::ThemeOverrides;
        let old: super::Config = serde_json::from_str(FROM_0_5_0).unwrap();
        assert_eq!(old.theme, 4);
        assert!(old.theme_colors.is_default() && !old.theme_colors.changes());
        // Every field it had comes back as it was, and nothing about colours is
        // added to the file until one is picked.
        let again = serde_json::to_value(&old).unwrap();
        let was: serde_json::Value = serde_json::from_str(FROM_0_5_0).unwrap();
        for (key, value) in was.as_object().unwrap() {
            assert_eq!(again.get(key), Some(value), "{key}");
        }
        assert!(again.get("theme_colors").is_none());
        assert!(serde_json::to_value(super::Config::default()).unwrap().get("theme_colors").is_none());
        assert_eq!(super::Config::default().theme_colors, ThemeOverrides::default());
        // And 0.5.0 reads a file with them in: it passes over fields it doesn't
        // know, as this one does (nothing here refuses one).
        assert!(!include_str!("config.rs").contains(concat!("deny_", "unknown_fields")));
        let newer = FROM_0_5_0.replacen('{', r##"{"theme_colors": {"mode": "accent", "accent": "#ff80aa"}, "from_a_later_noobify": [1, 2], "##, 1);
        let read: super::Config = serde_json::from_str(&newer).unwrap();
        assert_eq!((read.theme, read.volume), (old.theme, old.volume));
        assert_eq!(crate::update::FLOOR, "0.5.0");
    }

    #[test]
    fn theme_colors_are_kept_sparsely_and_come_back_as_saved() {
        use crate::theme::{ColorMode, Slot, ThemeOverrides};
        let mut accent = ThemeOverrides::none(ColorMode::Accent);
        accent.set(Slot::Accent, Some([255, 128, 170]));
        accent.set(Slot::Secondary, Some([255, 190, 200]));
        let mut custom = ThemeOverrides::none(ColorMode::Custom);
        for (i, slot) in Slot::ALL.into_iter().enumerate() {
            custom.set(slot, Some([i as u8 * 30, 200 - i as u8 * 20, 17]));
        }
        (custom.tile_alpha, custom.glow) = (Some(200), Some(150));
        let mut one = ThemeOverrides::none(ColorMode::Custom);
        one.set(Slot::Border, Some([1, 2, 3]));
        for colors in [accent, custom, one, ThemeOverrides::none(ColorMode::Custom), ThemeOverrides::default()] {
            let set = super::Config { theme: 9, theme_colors: colors, ..Default::default() };
            let json = serde_json::to_string(&set).unwrap();
            let back: super::Config = serde_json::from_str(&json).unwrap();
            assert_eq!(back.theme_colors, colors, "{json}");
            assert_eq!(back.theme, 9);
        }
        // Only what is set is written, colours as `#rrggbb`.
        let written = serde_json::to_value(super::Config { theme_colors: accent, ..Default::default() }).unwrap();
        assert_eq!(written["theme_colors"], serde_json::json!({"mode": "accent", "accent": "#ff80aa", "accent2": "#ffbec8"}));
        let written = serde_json::to_value(super::Config { theme_colors: one, ..Default::default() }).unwrap();
        assert_eq!(written["theme_colors"], serde_json::json!({"mode": "custom", "border": "#010203"}));
    }

    #[test]
    fn the_glass_the_own_picture_and_the_song_accent_are_kept_as_saved() {
        // (Through JSON alone, so the same test runs on a noobify from before them.)
        let set = r##"{"theme": 0, "song_accent": true, "theme_colors": {"frost": 12, "tint": 40, "gloss": 80, "guard": false}, "own_wallpaper": {"file": "wallpaper-0123456789abcdef.png", "follow": true, "zoom": 1.5, "focal": [0.25, 0.75]}}"##;
        let read: super::Config = serde_json::from_str(set).unwrap();
        let (written, asked) = (serde_json::to_value(&read).unwrap(), serde_json::from_str::<serde_json::Value>(set).unwrap());
        for key in ["song_accent", "theme_colors", "own_wallpaper"] {
            assert_eq!(written.get(key), asked.get(key), "{key}");
        }
        // Nothing of it set: nothing written.
        let fresh = serde_json::to_value(super::Config::default()).unwrap();
        assert!(fresh.get("theme_colors").is_none() && fresh.get("own_wallpaper").is_none());
    }

    #[test]
    fn theme_colors_that_make_no_sense_never_cost_the_settings() {
        use crate::theme::{ColorMode, Slot, TILE_ALPHA, ThemeOverrides};
        // Whatever is there in their place, the rest of the file is read.
        for junk in ["5", "null", "\"accent\"", "[1, 2]", "{}", r#"{"mode": 7}"#, r##"{"mode": "sparkly", "accent": "#12"}"##, r##"{"accent": "#ggbbcc", "accent2": 12, "text": null, "dim": "#ffffffff", "bg": "😀😀", "tile": ["#000000"], "border": {}}"##] {
            let read: super::Config = serde_json::from_str(&format!(r#"{{"theme": 3, "theme_colors": {junk}, "volume": 0.25}}"#)).unwrap_or_else(|e| panic!("{junk}: {e}"));
            assert_eq!((read.theme, read.volume), (3, 0.25), "{junk}");
            assert_eq!(read.theme_colors, ThemeOverrides::default(), "{junk}");
        }
        // What does make sense in a file that partly doesn't is kept, numbers
        // brought into range.
        let read: super::Config = serde_json::from_str(r##"{"theme_colors": {"mode": "custom", "accent": "nope", "text": "#F0E0D0", "tile_alpha": 3, "glow": 99999, "more": true}}"##).unwrap();
        let o = read.theme_colors;
        assert_eq!(o.mode, ColorMode::Custom);
        assert_eq!((o.get(Slot::Accent), o.get(Slot::Text)), (None, Some([240, 224, 208])));
        assert_eq!((o.tile_alpha, o.glow), (Some(*TILE_ALPHA.start()), Some(crate::theme::GLOW_MOST)));
        let read: super::Config = serde_json::from_str(r#"{"theme_colors": {"mode": "custom", "tile_alpha": -4, "glow": 1.5}}"#).unwrap();
        assert_eq!((read.theme_colors.tile_alpha, read.theme_colors.glow), (None, None));
    }

    /// Whatever `APPDATA` says, a test's settings folder is the test run's own.
    #[test]
    fn a_test_never_sees_the_real_profile() {
        let dir = super::dir();
        assert!(dir.starts_with(crate::store::test_run()), "{}", dir.display());
        assert!(crate::secrets::file().starts_with(crate::store::test_run()));
        assert!(crate::update::setup_log().starts_with(crate::store::test_run()));
    }

    #[test]
    fn a_beta_installed_fresh_keeps_to_betas_and_a_choice_made_stays() {
        // A first run of an experimental version takes experimental updates, so it isn't
        // offered the older stable one as the way back; a stable one doesn't.
        let fresh = super::Config::default().update_experimental;
        assert_eq!(fresh, crate::update::experimental(crate::update::CURRENT));
        // Settings saved with it either way keep it, whichever version reads them.
        for on in [false, true] {
            let saved: super::Config = serde_json::from_str(&format!(r#"{{"update_experimental": {on}}}"#)).unwrap();
            assert_eq!(saved.update_experimental, on);
        }
    }

    #[test]
    fn the_visualiser_is_aurora_until_one_is_chosen_and_a_choice_saved_stays() {
        use crate::scenes::{AURORA, CLASSIC, HORIZON, LOOKS, OFF, PHASE, STAGE};
        // A first run, and settings saved before the visualiser's look was in them.
        assert_eq!(crate::scenes::DEFAULT, AURORA);
        assert_eq!(super::Config::default().viz_style, AURORA);
        let without: super::Config = serde_json::from_str(r#"{"volume": 0.5}"#).unwrap();
        assert_eq!(without.viz_style, AURORA);
        // Settings saved with a look keep it, Stage (the default before) as any other,
        // and every look is still known.
        for look in [STAGE, AURORA, CLASSIC, HORIZON, PHASE, OFF] {
            let saved: super::Config = serde_json::from_str(&format!(r#"{{"viz_style": {look}}}"#)).unwrap();
            assert_eq!(saved.viz_style, look);
            assert!(LOOKS.iter().any(|l| l.0 == look));
            // Written out and read again, it is the same look.
            let again: super::Config = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
            assert_eq!(again.viz_style, look);
        }
        // The visualiser across the app starts on (from beta.20).
        assert!(super::Config::default().viz_wide);
    }

    /// A fresh install: the visualiser across the app on, a quieter start (0.55),
    /// visualisers not resting when unfocused, and normalization at Normal.
    #[test]
    fn a_fresh_install_starts_with_these() {
        let c = super::Config::default();
        assert!(c.viz_wide && !c.calm);
        assert_eq!(c.volume, 0.55);
        assert_eq!(c.level(), super::Level::Normal);
        // A volume already saved stays as it was.
        let saved: super::Config = serde_json::from_str(r#"{"volume": 0.7}"#).unwrap();
        assert_eq!(saved.volume, 0.7);
    }

    /// The visualiser across the app is turned on once for everyone: off from before
    /// beta.20 comes on; turned off after that, it stays off.
    #[test]
    fn the_visualiser_across_the_app_comes_on_once() {
        let mut old: super::Config = serde_json::from_str(r#"{"viz_wide": false}"#).unwrap();
        assert_eq!(old.viz_wide_rev, 0);
        super::viz_wide_once(&mut old);
        assert!(old.viz_wide && old.viz_wide_rev == 1);
        old.viz_wide = false;
        let mut kept: super::Config = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        super::viz_wide_once(&mut kept);
        assert!(!kept.viz_wide && kept.viz_wide_rev == 1);
    }

    /// The video starts at 0.65 of the width; a share left at the old half moves to it
    /// once, one dragged elsewhere stays (held to 0.3-0.75), and one set after stays put.
    #[test]
    fn the_video_share_starts_wider_and_old_halves_move_once() {
        let fresh = super::Config::default();
        assert_eq!((fresh.video_share, super::VIDEO_SHARE), (0.65, 0.65));
        for (stored, now) in [(0.5, 0.65), (0.6, 0.6), (0.2, 0.3), (0.9, 0.75), (f32::NAN, 0.65)] {
            let mut old: super::Config = serde_json::from_str(r#"{"video_share": 0.5}"#).unwrap();
            old.video_share = stored;
            assert_eq!(old.video_share_rev, 0);
            super::video_share_once(&mut old);
            assert!(old.video_share == now && old.video_share_rev == 1, "{stored}: {}", old.video_share);
        }
        // Dragged back to a half after: kept.
        let mut set = super::Config { video_share: 0.5, video_share_rev: 1, ..Default::default() };
        let mut kept: super::Config = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        super::video_share_once(&mut kept);
        assert_eq!(kept.video_share, 0.5);
        // Settings from before it was kept at all start at the new share.
        set = serde_json::from_str("{}").unwrap();
        super::video_share_once(&mut set);
        assert_eq!(set.video_share, 0.65);
        // The layout preview's choice, left in a config.json, is let go of.
        let preview: super::Config = serde_json::from_str(r#"{"now_layout": 2, "pin_track_info": true}"#).unwrap();
        assert!(preview.pin_track_info && !serde_json::to_string(&preview).unwrap().contains("now_layout"));
        for (s, held) in [(0.1, 0.3), (0.3, 0.3), (0.5, 0.5), (0.75, 0.75), (0.8, 0.75)] {
            assert_eq!(super::video_share_held(s), held);
        }
    }

    /// Normalization from settings with only on/off: on is Normal, off is Off; each
    /// level written and read back is that level, and still says on/off to an older
    /// noobify (`level_volume`).
    #[test]
    fn a_config_from_before_crossfade_has_it_off_and_keeps_it_once_set() {
        let old: super::Config = serde_json::from_str(r#"{"volume":0.4,"sound_delay":120}"#).unwrap();
        assert_eq!(old.crossfade_secs, 0);
        assert_eq!(super::Config::default().crossfade_secs, 0);
        let set = super::Config { crossfade_secs: 8, ..Default::default() };
        let back: super::Config = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!(back.crossfade_secs, 8);
    }

    /// Settings' crossfade blends by a fade in a config from before its style; each style
    /// is kept, and a hard cut, a style not known or anything else read is a fade.
    #[test]
    fn a_config_from_before_crossfade_style_fades_and_keeps_each_style_once_set() {
        use crate::transitions::TransitionMode;
        let old: super::Config = serde_json::from_str(r#"{"volume":0.4,"crossfade_secs":6}"#).unwrap();
        assert_eq!((old.crossfade_secs, old.crossfade_mode), (6, TransitionMode::Fade));
        assert_eq!(super::Config::default().crossfade_mode, TransitionMode::Fade);
        for mode in [TransitionMode::Fade, TransitionMode::BassSwap, TransitionMode::Overlap, TransitionMode::Rise, TransitionMode::Auto] {
            let set = super::Config { crossfade_secs: 8, crossfade_mode: mode, ..Default::default() };
            let text = serde_json::to_string(&set).unwrap();
            assert!(text.contains(&format!("\"crossfade_mode\":\"{}\"", mode.key())), "{text}");
            let back: super::Config = serde_json::from_str(&text).unwrap();
            assert_eq!(back.crossfade_mode, mode);
        }
        for odd in [r#""hard_cut""#, r#""spin_back""#, "7", "null", "[1]", r#"{"a":1}"#] {
            let read: super::Config = serde_json::from_str(&format!(r#"{{"crossfade_secs":4,"crossfade_mode":{odd}}}"#)).unwrap_or_else(|e| panic!("{odd}: {e}"));
            assert_eq!((read.crossfade_secs, read.crossfade_mode), (4, TransitionMode::Fade), "{odd}");
        }
    }

    /// Flow shuffle is on in a config from before it, and kept off or on once set.
    #[test]
    fn a_config_from_before_flow_shuffle_has_it_on_and_keeps_it_once_set() {
        let old: super::Config = serde_json::from_str(r#"{"volume":0.4,"crossfade_secs":6}"#).unwrap();
        assert!(old.flow_shuffle);
        assert!(super::Config::default().flow_shuffle);
        for on in [false, true] {
            let set = super::Config { flow_shuffle: on, ..Default::default() };
            let text = serde_json::to_string(&set).unwrap();
            assert!(text.contains(&format!("\"flow_shuffle\":{on}")), "{text}");
            let back: super::Config = serde_json::from_str(&text).unwrap();
            assert_eq!(back.flow_shuffle, on);
        }
    }

    #[test]
    fn normalization_reads_old_on_off_settings_and_keeps_its_level() {
        use super::Level;
        let on: super::Config = serde_json::from_str(r#"{"level_volume": true}"#).unwrap();
        assert_eq!(on.level(), Level::Normal);
        let off: super::Config = serde_json::from_str(r#"{"level_volume": false}"#).unwrap();
        assert_eq!(off.level(), Level::Off);
        let none: super::Config = serde_json::from_str("{}").unwrap();
        assert_eq!(none.level(), Level::Normal);
        for level in [Level::Off, Level::Normal, Level::Loud] {
            let mut c = super::Config::default();
            c.set_level(level);
            let json = serde_json::to_string(&c).unwrap();
            let back: super::Config = serde_json::from_str(&json).unwrap();
            assert_eq!(back.level(), level);
            let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
            assert_eq!(raw["level_volume"], serde_json::Value::Bool(level != Level::Off));
        }
        // Off and on again comes back as it was: Loud stays Loud.
        let mut c = super::Config::default();
        c.set_level(Level::Loud);
        c.set_level(Level::Off);
        c.level_volume = true;
        assert_eq!(c.level(), Level::Loud);
    }

    #[test]
    fn work_offline_and_the_music_folders_are_kept_as_set() {
        // Settings from before them: off, and no folders.
        let old: super::Config = serde_json::from_str(r#"{"youtube_only": true}"#).unwrap();
        assert!(!old.work_offline && old.folders.is_empty());
        // Set, they come back as set.
        let mut cfg = super::Config::default();
        cfg.work_offline = true;
        cfg.folders = vec![r"C:\Users\someone\Music".into(), r"E:\FLAC".into()];
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(kept.work_offline);
        assert_eq!(kept.folders, cfg.folders);
        // And the other way.
        cfg.work_offline = false;
        cfg.folders.clear();
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(!kept.work_offline && kept.folders.is_empty());
    }

    #[test]
    fn the_tour_is_for_anyone_who_has_not_seen_it() {
        // No settings yet: a first run, which is shown it.
        assert!(!super::Config::default().tour_seen);
        // Settings from before the tour: a returning listener, shown it too.
        let old: super::Config = serde_json::from_str(r#"{"discord": false, "discord_rev": 1}"#).unwrap();
        assert!(!old.tour_seen);
        // Seen, as kept.
        let seen: super::Config = serde_json::from_str(r#"{"tour_seen": true}"#).unwrap();
        assert!(seen.tour_seen);
        // Once kept, as kept.
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&super::Config::default()).unwrap()).unwrap();
        assert!(!kept.tour_seen);
    }

    #[cfg(windows)]
    #[test]
    fn tokens_move_out_of_config_json_and_never_go_back() {
        use std::path::PathBuf;
        fn folder() -> PathBuf {
            std::env::temp_dir().join(format!("noobify-test-config-secrets-{}", std::process::id()))
        }
        fn file() -> PathBuf {
            folder().join("config.json")
        }
        static SETTINGS: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the test settings");
        let _ = std::fs::remove_dir_all(folder());
        std::fs::create_dir_all(folder()).unwrap();
        std::fs::write(file(), r#"{"discord": false, "discord_rev": 1, "tour_seen": true, "volume": 0.0, "refresh_token": "fake-refresh-token", "client_id": "fake-client", "discogs_token": "fake-discogs-token", "lastfm_key": "fake-key", "lastfm_secret": "fake-lastfm-secret", "lastfm_session": "fake-lastfm-session", "soundcloud_token": "fake-soundcloud-token"}"#).unwrap();
        let secrets = folder().join("secrets.bin");
        let cfg = super::loaded(&SETTINGS, &secrets);
        assert_eq!((cfg.refresh_token.as_str(), cfg.lastfm_session.as_str()), ("fake-refresh-token", "fake-lastfm-session"), "the sign-in is kept");
        let written = std::fs::read_to_string(file()).unwrap();
        for gone in ["fake-refresh-token", "refresh_token", "fake-discogs-token", "fake-lastfm-secret", "fake-lastfm-session", "fake-soundcloud-token"] {
            assert!(!written.contains(gone), "{gone} in {written}");
        }
        // Not secrets: the app's id and Last.fm's API key, which goes in every link.
        assert!(written.contains("fake-client") && written.contains("fake-key") && written.contains("\"tour_seen\": true"));
        assert!(!String::from_utf8_lossy(&std::fs::read(&secrets).unwrap()).contains("fake-"));

        // Signing in and out again changes secrets.bin only.
        super::changed(&SETTINGS, &secrets, |c| c.refresh_token = "fake-other-token".into());
        assert!(!std::fs::read_to_string(file()).unwrap().contains("fake-other-token"));
        assert_eq!(super::loaded(&SETTINGS, &secrets).refresh_token, "fake-other-token");
        super::changed(&SETTINGS, &secrets, |c| {
            for s in [&mut c.refresh_token, &mut c.discogs_token, &mut c.lastfm_secret, &mut c.lastfm_session, &mut c.soundcloud_token] {
                s.clear();
            }
        });
        assert!(!secrets.exists(), "signed out of everything, secrets.bin goes");
        let _ = std::fs::remove_dir_all(folder());
    }

    #[cfg(windows)]
    #[test]
    fn settings_lost_or_damaged_keep_the_sign_ins() {
        use std::path::PathBuf;
        fn folder() -> PathBuf {
            std::env::temp_dir().join(format!("noobify-test-config-lost-{}", std::process::id()))
        }
        fn file() -> PathBuf {
            folder().join("config.json")
        }
        // Each a new start: the settings read afresh from the same folder.
        static FIRST: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the first test settings");
        static LOST: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the lost test settings");
        static DAMAGED: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the damaged test settings");
        let _ = std::fs::remove_dir_all(folder());
        std::fs::create_dir_all(folder()).unwrap();
        let secrets = folder().join("secrets.bin");
        std::fs::write(file(), r#"{"volume": 0.0, "refresh_token": "fake-refresh-token", "discogs_token": "fake-discogs-token"}"#).unwrap();
        assert_eq!(super::loaded(&FIRST, &secrets).refresh_token, "fake-refresh-token");
        assert!(secrets.exists());

        // config.json gone: everything sealed comes back, and it is marked again.
        std::fs::remove_file(file()).unwrap();
        crate::secrets::forget(&secrets);
        let cfg = super::loaded(&LOST, &secrets);
        assert_eq!((cfg.refresh_token.as_str(), cfg.discogs_token.as_str()), ("fake-refresh-token", "fake-discogs-token"));
        assert!(std::fs::read_to_string(file()).unwrap().contains("\"secrets_sealed\": true"));

        // config.json that makes no sense, set aside: the same.
        std::fs::write(file(), "{ not json").unwrap();
        crate::secrets::forget(&secrets);
        let cfg = super::loaded(&DAMAGED, &secrets);
        assert_eq!((cfg.refresh_token.as_str(), cfg.discogs_token.as_str()), ("fake-refresh-token", "fake-discogs-token"));
        assert!(folder().join("config.damaged.json").exists());
        assert!(std::fs::read_to_string(file()).unwrap().contains("\"secrets_sealed\": true"));
        let _ = std::fs::remove_dir_all(folder());
    }

    /// macOS, Linux: while the system's keyring can't be asked (none running this time,
    /// locked, refused), no token is written to config.json, which they went back into
    /// in plain text, readable by every account: what is signed in to meanwhile is kept
    /// in secrets.bin (0600) beside what the keyring holds, the keyring is asked again
    /// with a later change, and then holds them all. Tokens an earlier noobify left in
    /// config.json leave it when it is read, and config.json is its owner's alone.
    #[cfg(unix)]
    #[test]
    fn a_keyring_out_of_reach_never_puts_tokens_in_the_settings() {
        use crate::keyring::fake::{self, KEYRING};
        use std::os::unix::fs::PermissionsExt;
        use std::path::PathBuf;
        fn folder() -> PathBuf {
            std::env::temp_dir().join(format!("noobify-test-config-keyring-{}", std::process::id()))
        }
        fn file() -> PathBuf {
            folder().join("config.json")
        }
        // Each a new start: the settings read afresh from the same folder.
        static FIRST: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the first keyring test settings");
        static SECOND: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the second keyring test settings");
        let _ = std::fs::remove_dir_all(folder());
        std::fs::create_dir_all(folder()).unwrap();
        let secrets = folder().join("secrets.bin");
        let mode = |file: &std::path::Path| std::fs::metadata(file).unwrap().permissions().mode() & 0o777;
        let settings = || std::fs::read_to_string(file()).unwrap();
        let in_keyring = || KEYRING.with(|k| String::from_utf8_lossy(k.borrow().entries.get(secrets.to_string_lossy().as_ref()).map_or(&[][..], Vec::as_slice)).into_owned());
        let asked = || KEYRING.with(|k| k.borrow().asked);

        // Left by a noobify that could not reach the keyring: tokens in plain text, in a
        // file anyone could read. With a keyring there, they move into it.
        std::fs::write(file(), r#"{"volume": 0.0, "refresh_token": "fake-refresh-token", "discogs_token": "fake-discogs-token"}"#).unwrap();
        std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o644)).unwrap();
        fake::turn_on(false);
        assert_eq!(super::loaded(&FIRST, &secrets).refresh_token, "fake-refresh-token");
        assert!(!settings().contains("fake-") && !settings().contains("refresh_token"), "{}", settings());
        assert_eq!((mode(&file()), mode(&secrets)), (0o600, 0o600));
        assert!(in_keyring().contains("fake-refresh-token") && in_keyring().contains("fake-discogs-token"));
        assert!(!String::from_utf8_lossy(&std::fs::read(&secrets).unwrap()).contains("fake-"));

        // The next start, the keyring is out of reach: nothing it holds can be read, and
        // nothing of it is lost. What is signed in to now goes to secrets.bin, not
        // config.json, and not into the keyring over what it holds.
        crate::secrets::forget(&secrets);
        KEYRING.with(|k| k.borrow_mut().down = true);
        assert_eq!(super::loaded(&SECOND, &secrets).refresh_token, "");
        super::changed(&SECOND, &secrets, |c| c.soundcloud_token = "fake-soundcloud-token".into());
        assert!(!settings().contains("fake-") && !settings().contains("soundcloud_token"), "{}", settings());
        assert_eq!((mode(&file()), mode(&secrets)), (0o600, 0o600));
        let beside = String::from_utf8_lossy(&std::fs::read(&secrets).unwrap()).into_owned();
        assert!(beside.starts_with("noobify secrets, newer than the keyring's") && beside.contains("fake-soundcloud-token") && !beside.contains("fake-refresh-token"), "{beside}");
        assert!(in_keyring().contains("fake-refresh-token") && !in_keyring().contains("fake-soundcloud-token"));
        // Signed out of it again: secrets.bin stays, as what says the keyring has some.
        super::changed(&SECOND, &secrets, |c| c.soundcloud_token.clear());
        assert!(secrets.exists() && in_keyring().contains("fake-refresh-token"));
        super::changed(&SECOND, &secrets, |c| c.soundcloud_token = "fake-soundcloud-token".into());
        // (And it is not asked with each change meanwhile.)
        let before = asked();
        super::changed(&SECOND, &secrets, |c| c.volume = 0.25);
        assert_eq!(super::loaded(&SECOND, &secrets).soundcloud_token, "fake-soundcloud-token");
        assert_eq!(asked(), before);

        // Back in reach, and its wait over: the next change asks it again. What it held
        // comes back, what was signed in to since stays, and it holds them all.
        KEYRING.with(|k| k.borrow_mut().down = false);
        fake::wait_over();
        super::changed(&SECOND, &secrets, |c| c.volume = 0.5);
        let cfg = super::loaded(&SECOND, &secrets);
        assert_eq!((cfg.refresh_token.as_str(), cfg.discogs_token.as_str(), cfg.soundcloud_token.as_str()), ("fake-refresh-token", "fake-discogs-token", "fake-soundcloud-token"));
        assert!(["fake-refresh-token", "fake-discogs-token", "fake-soundcloud-token"].iter().all(|t| in_keyring().contains(t)), "the keyring holds them all");
        assert!(!String::from_utf8_lossy(&std::fs::read(&secrets).unwrap()).contains("fake-"));
        assert!(!settings().contains("fake-"), "{}", settings());
        assert_eq!((mode(&file()), mode(&secrets)), (0o600, 0o600));
        crate::secrets::forget(&secrets);
        let _ = std::fs::remove_dir_all(folder());
    }

    /// macOS, Linux: settings that hold no token are this account's alone to read too,
    /// from the moment they are read (written before, they were anyone's to read).
    #[cfg(unix)]
    #[test]
    fn the_settings_are_their_owners_alone_to_read() {
        use std::os::unix::fs::PermissionsExt;
        use std::path::PathBuf;
        fn folder() -> PathBuf {
            std::env::temp_dir().join(format!("noobify-test-config-private-{}", std::process::id()))
        }
        fn file() -> PathBuf {
            folder().join("config.json")
        }
        static SETTINGS: crate::store::Store<super::Config> = crate::store::Store::pretty(file, "the private test settings");
        let _ = std::fs::remove_dir_all(folder());
        std::fs::create_dir_all(folder()).unwrap();
        let secrets = folder().join("secrets.bin");
        let mode = || std::fs::metadata(file()).unwrap().permissions().mode() & 0o777;
        std::fs::write(file(), r#"{"volume": 0.0}"#).unwrap();
        std::fs::set_permissions(file(), std::fs::Permissions::from_mode(0o644)).unwrap();
        super::loaded(&SETTINGS, &secrets);
        assert_eq!(mode(), 0o600, "as it was found");
        super::changed(&SETTINGS, &secrets, |c| c.volume = 0.5);
        assert_eq!(mode(), 0o600, "as it is written");
        assert_eq!(std::fs::read_dir(folder()).unwrap().count(), 1, "nothing of the writing is left beside it");
        crate::secrets::forget(&secrets);
        let _ = std::fs::remove_dir_all(folder());
    }

    #[cfg(windows)]
    #[test]
    fn the_settings_written_hold_no_secrets() {
        let cfg = super::Config { refresh_token: "fake-refresh-token".into(), spotify_session: "fake-session".into(), soundcloud_token: "fake-sc".into(), lastfm_secret: "fake-secret".into(), lastfm_session: "fake-sk".into(), discogs_token: "fake-discogs".into(), discord_access: "fake-discord-access".into(), discord_refresh: "fake-discord-refresh".into(), sync_key: "fake-sync-key".into(), ..Default::default() };
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(!json.contains("fake-"), "{json}");
        for field in ["refresh_token", "spotify_session", "soundcloud_token", "lastfm_secret", "lastfm_session", "discogs_token", "discord_access", "discord_refresh", "sync_key"] {
            assert!(!json.contains(field), "{field} in {json}");
        }
    }

    #[test]
    fn the_interface_size_is_kept_and_starts_usual() {
        assert_eq!(super::Config::default().ui_size, 0);
        // Settings from before there was one: the usual size.
        let old: super::Config = serde_json::from_str(r#"{"discord": false, "discord_rev": 1}"#).unwrap();
        assert_eq!(old.ui_size, 0);
        let larger = super::Config { ui_size: 2, ..Default::default() };
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&larger).unwrap()).unwrap();
        assert_eq!(kept.ui_size, 2);
    }

    #[test]
    fn plays_from_other_spotify_devices_start_kept_and_off_stays_off() {
        assert!(super::Config::default().keep_spotify_recent);
        // Settings from before it was a choice: kept.
        let old: super::Config = serde_json::from_str(r#"{"discord": false, "autoplay": true}"#).unwrap();
        assert!(old.keep_spotify_recent);
        let off = super::Config { keep_spotify_recent: false, ..Default::default() };
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&off).unwrap()).unwrap();
        assert!(!kept.keep_spotify_recent);
    }

    /// Settings written by 0.5.0 (`update::FLOOR`, the oldest one can go back to), with
    /// streaming from Spotify itself still on, read whole: its other choices kept, the
    /// streaming key let go of, and nothing of it written back.
    #[test]
    fn settings_from_0_5_0_with_legacy_spotify_streaming_still_read() {
        let old = r#"{"client_id":"abc","seen_version":"0.5.0","refresh_token":"","volume":0.4,"lyrics":true,"theme":3,"shuffle":1,"repeat":2,"video":true,"video_share":0.5,"crossfade_secs":0,"keep_spotify_recent":false,"legacy_spotify_stream":true,"output_device":"Headphones"}"#;
        let cfg: super::Config = serde_json::from_str(old).unwrap();
        assert_eq!((cfg.client_id.as_str(), cfg.seen_version.as_str(), cfg.theme, cfg.shuffle, cfg.repeat), ("abc", "0.5.0", 3, 1, 2));
        assert!((cfg.volume - 0.4).abs() < 1e-6 && !cfg.keep_spotify_recent && cfg.output_device == "Headphones");
        let written = serde_json::to_string(&cfg).unwrap();
        assert!(!written.contains("legacy_spotify_stream"), "{written}");
        // (Off, as most 0.5.0 settings were: the same.)
        let off: super::Config = serde_json::from_str(&old.replace(r#""legacy_spotify_stream":true"#, r#""legacy_spotify_stream":false"#)).unwrap();
        assert_eq!(off.theme, 3);
        // Its video at the old half of the width moves to the wider one, once.
        let mut moved = cfg.clone();
        super::video_share_once(&mut moved);
        assert_eq!((moved.video_share, moved.video_share_rev), (0.65, 1));
    }

    #[test]
    fn shuffle_and_repeat_are_kept_and_older_settings_start_off() {
        let old: super::Config = serde_json::from_str(r#"{"discord": false, "autoplay": true}"#).unwrap();
        assert_eq!((old.shuffle, old.repeat), (0, 0));
        let set = super::Config { shuffle: 2, repeat: 1, ..Default::default() };
        let kept: super::Config = serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!((kept.shuffle, kept.repeat), (2, 1));
    }

    /// A fresh install starts in Clear only where its glass can be drawn; anywhere
    /// else (macOS, Linux, Windows 10) in Midnight, a dark theme of noobify's own that
    /// needs nothing of the system and has nothing to apologise for. Settings saved
    /// before stay as they were, Clear among them.
    #[test]
    fn a_fresh_install_without_glass_starts_in_a_theme_of_its_own() {
        use crate::theme::{Ground, glass, theme};
        assert_eq!(super::fresh_theme(true), 6);
        assert_eq!(theme(super::fresh_theme(true)).ground, Ground::Glass);
        let plain = super::fresh_theme(false);
        assert_eq!(theme(plain).name, "Midnight");
        assert_eq!(theme(plain).ground, Ground::Colour, "drawn from noobify's own colours, not the wallpaper or the glass");
        // The default is the one for this machine, in the list of themes as it is now.
        let fresh = super::Config::default();
        assert_eq!((fresh.theme, fresh.theme_list), (super::fresh_theme(glass::possible()), super::THEME_LIST));
        if !glass::possible() {
            assert_eq!(fresh.theme, 2);
            assert!(fresh.backdrop != crate::theme::Behind::Glass || crate::theme::no_glass().is_none(), "a fresh install is never told its theme can't be drawn");
        }
        // Saved settings are read as written: Clear stays Clear, glass or none, and so
        // does every other theme.
        for saved in 0..=10u8 {
            let read: super::Config = serde_json::from_str(&format!(r#"{{"theme": {saved}, "theme_list": 2, "volume": 0.3}}"#)).unwrap();
            assert_eq!((read.theme, read.theme_list), (saved, 2));
            let again: super::Config = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
            assert_eq!(again.theme, saved);
        }
        let golden: super::Config = serde_json::from_str(include_str!("fixtures/golden-0.5.0/config.json")).unwrap();
        assert_eq!(golden.theme, 6);
    }

    /// Settings saved in Skyline, a theme there was, open in the default theme, however
    /// it was written down, keep everything else and are written back so; every theme
    /// there is, and Ember under the list where it was 5, is left alone.
    #[test]
    fn settings_saved_in_skyline_open_in_the_default_theme() {
        use crate::theme::{ColorMode, numbered};
        let read = |name: &str, json: &str| {
            let path = crate::store::test_profile().join(format!("{name}.json"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, json).unwrap();
            path
        };
        let fresh = super::Config::default().theme;
        assert!(numbered(fresh).is_some_and(|t| t.name == "Clear" || t.name == "Midnight"));
        let settled = |json: &str| {
            let mut cfg: super::Config = serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"));
            super::migrated(&mut cfg);
            cfg
        };
        for saved in [r#"5, "theme_list": 2"#, r#""Skyline", "theme_list": 2"#, r#""skyline", "theme_list": 2"#, r#""Skyline""#, r#""skyline""#, r#"null"#, r#"900"#] {
            let cfg = settled(&format!(r##"{{"theme": {saved}, "volume": 0.3, "theme_colors": {{"mode": "custom", "bg": "#010203"}}}}"##));
            assert_eq!((cfg.theme, cfg.theme_list, cfg.volume), (fresh, super::THEME_LIST, 0.3), "{saved}");
            assert!(!cfg.theme_colors.changes(), "{saved}: colours picked over Skyline are laid on another theme");
            // As it is written after, it stays.
            let again = settled(&serde_json::to_string(&cfg).unwrap());
            assert_eq!((again.theme, again.volume), (fresh, 0.3), "{saved}");
        }
        // An accent goes along, as to any theme.
        let accent = settled(r##"{"theme": 5, "theme_list": 2, "theme_colors": {"mode": "accent", "accent": "#ff80aa"}}"##);
        assert_eq!((accent.theme, accent.theme_colors.mode), (fresh, ColorMode::Accent));
        for t in &crate::theme::THEMES {
            assert_eq!(settled(&format!(r#"{{"theme": {}, "theme_list": 2}}"#, t.n)).theme, crate::theme::now(t.n).theme);
        }
        let old = settled(r#"{"theme": 5, "theme_list": 0}"#);
        assert_eq!((old.theme, crate::theme::migrated(old.theme, old.theme_list)), (5, 4));
        // From the file, as noobify reads and writes it.
        static STORE: crate::store::Store<super::Config> = crate::store::Store::pretty(|| crate::store::test_profile().join("skyline-settings.json"), "the settings");
        let path = read("skyline-settings", r#"{"theme": 5, "theme_list": 2, "volume": 0.3}"#);
        let secrets = crate::store::test_profile().join("skyline-settings-secrets.bin");
        assert_eq!(super::loaded(&STORE, &secrets).theme, fresh);
        super::changed(&STORE, &secrets, |c| c.volume = 0.4);
        let written: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((written["theme"].as_u64(), written["theme_list"].as_u64()), (Some(fresh.into()), Some(super::THEME_LIST.into())), "{written}");
        let _ = std::fs::remove_file(path);
    }

    /// Settings from before the backdrop was the listener's to pick look exactly as they did:
    /// every theme there was, with its colours to the last one, what was behind it and how
    /// the listener had set all of it, read, written and read again.
    #[test]
    fn settings_from_every_older_theme_look_as_they_did() {
        use crate::theme::{Behind, THEMES, glass, shown_in};
        use eframe::egui;
        let settled = |json: &str| {
            let mut cfg: super::Config = serde_json::from_str(json).unwrap_or_else(|e| panic!("{json}: {e}"));
            super::migrated(&mut cfg);
            // (Settled once is settled: written and read, nothing of it moves.)
            let mut again: super::Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
            super::migrated(&mut again);
            assert_eq!(serde_json::to_value(&cfg).unwrap(), serde_json::to_value(&again).unwrap());
            cfg
        };
        let old = |name: &str, more: &str| settled(&format!(r##"{{"theme": {}, "theme_list": 2, "volume": 0.3{more}}}"##, THEMES.iter().find(|t| t.name == name).unwrap().n));
        let custom = r##", "theme_colors": {"mode": "accent", "accent": "#ff80aa", "tint": 40, "guard": false}"##;
        let own = r##", "own_wallpaper": {"file": "wallpaper-0123456789abcdef.png", "follow": true, "zoom": 1.5, "focal": [0.25, 0.5]}"##;
        for name in ["Dusk", "Moss", "Nord"] {
            let cfg = old(name, custom);
            let theirs = THEMES.iter().find(|t| t.name == name).unwrap();
            assert_eq!((cfg.theme, cfg.backdrop, cfg.picture_colors, cfg.volume), (4, Behind::Theme, false, 0.3));
            assert_eq!(cfg.theme_colors.kept, Some(theirs.n));
            assert!(serde_json::to_value(cfg.theme_colors).unwrap()["kept"] == name);
            // Its palette whole, and with the listener's accent over it as it was.
            assert_eq!(shown_in(cfg.theme, cfg.backdrop, &old(name, "").theme_colors), theirs.palette.unwrap(), "{name}");
            let accent = shown_in(cfg.theme, cfg.backdrop, &cfg.theme_colors);
            assert_eq!((accent.accent, accent.bg), (egui::Color32::from_rgb(255, 128, 170), theirs.palette.unwrap().bg));
        }
        let desktop = old("Desktop", custom);
        assert_eq!((desktop.theme, desktop.backdrop, desktop.picture_colors), (1, Behind::Desktop, true));
        assert_eq!(desktop.theme_colors.surface.tint, Some(40), "its glass went");
        // Their own picture was in the desktop's place: there it is still, framed as it was.
        let picture = old("Desktop", own);
        assert_eq!((picture.backdrop, picture.picture_colors, picture.own_wallpaper.framing.zoom, picture.own_wallpaper.picked()), (Behind::Media, true, 1.5, true));
        let clear = old("Clear", own);
        assert_eq!((clear.theme, clear.backdrop), (6, if glass::possible() { Behind::Glass } else { Behind::Media }));
        // And kept, unseen, by one on a theme that never showed it.
        let ember = old("Ember", own);
        assert_eq!((ember.theme, ember.backdrop, ember.own_wallpaper.picked()), (4, Behind::Theme, true));
        for name in ["Dark", "Midnight", "Light", "Ember", "Sakura"] {
            let cfg = old(name, custom);
            assert_eq!((crate::theme::theme(cfg.theme).name, cfg.backdrop, cfg.picture_colors, cfg.theme_colors.kept), (name, Behind::Theme, false, None));
        }
        // What is picked since is not taken for something older.
        let since = settled(r#"{"theme": 1, "theme_list": 3, "backdrop": "media", "own_wallpaper": {"file": "0123456789abcdef0123456789abcdef.gif", "moves": true}}"#);
        assert_eq!((since.theme, since.backdrop, since.picture_colors), (1, Behind::Media, false));
    }

    /// Settings as 0.5.0 (`update::FLOOR`, the oldest a copy can go back to) wrote
    /// them still read, keeping what was set.
    #[test]
    fn settings_written_by_the_oldest_kept_version_still_read() {
        let old: super::Config = serde_json::from_str(include_str!("fixtures/golden-0.5.0/config.json")).unwrap();
        assert_eq!((old.volume, old.theme, old.viz_style, old.bank_gb, old.lyric_words), (0.55, 6, 2, 10, 1));
        assert_eq!(old.discord_link.hidden, ["top_playlist"]);
        let again: super::Config = serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        assert_eq!((again.volume, again.theme, again.bank_gb), (0.55, 6, 10));
    }
}
