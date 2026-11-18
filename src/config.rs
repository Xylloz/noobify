use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Config {
    pub client_id: String,
    pub refresh_token: String,
    pub volume: f32,
    /// When Spotify refuses to stream to this app: take each song's audio from
    /// YouTube (true), or have the official Spotify app play it (false).
    pub audio_from_youtube: bool,
    /// Show lyrics in the Now Playing view.
    pub lyrics: bool,
    /// Even out loudness between songs that come from YouTube.
    pub level_volume: bool,
    /// How much disk the song bank may use, in GB.
    pub bank_gb: u32,
    /// The keyboard's play/pause, next and previous keys control noobify.
    pub media_keys: bool,
    /// Visualiser look: 0 bars, 1 wave, 2 blocks, 3 classic, 4 off.
    pub viz_style: u8,
    /// A faint live spectrum behind the player bar.
    pub viz_in_bar: bool,
    /// Colour theme: 0 follows the wallpaper, 1 midnight, 2 ember, 3 paper.
    pub theme: u8,
    /// When the queue is on its last song, add similar songs so the music carries on.
    pub autoplay: bool,
    /// Where the mini player was last left on the screen.
    pub mini_pos: Option<[f32; 2]>,
    /// Text font: 0 Segoe UI with monospace accents, 1 JetBrains Mono (the default),
    /// 2 Cascadia Code, 3 Consolas.
    pub font: u8,
    /// The equaliser: whether it is on, and each band's gain in dB (31 Hz to 16 kHz).
    pub eq_on: bool,
    pub eq: [f32; 10],
    /// Show the music video in Now Playing for songs that have an official one.
    pub video: bool,
    /// Hold lyrics and video back by this many ms, for sound that reaches the ears late
    /// (through a mixer or wireless headphones). Negative brings them forward.
    pub sound_delay: i32,
    /// Playlists, albums and artists the user does not want to see in noobify (id and
    /// name). Hidden here only: nothing about them changes on Spotify.
    pub hidden: Vec<(String, String)>,
    /// Run as a YouTube player only, without a Spotify account.
    pub youtube_only: bool,
    /// Where downloaded songs are saved; empty for a Noobify folder in Music.
    pub download_dir: String,
    /// The accent colours wander with the music.
    pub drift: bool,
    /// How far Up next goes from the artist of the song it follows: 0 stays with the
    /// artist and album, 1 mixes in neighbouring artists, 2 mostly moves on.
    pub reach: u8,
    /// Songs skipped early again and again are no longer suggested.
    pub skip_memory: bool,
    /// Home ends with scenes and crates to dig through.
    pub home_crates: bool,
    /// Which list of themes `theme` counts in; settings from before the list was cut
    /// to four have 0 here and are moved over once.
    #[serde(default)]
    pub theme_list: u8,
    /// The SoundCloud profile whose likes and playlists show in the library (its name
    /// as in its links), and optionally that account's token, for private ones.
    pub soundcloud_user: String,
    pub soundcloud_token: String,
    /// Last.fm: the API key and shared secret of an API account, then the listener's
    /// own account once connected, and whether plays are sent to it.
    pub lastfm_key: String,
    pub lastfm_secret: String,
    pub lastfm_user: String,
    pub lastfm_session: String,
    pub scrobble: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { client_id: String::new(), refresh_token: String::new(), volume: 0.7, audio_from_youtube: true, lyrics: true, level_volume: true, bank_gb: 3, media_keys: true, viz_style: 0, viz_in_bar: true, theme: 0, autoplay: true, mini_pos: None, font: 1, eq_on: false, eq: [0.0; 10], drift: true, theme_list: 1, video: false, sound_delay: 0, download_dir: String::new(), youtube_only: false, hidden: Vec::new(), reach: 1, skip_memory: true, home_crates: true, soundcloud_user: String::new(), soundcloud_token: String::new(), lastfm_key: String::new(), lastfm_secret: String::new(), lastfm_user: String::new(), lastfm_session: String::new(), scrobble: true }
    }
}

/// Folder holding everything Noobify remembers.
pub fn dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("noobify")
}

fn path() -> PathBuf {
    dir().join("config.json")
}

pub fn load() -> Config {
    std::fs::read_to_string(path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Read-modify-write, so background threads never clobber each other's fields.
pub fn update(f: impl FnOnce(&mut Config)) {
    let mut cfg = load();
    f(&mut cfg);
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(s) = serde_json::to_string_pretty(&cfg) {
        let _ = std::fs::write(p, s);
    }
}
