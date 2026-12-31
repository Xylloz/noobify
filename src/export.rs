//! Portable playlist folder export and folder / M3U8 / manifest import.
//!
//! Exporting a playlist writes a self-contained folder (`<ChosenDir>/<Sanitized Name>/`)
//! containing numbered audio files, `playlist.m3u8` (UTF-8 `#EXTM3U` with `#EXTINF`),
//! and `noobify-playlist.json` (versioned metadata manifest with zero tokens or PII).
//!
//! - Local tracks (`local:`) are copied directly in their original format with zero
//!   re-encoding and zero uploads.
//! - Streamed tracks (Spotify / catalogue / YouTube / SoundCloud) are resolved via
//!   `youtube::source_for(track, true)` and fetched through `steady.rs` pacing so
//!   YouTube is never rate-limited.
//! - Transcoding (MP3 320k / WAV) uses noobify's `ffmpeg` helper (`youtube::tool`,
//!   which sets `CREATE_NO_WINDOW` on Windows).
//! - Re-running an export into the same folder skips already-completed non-empty files
//!   and overwrites 0-byte leftovers.
//!
//! Dropping an exported folder, a `playlist.m3u8`, or a `noobify-playlist.json` onto
//! noobify imports it as a new local playlist in exact order.

use crate::api::Track;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const MANIFEST_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "noobify-playlist.json";
pub const M3U8_FILE: &str = "playlist.m3u8";
pub const PENDING_EXPORT_FILE: &str = "pending_export.json";

/// Maximum characters for a sanitized playlist folder name.
const MAX_FOLDER_CHARS: usize = 80;
/// Maximum characters for a sanitized track base name (before index prefix and extension).
const MAX_TRACK_CHARS: usize = 120;

/// Audio extensions accepted when importing an exported playlist folder / M3U8 / manifest
/// (includes `local::KINDS` plus original stream containers like WebM/Matroska).
const EXTRA_AUDIO_EXTS: [&str; 4] = ["webm", "weba", "mka", "audio"];

/// Export audio format for non-local tracks. Local files are always copied as-is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// MP3 320 kbps via ffmpeg (`libmp3lame`).
    #[default]
    Mp3,
    /// Copy cached/downloaded stream bytes as-is without transcoding.
    Original,
    /// Uncompressed 24-bit PCM WAV via ffmpeg (`pcm_s24le`).
    Wav,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Mp3, Format::Original, Format::Wav];

    pub fn label(self) -> &'static str {
        match self {
            Format::Mp3 => "MP3 (320k)",
            Format::Original => "Original audio",
            Format::Wav => "WAV",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Format::Mp3 => "320 kbps MP3 — plays everywhere, compact size",
            Format::Original => "Copies each song as it came, with nothing converted",
            Format::Wav => "Uncompressed 24-bit PCM WAV — largest files",
        }
    }

    pub fn needs_ffmpeg(self) -> bool {
        !matches!(self, Format::Original)
    }
}

/// Pre-flight counts and rough size estimates (per format) computed once on modal open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preflight {
    pub total: usize,
    pub local: usize,
    pub missing_local: usize,
    pub cached: usize,
    pub to_fetch: usize,
    pub unavailable: usize,
    pub estimated_mp3_bytes: u64,
    pub estimated_original_bytes: u64,
    pub estimated_wav_bytes: u64,
    pub folder_name: String,
    pub ffmpeg_available: bool,
}

impl Preflight {
    /// Rough estimated total size in bytes for `format` without re-scanning disk or bank.
    pub fn estimated_bytes(&self, format: Format) -> u64 {
        match format {
            Format::Mp3 => self.estimated_mp3_bytes,
            Format::Original => self.estimated_original_bytes,
            Format::Wav => self.estimated_wav_bytes,
        }
    }
}

/// Default destination parent folder for portable playlist exports: uses the dedicated
/// `config.export_dir` if set, otherwise falls back to `youtube::exports()`.
pub fn default_export_dir() -> PathBuf {
    export_dir_of(&crate::config::load())
}

/// `default_export_dir`, for the settings `cfg`.
fn export_dir_of(cfg: &crate::config::Config) -> PathBuf {
    if let Some(dir) = cfg.export_dir.as_ref().filter(|s| !s.trim().is_empty()) {
        return PathBuf::from(dir);
    }
    crate::youtube::exports_of(cfg)
}

/// Whether a filename starts with a numbered export track prefix like `"01 - "` or `"100 - "`.
fn has_numbered_track_prefix(name: &str) -> bool {
    let digits = name.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits >= 2 && name[digits..].starts_with(" - ")
}

/// Whether `dir` looks like a playlist export folder (or an empty folder ready for one),
/// rather than a populated general directory like `C:\Users\x\Music`.
fn looks_like_export_dir(dir: &Path) -> bool {
    if dir.join(MANIFEST_FILE).is_file() || dir.join(M3U8_FILE).is_file() {
        return true;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut empty = true;
    for entry in entries.flatten() {
        empty = false;
        if entry.file_type().is_ok_and(|t| t.is_file())
            && entry.file_name().to_str().is_some_and(has_numbered_track_prefix)
        {
            return true;
        }
    }
    empty
}

/// Resolves the actual export target directory for `playlist_name` given `chosen_dir`.
///
/// Prevents folder-in-folder nesting (`.../rip/rip/`) when the user re-picks an existing
/// playlist export folder instead of its parent:
/// - If `chosen_dir` already contains a `noobify-playlist.json` manifest matching
///   `playlist_name` (ignoring ASCII case or sanitized folder name), `chosen_dir` itself
///   is returned.
/// - If `chosen_dir`'s leaf name matches the sanitized playlist folder name (ASCII
///   case-insensitive) AND `chosen_dir` looks like an export folder (has a manifest,
///   `playlist.m3u8`, at least one `^\d{2,} - ` numbered file, or is empty), `chosen_dir`
///   itself is returned. Populated general folders like `C:\Users\x\Music` for a playlist
///   named `"Music"` still nest into `Music/Music/` so unrelated library files are untouched.
/// - Otherwise `chosen_dir.join(sanitize_folder_name(playlist_name))`.
pub fn resolve_target_dir(chosen_dir: &Path, playlist_name: &str) -> PathBuf {
    let folder_name = sanitize_folder_name(playlist_name);
    if chosen_dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(&folder_name))
        && looks_like_export_dir(chosen_dir)
    {
        return chosen_dir.to_path_buf();
    }
    let manifest_path = chosen_dir.join(MANIFEST_FILE);
    if let Ok(text) = std::fs::read_to_string(&manifest_path)
        && let Ok(manifest) = parse_manifest(&text)
        && (manifest.name.eq_ignore_ascii_case(playlist_name) || sanitize_folder_name(&manifest.name).eq_ignore_ascii_case(&folder_name))
    {
        return chosen_dir.to_path_buf();
    }
    chosen_dir.join(&folder_name)
}

/// Directory to save into `config.export_dir` after a folder pick: when `resolve_target_dir`
/// reused `chosen_dir` directly (the user picked the playlist folder itself), remember its
/// parent so the next folder dialog opens at the parent rather than trapping the user inside
/// the playlist folder.
pub fn remember_parent_dir(chosen_dir: &Path, target_dir: &Path) -> PathBuf {
    if target_dir == chosen_dir {
        chosen_dir.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(chosen_dir).to_path_buf()
    } else {
        chosen_dir.to_path_buf()
    }
}

/// Persisted metadata for an in-progress or interrupted playlist folder export, enabling
/// a 1-click "Continue export" action across app restarts or cancellations.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PendingExport {
    pub playlist_key: String,
    pub playlist_name: String,
    pub target_dir: PathBuf,
    pub format: Format,
}

impl PendingExport {
    /// Whether this pending export belongs to the open page (`playlist_key` / `playlist_name`).
    pub fn matches(&self, playlist_key: &str, playlist_name: &str) -> bool {
        if !self.playlist_key.is_empty() && !playlist_key.is_empty() {
            self.playlist_key == playlist_key
        } else {
            self.playlist_name.eq_ignore_ascii_case(playlist_name)
        }
    }
}

/// Path to the persisted pending export record alongside `config.json`.
pub fn pending_export_path() -> PathBuf {
    crate::config::dir().join(PENDING_EXPORT_FILE)
}

/// Atomically writes `pending` to `path`.
pub fn save_pending_to(path: &Path, pending: &PendingExport) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let bytes = serde_json::to_vec_pretty(pending).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write_atomic(path, &bytes)
}

/// Loads a persisted pending export record from `path`, if present and valid.
pub fn load_pending_from(path: &Path) -> Option<PendingExport> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Removes the persisted pending export record at `path` if present.
pub fn clear_pending_at(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Persists the active unfinished export alongside `config.json`.
pub fn save_pending(pending: &PendingExport) {
    let _ = save_pending_to(&pending_export_path(), pending);
}

/// Loads any unfinished export persisted alongside `config.json`.
pub fn load_pending() -> Option<PendingExport> {
    load_pending_from(&pending_export_path())
}

/// Clears the persisted unfinished export record alongside `config.json`.
pub fn clear_pending() {
    clear_pending_at(&pending_export_path());
}

/// Counts how many tracks from `tracks` already have a non-empty exported audio file in
/// `target_dir` for `format` (ignoring 0-byte files and `.part` leftovers).
///
/// Uses `local::quick` rather than `local::path` so missing or moved local files never
/// trigger folder walks or DB writes during background resume checks.
pub fn count_existing_tracks(target_dir: &Path, tracks: &[Track], format: Format) -> usize {
    count_existing_tracks_with(target_dir, tracks, format, |uri| crate::local::quick(uri))
}

fn count_existing_tracks_with(target_dir: &Path, tracks: &[Track], format: Format, resolve_local: impl Fn(&str) -> Option<PathBuf>) -> usize {
    if !target_dir.is_dir() {
        return 0;
    }
    let total = tracks.len();
    let mut existing = 0usize;
    for (idx, track) in tracks.iter().enumerate() {
        let index_1based = idx + 1;
        if crate::local::is_local(&track.uri) {
            let found = if let Some(src_path) = resolve_local(&track.uri) {
                let ext = src_path.extension().and_then(|x| x.to_str()).unwrap_or("audio");
                is_non_empty_file(&target_dir.join(track_filename(index_1based, total, track, ext)))
            } else {
                find_existing_original(target_dir, &track_stem(index_1based, total, track)).is_some()
            };
            if found {
                existing += 1;
            }
            continue;
        }
        if track.unloaded() {
            continue;
        }
        let found = match format {
            Format::Mp3 => is_non_empty_file(&target_dir.join(track_filename(index_1based, total, track, "mp3"))),
            Format::Wav => is_non_empty_file(&target_dir.join(track_filename(index_1based, total, track, "wav"))),
            Format::Original => find_existing_original(target_dir, &track_stem(index_1based, total, track)).is_some(),
        };
        if found {
            existing += 1;
        }
    }
    existing
}

/// Rough byte size of one non-local track in `format`.
pub fn estimate_track_bytes(track: &Track, format: Format, banked_bytes: Option<u64>) -> u64 {
    let duration_ms = track.duration_ms;
    match format {
        Format::Original => banked_bytes.unwrap_or_else(|| crate::bank::song_bytes(duration_ms)),
        // 320 kbps = 40,000 bytes/sec = 40 bytes/ms; default ~4 min (9.6 MB) if unknown.
        Format::Mp3 => {
            if duration_ms == 0 {
                9_600_000
            } else {
                duration_ms as u64 * 40
            }
        }
        // 44.1 kHz stereo 24-bit PCM ≈ 264,600 bytes/sec ≈ 265 bytes/ms; default ~4 min.
        Format::Wav => {
            if duration_ms == 0 {
                63_500_000
            } else {
                duration_ms as u64 * 265
            }
        }
    }
}

/// Computes pre-flight counts, ffmpeg availability, and per-format size estimates once.
pub fn preflight(playlist_name: &str, tracks: &[Track]) -> Preflight {
    let mut out = Preflight {
        total: tracks.len(),
        folder_name: sanitize_folder_name(playlist_name),
        ffmpeg_available: crate::youtube::has_tool("ffmpeg"),
        ..Default::default()
    };
    for t in tracks {
        if crate::local::is_local(&t.uri) {
            out.local += 1;
            if let Some(p) = crate::local::path(&t.uri) {
                let bytes = std::fs::metadata(&p).map(|m| m.len()).unwrap_or_else(|_| crate::bank::song_bytes(t.duration_ms));
                out.estimated_mp3_bytes = out.estimated_mp3_bytes.saturating_add(bytes);
                out.estimated_original_bytes = out.estimated_original_bytes.saturating_add(bytes);
                out.estimated_wav_bytes = out.estimated_wav_bytes.saturating_add(bytes);
            } else {
                out.missing_local += 1;
            }
            continue;
        }
        if t.unloaded() {
            out.unavailable += 1;
            continue;
        }
        let banked_bytes = if let Some(bank_file) = crate::youtube::banked_file(t) {
            out.cached += 1;
            Some(std::fs::metadata(&bank_file).ok().map(|m| m.len()))
        } else if crate::youtube::source_for(t, true).is_some() {
            out.to_fetch += 1;
            Some(None)
        } else {
            out.unavailable += 1;
            None
        };
        if let Some(bytes) = banked_bytes {
            out.estimated_mp3_bytes = out.estimated_mp3_bytes.saturating_add(estimate_track_bytes(t, Format::Mp3, bytes));
            out.estimated_original_bytes = out.estimated_original_bytes.saturating_add(estimate_track_bytes(t, Format::Original, bytes));
            out.estimated_wav_bytes = out.estimated_wav_bytes.saturating_add(estimate_track_bytes(t, Format::Wav, bytes));
        }
    }
    out
}

/// Live progress shared between the background export worker and the UI.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub current: usize,
    pub total: usize,
    pub track_label: String,
    pub status: String,
    pub exported: usize,
    pub skipped: usize,
    pub failed: usize,
}

/// Final result of a playlist folder export.
#[derive(Clone, Debug)]
pub struct ExportSummary {
    pub playlist_name: String,
    pub target_dir: PathBuf,
    pub exported: usize,
    pub skipped: usize,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
    pub ffmpeg_missing: bool,
}

impl ExportSummary {
    pub fn toast_message(&self) -> String {
        let name = &self.playlist_name;
        if self.ffmpeg_missing {
            return format!(concat!("Export of \u{201c}{}\u{201d} needs ffmpeg (not found on ", crate::os::this_pc!(), "). Use Original audio to export without converting."), name);
        }
        let fail_n = self.failed.len();
        let mut parts = Vec::new();
        if self.exported > 0 {
            parts.push(format!("{} exported", self.exported));
        }
        if self.skipped > 0 {
            parts.push(format!("{} skipped", self.skipped));
        }
        if fail_n > 0 {
            parts.push(format!("{fail_n} failed"));
        }
        let counts = if parts.is_empty() { "no files written".to_owned() } else { parts.join(", ") };
        if self.cancelled {
            format!("Export of \u{201c}{name}\u{201d} cancelled ({counts})")
        } else {
            format!("Exported \u{201c}{name}\u{201d} ({counts})")
        }
    }
}

/// A fetched song already exported here (an export taken up again) is listed as the
/// app's too (see `origin`), wherever this folder is: one exported before the list was
/// kept, or into a folder the list's first fill didn't look in.
fn note_kept(path: &Path) {
    if let Err(e) = crate::origin::note_file(path) {
        crate::trace(&format!("export: a song exported before wasn't listed ({e})"));
    }
}

/// Versioned `noobify-playlist.json` manifest written into every exported folder.
/// Never stores tokens, secrets, or user PII.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Manifest {
    pub version: u32,
    pub name: String,
    /// Unix timestamp (seconds) when the export ran.
    pub exported_at: u64,
    pub format: Format,
    #[serde(default)]
    pub tracks: Vec<ManifestTrack>,
}

/// One track entry inside `noobify-playlist.json`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ManifestTrack {
    /// 1-based position in the playlist.
    pub index: usize,
    /// Relative filename inside the exported folder.
    pub filename: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub artists: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u32,
    #[serde(default)]
    pub source: String,
}

/// Result of importing a playlist folder, `playlist.m3u8`, or `noobify-playlist.json`.
#[derive(Clone)]
pub struct ImportedPlaylist {
    pub name: String,
    pub tracks: Vec<Track>,
    pub missing: usize,
}

// ---- Windows-safe filename & folder sanitization

pub(crate) fn is_windows_reserved(stem: &str) -> bool {
    let upper = stem.trim().to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "CONIN$"
            | "CONOUT$"
            | "COM0"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "COM\u{00B9}"
            | "COM\u{00B2}"
            | "COM\u{00B3}"
            | "LPT0"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
            | "LPT\u{00B9}"
            | "LPT\u{00B2}"
            | "LPT\u{00B3}"
    )
}

/// Sanitizes a single Windows path component (folder or filename stem):
/// strips/replaces illegal characters (`<>:"/\|?*` and control chars), neutralizes `..`
/// path traversal, strips leading/trailing dots and spaces, guards Windows reserved device
/// names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`), and caps length.
pub fn sanitize_component(raw: &str, max_chars: usize, fallback: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    // Neutralize any `..` sequences so path traversal is impossible even as substrings.
    while s.contains("..") {
        s = s.replace("..", ".");
    }
    // Collapse whitespace runs to a single space.
    let mut collapsed = String::with_capacity(s.len());
    let mut prev_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(c);
            prev_space = false;
        }
    }
    fn trim_edges(v: &str) -> &str {
        v.trim_matches(|c: char| c.is_whitespace() || c == '.')
    }
    let mut clean = trim_edges(&collapsed).to_owned();
    if clean.chars().count() > max_chars {
        clean = clean.chars().take(max_chars).collect();
        clean = trim_edges(&clean).to_owned();
    }
    if clean.is_empty() || clean.chars().all(|c| c == '_' || c == '.') {
        return fallback.to_owned();
    }
    // Windows reserves device names with or without an extension (`CON`, `NUL.txt`, `COM1.foo`).
    let first_stem = clean.split('.').next().unwrap_or(&clean);
    if is_windows_reserved(first_stem) {
        clean = format!("_{clean}");
        if clean.chars().count() > max_chars {
            clean = clean.chars().take(max_chars).collect();
            clean = trim_edges(&clean).to_owned();
        }
    }
    if clean.is_empty() { fallback.to_owned() } else { clean }
}

/// Safe Windows folder name for an exported playlist.
pub fn sanitize_folder_name(name: &str) -> String {
    sanitize_component(name, MAX_FOLDER_CHARS, "Playlist")
}

/// Clean artist & title pair for display, filenames, and M3U8 `#EXTINF`.
pub fn display_artist_title(track: &Track) -> (String, String) {
    if crate::youtube::is_track(&track.uri) && !crate::youtube::is_record(&track.uri) && track.uploader.is_empty() {
        let (artist, title, _) = crate::lyrics::wanted(track);
        return (artist.trim().to_owned(), title.trim().to_owned());
    }
    (track.artists.trim().to_owned(), track.name.trim().to_owned())
}

/// Human-readable `"Artist - Title"` label (with graceful fallbacks).
pub fn display_label(track: &Track) -> String {
    let (artist, title) = display_artist_title(track);
    match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, false) => title,
        (false, true) => artist,
        (true, true) => "Track".to_owned(),
    }
}

/// Zero-padded numbered stem (without extension): e.g. `"01 - Artist - Title"` or
/// `"001 - Artist - Title"` for playlists of 100+ tracks.
pub fn track_stem(index_1based: usize, total: usize, track: &Track) -> String {
    let width = if total >= 100 { total.to_string().len() } else { 2 };
    let base = sanitize_component(&display_label(track), MAX_TRACK_CHARS, "Track");
    format!("{index_1based:0width$} - {base}")
}

/// Full numbered Windows-safe filename for track `index_1based` of `total`.
pub fn track_filename(index_1based: usize, total: usize, track: &Track, ext: &str) -> String {
    let clean_ext: String = ext.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    let ext = if clean_ext.is_empty() { "audio" } else { clean_ext.as_str() };
    format!("{}.{ext}", track_stem(index_1based, total, track))
}

/// Identifies a track's source kind for `noobify-playlist.json`.
pub fn source_kind(uri: &str) -> &'static str {
    if crate::local::is_local(uri) {
        "local"
    } else if uri.starts_with("spotify:") {
        "spotify"
    } else if uri.starts_with("youtube:") {
        "youtube"
    } else if uri.starts_with("soundcloud:") {
        "soundcloud"
    } else if uri.starts_with("deezer:") {
        "deezer"
    } else if uri.starts_with("discogs:") {
        "discogs"
    } else {
        "other"
    }
}

/// Detects an audio file's container extension from its magic bytes (for `Format::Original`).
pub fn detect_audio_ext(path: &Path) -> &'static str {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else { return "audio" };
    let mut buf = [0u8; 64];
    let Ok(n) = f.read(&mut buf) else { return "audio" };
    let b = &buf[..n];
    if b.starts_with(b"\x1A\x45\xDF\xA3") {
        "webm"
    } else if b.len() >= 12 && &b[4..8] == b"ftyp" {
        "m4a"
    } else if b.starts_with(b"OggS") {
        if b.windows(8).any(|w| w == b"OpusHead") { "opus" } else { "ogg" }
    } else if b.starts_with(b"fLaC") {
        "flac"
    } else if b.len() >= 12 && b.starts_with(b"RIFF") && &b[8..12] == b"WAVE" {
        "wav"
    } else if b.len() >= 12 && b.starts_with(b"FORM") && (&b[8..12] == b"AIFF" || &b[8..12] == b"AIFC") {
        "aiff"
    } else if b.starts_with(b"ID3") {
        "mp3"
    } else if b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xF6) == 0xF0 {
        "aac"
    } else if b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xE0) == 0xE0 {
        "mp3"
    } else {
        "audio"
    }
}

fn is_non_empty_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0)
}

/// Checks if a resumable `Format::Original` output already exists for `stem` in `dir`.
fn find_existing_original(dir: &Path, stem: &str) -> Option<String> {
    let exts = ["webm", "m4a", "opus", "ogg", "mp3", "flac", "wav", "aac", "aiff", "oga", "wma", "aif", "alac", "weba", "mka", "audio"];
    for ext in exts {
        let name = format!("{stem}.{ext}");
        if is_non_empty_file(&dir.join(&name)) {
            return Some(name);
        }
    }
    None
}

/// Atomically replaces `to` with `from` without a remove-then-rename gap.
pub(crate) fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MoveFileExW};
        let src: Vec<u16> = from.as_os_str().encode_wide().chain([0]).collect();
        let dst: Vec<u16> = to.as_os_str().encode_wide().chain([0]).collect();
        let ok = unsafe { MoveFileExW(src.as_ptr(), dst.as_ptr(), MOVEFILE_REPLACE_EXISTING) };
        if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
    #[cfg(not(windows))]
    {
        std::fs::rename(from, to)
    }
}

/// Writes `bytes` atomically via a sibling `.part` file.
fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = part_path(dest);
    let _ = std::fs::remove_file(&part);
    if let Err(e) = std::fs::write(&part, bytes) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    if let Err(e) = replace_file(&part, dest) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(())
}

/// Copies `src` to `dest` via a sibling `.part` file so partial copies never appear at `dest`.
fn copy_atomic(src: &Path, dest: &Path) -> std::io::Result<()> {
    let part = part_path(dest);
    let _ = std::fs::remove_file(&part);
    if let Err(e) = std::fs::copy(src, &part) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    if !is_non_empty_file(&part) {
        let _ = std::fs::remove_file(&part);
        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "copied file was empty"));
    }
    if let Err(e) = replace_file(&part, dest) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(())
}

fn part_path(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

// ---- M3U8 & JSON manifest serialization and parsing

fn strip_newlines(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_owned()
}

/// Generates a UTF-8 `#EXTM3U` playlist string referencing relative filenames in exact order.
pub fn render_m3u8(playlist_name: &str, tracks: &[ManifestTrack]) -> String {
    let mut out = String::from("#EXTM3U\n");
    let title = strip_newlines(playlist_name);
    if !title.is_empty() {
        out.push_str(&format!("#PLAYLIST:{title}\n"));
    }
    for t in tracks {
        let secs: i64 = if t.duration_ms > 0 { (t.duration_ms as i64 + 500) / 1000 } else { -1 };
        let artist = strip_newlines(&t.artists);
        let name = strip_newlines(&t.name);
        let display = match (artist.is_empty(), name.is_empty()) {
            (false, false) => format!("{artist} - {name}"),
            (true, false) => name,
            (false, true) => artist,
            (true, true) => strip_newlines(&t.filename),
        };
        out.push_str(&format!("#EXTINF:{secs},{display}\n"));
        out.push_str(&strip_newlines(&t.filename));
        out.push('\n');
    }
    out
}

/// One parsed entry from a `.m3u8` playlist file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct M3u8Entry {
    pub path: String,
    pub duration_ms: u32,
    pub artist: String,
    pub title: String,
}

/// Parsed contents of a `.m3u8` playlist file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedM3u8 {
    pub name: Option<String>,
    pub entries: Vec<M3u8Entry>,
}

/// Parses a UTF-8 `#EXTM3U` / `.m3u8` file, extracting `#PLAYLIST`, `#EXTINF`, and paths in order.
pub fn parse_m3u8(text: &str) -> ParsedM3u8 {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = ParsedM3u8::default();
    let mut pending: Option<(u32, String, String)> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
            let name = rest.trim();
            if !name.is_empty() {
                out.name = Some(name.to_owned());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (meta, display) = rest.split_once(',').unwrap_or((rest, ""));
            let secs_token = meta.split_whitespace().next().unwrap_or("");
            let duration_ms = secs_token
                .parse::<f64>()
                .ok()
                .filter(|s| s.is_finite() && *s > 0.0)
                .map(|s| (s * 1000.0).round() as u32)
                .unwrap_or(0);
            let display = display.trim();
            let (artist, title) = match display.split_once(" - ") {
                Some((a, t)) if !a.trim().is_empty() && !t.trim().is_empty() => (a.trim().to_owned(), t.trim().to_owned()),
                _ => (String::new(), display.to_owned()),
            };
            pending = Some((duration_ms, artist, title));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (duration_ms, artist, title) = pending.take().unwrap_or_default();
        out.entries.push(M3u8Entry { path: line.to_owned(), duration_ms, artist, title });
    }
    out
}

/// Serializes a `Manifest` to pretty UTF-8 JSON.
pub fn render_manifest(manifest: &Manifest) -> Result<String, String> {
    serde_json::to_string_pretty(manifest).map_err(|e| format!("Could not write playlist manifest: {e}"))
}

/// Parses a `noobify-playlist.json` manifest string.
pub fn parse_manifest(text: &str) -> Result<Manifest, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let m: Manifest = serde_json::from_str(text).map_err(|e| format!("Could not read playlist manifest: {e}"))?;
    if m.version == 0 {
        return Err("Invalid playlist manifest version".to_owned());
    }
    Ok(m)
}

// ---- Safe path resolution & playlist drop detection / import

/// Resolves a relative file reference safely inside `base_dir`, rejecting absolute paths,
/// Windows drive prefixes, Alternate Data Streams (`:`), UNC paths, URLs, `..` traversal,
/// and symlinks escaping `base_dir`.
pub fn resolve_safe_relative(base_dir: &Path, raw: &str) -> Option<PathBuf> {
    let raw = raw.trim();
    // Reject empty strings, NUL bytes, colons (drive prefixes, URLs, Windows ADS), and
    // leading path separators (absolute Unix/Windows paths & UNC paths).
    if raw.is_empty() || raw.contains('\0') || raw.contains(':') || raw.starts_with('/') || raw.starts_with('\\') {
        return None;
    }
    let mut rel = PathBuf::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        rel.push(seg);
    }
    if rel.as_os_str().is_empty() {
        return None;
    }
    let candidate = base_dir.join(&rel);
    if !candidate.is_file() {
        return None;
    }
    // Canonical containment check defends against symlinks / junctions escaping `base_dir`.
    let canon_base = std::fs::canonicalize(base_dir).ok()?;
    let canon_file = std::fs::canonicalize(&candidate).ok()?;
    if !canon_file.starts_with(&canon_base) {
        return None;
    }
    Some(candidate)
}

/// Whether `path` has an audio extension accepted when importing a playlist folder / M3U8 / manifest.
pub fn is_importable_audio(path: &Path) -> bool {
    crate::local::takes(path)
        || path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| EXTRA_AUDIO_EXTS.contains(&x.to_ascii_lowercase().as_str()))
}

fn is_manifest_file(path: &Path) -> bool {
    path.is_file() && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(MANIFEST_FILE))
}

fn is_m3u8_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.eq_ignore_ascii_case("m3u8") || x.eq_ignore_ascii_case("m3u"))
}

fn find_m3u8_in_dir(dir: &Path) -> Option<PathBuf> {
    let default = dir.join(M3U8_FILE);
    if default.is_file() {
        return Some(default);
    }
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_m3u8_file(p))
        .collect();
    found.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    found.into_iter().next()
}

/// Whether a dropped path should be imported as a portable playlist rather than a plain
/// watched music folder or individual audio file.
///
/// Matches:
/// - Exported playlist folders containing `noobify-playlist.json` (plain folders that
///   only contain `.m3u8` files stay handled as watched music folders)
/// - Directly dropped `noobify-playlist.json` files
/// - Directly dropped `.m3u8` / `.m3u` playlist files
pub fn is_playlist_drop(path: &Path) -> bool {
    if is_manifest_file(path) || is_m3u8_file(path) {
        return true;
    }
    if path.is_dir() {
        return path.join(MANIFEST_FILE).is_file();
    }
    false
}

/// Imports a dropped playlist path: a folder, a `noobify-playlist.json`, or a `.m3u8` file.
pub fn import_path(path: &Path) -> Result<ImportedPlaylist, String> {
    if path.is_dir() {
        import_folder(path)
    } else if is_manifest_file(path) {
        import_manifest(path)
    } else if is_m3u8_file(path) {
        import_m3u8(path)
    } else {
        Err("Not a playlist folder, M3U8, or noobify-playlist.json".to_owned())
    }
}

/// Imports a playlist folder: tries `noobify-playlist.json` first, falling back to
/// `playlist.m3u8` (or any `.m3u8` in the folder), falling back to sorted audio files.
pub fn import_folder(dir: &Path) -> Result<ImportedPlaylist, String> {
    if !dir.is_dir() {
        return Err("Dropped folder does not exist".to_owned());
    }
    let manifest = dir.join(MANIFEST_FILE);
    if manifest.is_file() {
        if let Ok(imported) = import_manifest(&manifest) {
            return Ok(imported);
        }
    }
    if let Some(m3u8) = find_m3u8_in_dir(dir) {
        return import_m3u8(&m3u8);
    }
    let name = dir.file_name().map(|n| n.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Imported playlist".to_owned());
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("Could not open folder: {e}"))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_importable_audio(p))
        .collect();
    files.sort_by(|a, b| {
        let an = a.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bn = b.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        an.cmp(&bn).then_with(|| a.file_name().cmp(&b.file_name()))
    });
    let mut tracks = Vec::new();
    for file in files {
        if let Some(t) = crate::local::import_with_meta(&file, None, None, None, None) {
            tracks.push(t);
        }
    }
    Ok(ImportedPlaylist { name, tracks, missing: 0 })
}

/// Imports a `playlist.m3u8` file, resolving local audio files safely in exact M3U8 order.
pub fn import_m3u8(path: &Path) -> Result<ImportedPlaylist, String> {
    let base_dir = path.parent().ok_or_else(|| "Invalid M3U8 path".to_owned())?;
    let text = std::fs::read_to_string(path).map_err(|e| format!("Could not read M3U8 file: {e}"))?;
    let parsed = parse_m3u8(&text);
    let fallback_name = {
        let stem = path.file_stem().map(|s| s.to_string_lossy().trim().to_owned()).unwrap_or_default();
        if stem.is_empty() || stem.eq_ignore_ascii_case("playlist") {
            base_dir.file_name().map(|n| n.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Imported playlist".to_owned())
        } else {
            stem
        }
    };
    let name = parsed.name.unwrap_or(fallback_name);
    let mut tracks = Vec::new();
    let mut missing = 0usize;
    for entry in parsed.entries {
        // A file that isn't here, named as "Artist - Title" (an `.m3u` from another PC
        // or another app): kept by its name, as an imported song is (see `resolve`).
        let here = resolve_safe_relative(base_dir, &entry.path).filter(|p| is_importable_audio(p));
        let Some(resolved) = here else {
            match by_name(&entry) {
                Some(t) => tracks.push(t),
                None => missing += 1,
            }
            continue;
        };
        let title = (!entry.title.is_empty()).then_some(entry.title.as_str());
        let artist = (!entry.artist.is_empty()).then_some(entry.artist.as_str());
        let dur = (entry.duration_ms > 0).then_some(entry.duration_ms);
        match crate::local::import_with_meta(&resolved, title, artist, None, dur) {
            Some(t) => tracks.push(t),
            None => missing += 1,
        }
    }
    Ok(ImportedPlaylist { name, tracks, missing })
}

/// The song an `#EXTINF:<secs>,Artist - Title` line names, for an entry whose file isn't
/// on this PC: `None` without both an artist and a title.
pub fn by_name(entry: &M3u8Entry) -> Option<Track> {
    let (artist, title) = (crate::along::clean(entry.artist.trim(), 300), crate::along::clean(entry.title.trim(), 300));
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    Some(crate::resolve::track_for(&crate::resolve::ImpSong { name: title, artist, dur_ms: entry.duration_ms, ..Default::default() }))
}

/// The largest manifest read: some ten times one of ten thousand songs.
const MANIFEST_MOST: u64 = 32 << 20;

/// Imports a `noobify-playlist.json` manifest, restoring playlist name, exact track order,
/// and metadata. Existing exported files are linked via `local:` URIs; tracks whose files
/// are missing fall back to their original playable non-local URI if available, or are
/// counted as missing.
pub fn import_manifest(path: &Path) -> Result<ImportedPlaylist, String> {
    let base_dir = path.parent().ok_or_else(|| "Invalid manifest path".to_owned())?;
    let text = std::fs::File::open(path).and_then(|f| crate::decode::at_most(f, MANIFEST_MOST)).map_err(|e| format!("Could not read playlist manifest: {e}"))?;
    let mut manifest = parse_manifest(&String::from_utf8_lossy(&text))?;
    manifest.tracks.sort_by_key(|t| t.index);
    let fallback_name = base_dir.file_name().map(|n| n.to_string_lossy().trim().to_owned()).filter(|s| !s.is_empty()).unwrap_or_else(|| "Imported playlist".to_owned());
    let name = if manifest.name.trim().is_empty() { fallback_name } else { manifest.name.trim().to_owned() };
    let mut tracks = Vec::new();
    let mut missing = 0usize;
    for item in manifest.tracks {
        if let Some(resolved) = resolve_safe_relative(base_dir, &item.filename).filter(|p| is_importable_audio(p)) {
            let title = (!item.name.is_empty()).then_some(item.name.as_str());
            let artist = (!item.artists.is_empty()).then_some(item.artists.as_str());
            let album = (!item.album.is_empty()).then_some(item.album.as_str());
            let dur = (item.duration_ms > 0).then_some(item.duration_ms);
            if let Some(t) = crate::local::import_with_meta(&resolved, title, artist, album, dur) {
                tracks.push(t);
                continue;
            }
        }
        // Graceful fallback when the exported file is missing: restore non-local streamable
        // metadata if the manifest carried a valid URI and title. (The file may be anyone's:
        // its uri is a song's whole and exact, or it is none.)
        // A song known by its words alone (a file in a Spotify playlist, one matched by
        // name) is found by those again, whatever its uri says.
        let by_words = (item.uri.starts_with("spotify:local:") || item.uri.starts_with("named:")) && !item.artists.is_empty();
        let known = matches!(crate::link::SongId::of(&item.uri), Some(id) if !matches!(id, crate::link::SongId::Private(_)));
        if by_words && !item.name.is_empty() {
            tracks.push(crate::resolve::track_for(&crate::resolve::ImpSong { name: item.name, artist: item.artists, album: item.album, dur_ms: item.duration_ms, ..Default::default() }));
        } else if known && !item.name.is_empty() {
            let credits = if item.artists.is_empty() { Vec::new() } else { vec![(item.artists.clone(), String::new())] };
            tracks.push(Track {
                uri: item.uri,
                name: item.name,
                artists: item.artists,
                credits,
                album: item.album,
                duration_ms: item.duration_ms,
                ..Default::default()
            });
        } else {
            missing += 1;
        }
    }
    Ok(ImportedPlaylist { name, tracks, missing })
}

// ---- Track export pipeline

enum TranscodeErr {
    FfmpegMissing,
    Cancelled,
    Failed(String),
}

/// Runs ffmpeg to transcode `src` to `dest` (`Format::Mp3` or `Format::Wav`) via a `.part`
/// file, polling `cancel` so cancellation kills ffmpeg promptly and leaves no partial file.
fn transcode_with_ffmpeg(
    src: &Path,
    dest: &Path,
    format: Format,
    track: &Track,
    index_1based: usize,
    total: usize,
    cancel: &AtomicBool,
) -> Result<(), TranscodeErr> {
    let (artist, title) = display_artist_title(track);
    let part = part_path(dest);
    let _ = std::fs::remove_file(&part);
    let mut cmd = crate::youtube::tool("ffmpeg");
    cmd.args(["-loglevel", "error", "-y", "-i"])
        .arg(src)
        .args(["-vn", "-map_metadata", "-1", "-metadata", &format!("title={title}"), "-metadata", &format!("artist={artist}")]);
    if !track.album.trim().is_empty() {
        cmd.args(["-metadata", &format!("album={}", track.album.trim())]);
    }
    cmd.args(["-metadata", &format!("track={index_1based}/{total}")]);
    match format {
        Format::Mp3 => cmd.args(["-c:a", "libmp3lame", "-b:a", "320k", "-f", "mp3"]),
        Format::Wav => cmd.args(["-c:a", "pcm_s24le", "-f", "wav"]),
        Format::Original => return Err(TranscodeErr::Failed("Original format does not transcode".to_owned())),
    };
    let mut child = match cmd.arg(&part).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(TranscodeErr::FfmpegMissing),
        Err(e) => return Err(TranscodeErr::Failed(format!("Could not start ffmpeg: {e}"))),
    };
    let stderr_handle = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            String::from_utf8_lossy(&crate::procs::read_most(&mut pipe, 256 << 10)).into_owned()
        })
    });
    let join_stderr = |handle: Option<std::thread::JoinHandle<String>>| handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            crate::procs::kill(&mut child);
            let _ = join_stderr(stderr_handle);
            let _ = std::fs::remove_file(&part);
            return Err(TranscodeErr::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(e) => {
                crate::procs::kill(&mut child);
                let _ = join_stderr(stderr_handle);
                let _ = std::fs::remove_file(&part);
                return Err(TranscodeErr::Failed(format!("ffmpeg failed: {e}")));
            }
        }
    };
    let stderr = join_stderr(stderr_handle);
    if !status.success() || !is_non_empty_file(&part) {
        let _ = std::fs::remove_file(&part);
        let msg = stderr.lines().last().unwrap_or("ffmpeg exited with an error").trim().to_owned();
        return Err(TranscodeErr::Failed(msg));
    }
    // (Listed as the app's before it has a music file's name, see `origin`.)
    if let Err(e) = crate::origin::note_file(&part) {
        let _ = std::fs::remove_file(&part);
        return Err(TranscodeErr::Failed(format!("Could not save converted file: {e}")));
    }
    if let Err(e) = replace_file(&part, dest) {
        let _ = std::fs::remove_file(&part);
        return Err(TranscodeErr::Failed(format!("Could not save converted file: {e}")));
    }
    Ok(())
}

/// Fetches a non-local track into the song bank via `youtube::source_for(track, true)`,
/// paced through `steady.rs` (`download_turn` / `download_begun`), respecting offline mode,
/// YouTube refusal, and cancellation.
fn fetch_bank_audio(
    track: &Track,
    cancel: &AtomicBool,
    on_status: &mut dyn FnMut(String),
) -> Result<PathBuf, Result<String, ()>> {
    // `Err(Err(()))` signals cancellation; `Err(Ok(reason))` signals per-track failure.
    if cancel.load(Ordering::Relaxed) {
        return Err(Err(()));
    }
    if let Some(existing) = crate::youtube::banked_file(track).filter(|p| is_non_empty_file(p)) {
        return Ok(existing);
    }
    let Some(source) = crate::youtube::source_for(track, true) else {
        return Err(Ok("No audio source available".to_owned()));
    };
    if !crate::net::may(crate::net::Turn::Downloads) {
        return Err(Ok(if crate::net::working_offline() { "Working offline" } else { "No internet connection" }.to_owned()));
    }
    let from_yt = crate::youtube::from_youtube(&source);
    if from_yt && crate::youtube::refused() {
        return Err(Ok(format!("YouTube is limiting noobify (~{} min left)", crate::youtube::refused_minutes().max(1))));
    }
    if !from_yt && crate::limits::SOUNDCLOUD.limited() {
        return Err(Ok("SoundCloud is limiting noobify".to_owned()));
    }
    // Pace YouTube fetches through steady.rs and downloads::gate's GENTLE threshold —
    // never bypass steady, downloads::gate, or limits::Hourly.
    if from_yt {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Err(()));
            }
            if crate::youtube::refused() {
                return Err(Ok(format!("YouTube is limiting noobify (~{} min left)", crate::youtube::refused_minutes().max(1))));
            }
            let asks = crate::youtube::asks_of(&["page", "audio", "video"], Duration::from_secs(600));
            if matches!(crate::downloads::gate(false, None, true, asks), Some(crate::downloads::Hold::Pacing)) {
                on_status("Taking a short breather so YouTube never minds\u{2026}".to_owned());
                let mut left_ms = 5_000u64;
                while left_ms > 0 {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Err(()));
                    }
                    let step = left_ms.min(250);
                    std::thread::sleep(Duration::from_millis(step));
                    left_ms -= step;
                }
                continue;
            }
            let (wait, capped) = crate::steady::download_turn();
            if wait == 0 {
                break;
            }
            on_status(if capped {
                format!("Pacing YouTube hourly limit (waiting {wait}s)…")
            } else {
                format!("Going easy on YouTube (waiting {wait}s)…")
            });
            let mut left_ms = wait.min(5) * 1000;
            while left_ms > 0 {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Err(()));
                }
                let step = left_ms.min(250);
                std::thread::sleep(Duration::from_millis(step));
                left_ms -= step;
            }
        }
        crate::steady::download_begun();
    }
    on_status("Fetching audio…".to_owned());
    let key = crate::youtube::key_of(&source);
    match crate::youtube::bring_cancellable(source, cancel) {
        crate::youtube::Brought::Here | crate::youtube::Brought::Got => {
            let file = crate::youtube::banked_file(track).unwrap_or_else(|| crate::youtube::bank_dir().join(format!("{key}.audio")));
            if is_non_empty_file(&file) {
                Ok(file)
            } else {
                Err(Ok("Downloaded audio file was missing".to_owned()))
            }
        }
        crate::youtube::Brought::Failed(why) => Err(Ok(crate::downloads::plain_reason(&why).to_owned())),
        crate::youtube::Brought::Waiting => Err(Ok("Waiting: YouTube is limiting noobify, or you're offline".to_owned())),
        crate::youtube::Brought::Stopped => {
            if cancel.load(Ordering::Relaxed) {
                Err(Err(()))
            } else {
                Err(Ok("Download stopped".to_owned()))
            }
        }
    }
}

/// Exports `tracks` into `<chosen_dir>/<Sanitized playlist_name>/`.
///
/// Designed to run on a background worker thread; updates `progress` and checks `cancel`
/// between tracks and steps.
pub fn export_playlist(
    playlist_name: &str,
    tracks: &[Track],
    chosen_dir: &Path,
    format: Format,
    cancel: Arc<AtomicBool>,
    on_progress: impl FnMut(Progress),
) -> ExportSummary {
    export_playlist_with(
        playlist_name,
        tracks,
        chosen_dir,
        format,
        cancel,
        on_progress,
        |uri| crate::local::path(uri),
        fetch_bank_audio,
        transcode_with_ffmpeg,
    )
}

/// Exports `tracks` directly into `target_dir` without running `resolve_target_dir`,
/// used by 1-click "Continue export" so even a renamed playlist resumes in-place.
pub fn export_playlist_to_dir(
    playlist_name: &str,
    tracks: &[Track],
    target_dir: &Path,
    format: Format,
    cancel: Arc<AtomicBool>,
    on_progress: impl FnMut(Progress),
) -> ExportSummary {
    export_playlist_inner(
        playlist_name,
        tracks,
        target_dir,
        true,
        format,
        cancel,
        on_progress,
        |uri| crate::local::path(uri),
        fetch_bank_audio,
        transcode_with_ffmpeg,
    )
}

/// Internal testable export pipeline with injectable local-path, bank-fetch, and transcode
/// steps so unit tests can exercise real file copying, resumable skip, manifests, and
/// cancellation with zero live network or external processes.
#[allow(clippy::too_many_arguments)]
fn export_playlist_with(
    playlist_name: &str,
    tracks: &[Track],
    chosen_dir: &Path,
    format: Format,
    cancel: Arc<AtomicBool>,
    on_progress: impl FnMut(Progress),
    resolve_local: impl Fn(&str) -> Option<PathBuf>,
    fetch_remote: impl FnMut(&Track, &AtomicBool, &mut dyn FnMut(String)) -> Result<PathBuf, Result<String, ()>>,
    transcode: impl FnMut(&Path, &Path, Format, &Track, usize, usize, &AtomicBool) -> Result<(), TranscodeErr>,
) -> ExportSummary {
    export_playlist_inner(playlist_name, tracks, chosen_dir, false, format, cancel, on_progress, resolve_local, fetch_remote, transcode)
}

#[allow(clippy::too_many_arguments)]
fn export_playlist_inner(
    playlist_name: &str,
    tracks: &[Track],
    chosen_dir: &Path,
    direct_target: bool,
    format: Format,
    cancel: Arc<AtomicBool>,
    mut on_progress: impl FnMut(Progress),
    resolve_local: impl Fn(&str) -> Option<PathBuf>,
    mut fetch_remote: impl FnMut(&Track, &AtomicBool, &mut dyn FnMut(String)) -> Result<PathBuf, Result<String, ()>>,
    mut transcode: impl FnMut(&Path, &Path, Format, &Track, usize, usize, &AtomicBool) -> Result<(), TranscodeErr>,
) -> ExportSummary {
    let target_dir = if direct_target { chosen_dir.to_path_buf() } else { resolve_target_dir(chosen_dir, playlist_name) };
    let mut summary = ExportSummary {
        playlist_name: playlist_name.to_owned(),
        target_dir: target_dir.clone(),
        exported: 0,
        skipped: 0,
        failed: Vec::new(),
        cancelled: false,
        ffmpeg_missing: false,
    };
    if let Err(e) = std::fs::create_dir_all(&target_dir) {
        summary.failed.push((playlist_name.to_owned(), format!("Could not create export folder: {e}")));
        return summary;
    }
    // The folder says it is an export before any song is in it (an empty manifest, the
    // real one written over it at the end): a music folder looking in meanwhile, or
    // after a crash, knows its songs for the app's (see `lan_index::exported`).
    let manifest_dest = target_dir.join(MANIFEST_FILE);
    let placeholder = !manifest_dest.exists() && !target_dir.join(M3U8_FILE).exists() && {
        let empty = Manifest { version: MANIFEST_VERSION, name: playlist_name.to_owned(), exported_at: crate::now_secs(), format, tracks: Vec::new() };
        render_manifest(&empty).is_ok_and(|json| write_atomic(&manifest_dest, json.as_bytes()).is_ok())
    };

    let total = tracks.len();
    let mut manifest_tracks: Vec<ManifestTrack> = Vec::with_capacity(total);

    for (idx, track) in tracks.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }
        let index_1based = idx + 1;
        let label = display_label(track);
        let emit = |on_p: &mut dyn FnMut(Progress), status: String, s: &ExportSummary| {
            on_p(Progress {
                current: index_1based,
                total,
                track_label: label.clone(),
                status,
                exported: s.exported,
                skipped: s.skipped,
                failed: s.failed.len(),
            });
        };

        let mut push_manifest = |filename: String| {
            let (artist, title) = display_artist_title(track);
            manifest_tracks.push(ManifestTrack {
                index: index_1based,
                filename,
                uri: track.uri.clone(),
                name: if title.is_empty() { track.name.clone() } else { title },
                artists: if artist.is_empty() { track.artists.clone() } else { artist },
                album: track.album.clone(),
                duration_ms: track.duration_ms,
                source: source_kind(&track.uri).to_owned(),
            });
        };

        // 1. Local track: copy directly in original format — zero re-encoding, zero uploads.
        if crate::local::is_local(&track.uri) {
            emit(&mut on_progress, "Copying local file…".to_owned(), &summary);
            if cancel.load(Ordering::Relaxed) {
                summary.cancelled = true;
                break;
            }
            let Some(src_path) = resolve_local(&track.uri).filter(|p| p.is_file()) else {
                summary.failed.push((label, "Local file is missing".to_owned()));
                continue;
            };
            let ext = src_path.extension().and_then(|x| x.to_str()).unwrap_or("audio");
            let filename = track_filename(index_1based, total, track, ext);
            let dest = target_dir.join(&filename);
            if is_non_empty_file(&dest) {
                summary.skipped += 1;
                if summary.skipped == 1 || summary.skipped % 10 == 0 || index_1based == total {
                    emit(&mut on_progress, "Already exported".to_owned(), &summary);
                }
                push_manifest(filename);
                continue;
            }
            match copy_atomic(&src_path, &dest) {
                Ok(()) => {
                    summary.exported += 1;
                    push_manifest(filename);
                }
                Err(e) => summary.failed.push((label, format!("Copy failed: {e}"))),
            }
            continue;
        }

        if track.unloaded() {
            summary.failed.push((label, "The song's details haven't loaded".to_owned()));
            continue;
        }

        // 2. Resumable skip check before fetching/transcoding.
        let stem = track_stem(index_1based, total, track);
        match format {
            Format::Mp3 => {
                let filename = track_filename(index_1based, total, track, "mp3");
                if is_non_empty_file(&target_dir.join(&filename)) {
                    note_kept(&target_dir.join(&filename));
                    summary.skipped += 1;
                    if summary.skipped == 1 || summary.skipped % 10 == 0 || index_1based == total {
                        emit(&mut on_progress, "Already exported".to_owned(), &summary);
                    }
                    push_manifest(filename);
                    continue;
                }
            }
            Format::Wav => {
                let filename = track_filename(index_1based, total, track, "wav");
                if is_non_empty_file(&target_dir.join(&filename)) {
                    note_kept(&target_dir.join(&filename));
                    summary.skipped += 1;
                    if summary.skipped == 1 || summary.skipped % 10 == 0 || index_1based == total {
                        emit(&mut on_progress, "Already exported".to_owned(), &summary);
                    }
                    push_manifest(filename);
                    continue;
                }
            }
            Format::Original => {
                if let Some(existing) = find_existing_original(&target_dir, &stem) {
                    note_kept(&target_dir.join(&existing));
                    summary.skipped += 1;
                    if summary.skipped == 1 || summary.skipped % 10 == 0 || index_1based == total {
                        emit(&mut on_progress, "Already exported".to_owned(), &summary);
                    }
                    push_manifest(existing);
                    continue;
                }
            }
        }

        // 3. Resolve/fetch banked audio.
        emit(&mut on_progress, "Preparing audio…".to_owned(), &summary);
        let mut status_cb = |st: String| {
            on_progress(Progress {
                current: index_1based,
                total,
                track_label: label.clone(),
                status: st,
                exported: summary.exported,
                skipped: summary.skipped,
                failed: summary.failed.len(),
            });
        };
        let cached = match fetch_remote(track, &cancel, &mut status_cb) {
            Ok(p) => p,
            Err(Err(())) => {
                summary.cancelled = true;
                break;
            }
            Err(Ok(why)) => {
                summary.failed.push((label, why));
                continue;
            }
        };

        if cancel.load(Ordering::Relaxed) {
            summary.cancelled = true;
            break;
        }

        // 4. Write target file (original stream copy or ffmpeg transcode).
        match format {
            Format::Original => {
                emit(&mut on_progress, "Copying audio…".to_owned(), &summary);
                let ext = detect_audio_ext(&cached);
                let filename = track_filename(index_1based, total, track, ext);
                let dest = target_dir.join(&filename);
                if is_non_empty_file(&dest) {
                    summary.skipped += 1;
                    push_manifest(filename);
                } else if let Err(e) = crate::origin::note_file(&cached) {
                    // (Never a fetched song where a music folder could take it for the
                    // listener's own, unlisted.)
                    summary.failed.push((label, format!("Copy failed: {e}")));
                } else {
                    match copy_atomic(&cached, &dest) {
                        Ok(()) => {
                            summary.exported += 1;
                            push_manifest(filename);
                        }
                        Err(e) => summary.failed.push((label, format!("Copy failed: {e}"))),
                    }
                }
            }
            Format::Mp3 | Format::Wav => {
                emit(&mut on_progress, format!("Converting to {}…", format.label()), &summary);
                let ext = if format == Format::Mp3 { "mp3" } else { "wav" };
                let filename = track_filename(index_1based, total, track, ext);
                let dest = target_dir.join(&filename);
                match transcode(&cached, &dest, format, track, index_1based, total, &cancel) {
                    Ok(()) => {
                        summary.exported += 1;
                        push_manifest(filename);
                    }
                    Err(TranscodeErr::FfmpegMissing) => {
                        summary.ffmpeg_missing = true;
                        summary.failed.push((label, concat!("ffmpeg was not found on ", crate::os::this_pc!()).to_owned()));
                        break;
                    }
                    Err(TranscodeErr::Cancelled) => {
                        summary.cancelled = true;
                        break;
                    }
                    Err(TranscodeErr::Failed(why)) => {
                        summary.failed.push((label, why));
                    }
                }
            }
        }
    }

    // 5. Write manifests (`playlist.m3u8` and `noobify-playlist.json`) for completed files.
    // On cancel, never overwrite existing manifests so a cancelled re-export cannot shrink
    // or destroy a previously complete export.
    if manifest_tracks.is_empty() && placeholder {
        let _ = std::fs::remove_file(&manifest_dest);
    }
    if !manifest_tracks.is_empty() {
        let m3u8_dest = target_dir.join(M3U8_FILE);
        if !(summary.cancelled && m3u8_dest.exists()) {
            let m3u8 = render_m3u8(playlist_name, &manifest_tracks);
            if let Err(e) = write_atomic(&m3u8_dest, m3u8.as_bytes()) {
                summary.failed.push((M3U8_FILE.to_owned(), format!("Could not write {M3U8_FILE}: {e}")));
            }
        }
        if !(summary.cancelled && manifest_dest.exists() && !placeholder) {
            let manifest = Manifest {
                version: MANIFEST_VERSION,
                name: playlist_name.to_owned(),
                exported_at: crate::now_secs(),
                format,
                tracks: manifest_tracks,
            };
            match render_manifest(&manifest).and_then(|json| write_atomic(&manifest_dest, json.as_bytes()).map_err(|e| e.to_string())) {
                Ok(()) => {}
                Err(e) => summary.failed.push((MANIFEST_FILE.to_owned(), e)),
            }
        }
    }

    summary
}

/// Safely opens an exported folder in the OS file manager without spawning a console popup.
pub fn open_folder(dir: &Path) {
    let _ = crate::procs::open(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn one_folder_picked_in_settings_is_where_every_export_goes() {
        let mut cfg = crate::config::Config { export_dir: Some(r"C:\Exports".into()), download_dir: r"C:\Old".into(), ..Default::default() };
        assert_eq!(export_dir_of(&cfg), PathBuf::from(r"C:\Exports"));
        cfg.export_to(std::path::Path::new(r"D:\Music"));
        assert_eq!(cfg.export_dir, None, "a playlist export's own folder from before no longer wins");
        assert_eq!(export_dir_of(&cfg), PathBuf::from(r"D:\Music"));
        assert_eq!(crate::youtube::exports_of(&cfg), PathBuf::from(r"D:\Music"));
        // A song saved somewhere else by hand doesn't take Settings' place...
        cfg.seed_exports(std::path::Path::new(r"C:\Elsewhere"));
        assert_eq!(cfg.download_dir, r"D:\Music");
        // ...but gives one when none was picked.
        let mut fresh = crate::config::Config::default();
        fresh.seed_exports(std::path::Path::new(r"E:\Songs"));
        assert_eq!(fresh.download_dir, r"E:\Songs");
    }
    use std::sync::atomic::AtomicUsize;

    fn temp_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nb-export-test-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Minimal valid 8-bit mono WAV bytes with distinct payload so content hashes differ.
    fn tiny_wav(seed: u8) -> Vec<u8> {
        let mut wav = Vec::new();
        let data: Vec<u8> = (0..1600u32).map(|i| seed.wrapping_add((i % 251) as u8)).collect();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        wav
    }

    #[test]
    fn windows_filename_and_folder_sanitization() {
        // Illegal Windows characters and control chars.
        let s = sanitize_folder_name("A<b>C:D\"E/F\\G|H?I*J\x07");
        for bad in ['<', '>', ':', '"', '/', '\\', '|', '?', '*', '\x07'] {
            assert!(!s.contains(bad), "still contains {bad:?}: {s}");
        }
        // Reserved Windows device names (bare, lowercase, COM0/LPT0, CONIN$/CONOUT$, superscripts, and with extensions).
        for reserved in [
            "CON", "con", "PRN", "AUX", "NUL", "CONIN$", "conout$", "COM0", "COM1", "com9",
            "LPT0", "LPT1", "lpt9", "COM\u{00B9}", "COM\u{00B2}", "COM\u{00B3}",
            "LPT\u{00B9}", "LPT\u{00B2}", "LPT\u{00B3}", "CON.txt", "nul.mp3", "COM\u{00B3}.mp3",
        ] {
            let out = sanitize_folder_name(reserved);
            let stem = out.split('.').next().unwrap_or(&out);
            assert!(!is_windows_reserved(stem), "{reserved} -> {out}");
        }
        // Trailing dots and spaces stripped.
        assert_eq!(sanitize_folder_name("  My Playlist...  . "), "My Playlist");
        // Path traversal neutralized.
        let trav = sanitize_folder_name("../../etc/passwd");
        assert!(!trav.contains("..") && !trav.contains('/') && !trav.contains('\\'), "{trav}");
        assert_eq!(sanitize_folder_name(".."), "Playlist");
        assert_eq!(sanitize_folder_name("   ...   "), "Playlist");
        // Long names capped without breaking UTF-8, and trailing dots after cap removed.
        let long = format!("{}{}", "é".repeat(150), "...");
        let capped = sanitize_folder_name(&long);
        assert!(capped.chars().count() <= MAX_FOLDER_CHARS);
        assert!(!capped.ends_with('.') && !capped.ends_with(' '));
    }

    #[test]
    fn numbered_filename_formatting_and_extension_preservation() {
        let track = Track { uri: "spotify:track:abc".into(), name: "Night: Drive?".into(), artists: "A/B".into(), duration_ms: 210_000, ..Default::default() };
        // < 100 tracks -> 2-digit zero padding.
        let name2 = track_filename(3, 12, &track, "mp3");
        assert!(name2.starts_with("03 - "), "{name2}");
        assert!(name2.ends_with(".mp3"), "{name2}");
        assert!(!name2.contains(':') && !name2.contains('/') && !name2.contains('?'), "{name2}");
        // >= 100 tracks -> 3-digit zero padding.
        let name3 = track_filename(7, 125, &track, "wav");
        assert!(name3.starts_with("007 - "), "{name3}");
        assert!(name3.ends_with(".wav"), "{name3}");
        // Local original extension preserved (e.g. FLAC).
        let local = Track { uri: "local:0123456789abcdef".into(), name: "Track".into(), artists: "Artist".into(), ..Default::default() };
        assert_eq!(track_filename(1, 5, &local, "FLAC"), "01 - Artist - Track.flac");
    }

    #[test]
    fn resumable_skip_and_zero_byte_overwrite() {
        let dir = temp_dir("resume");
        let src_dir = dir.join("src");
        let out_dir = dir.join("out");
        std::fs::create_dir_all(&src_dir).unwrap();
        let wav1 = tiny_wav(1);
        let wav2 = tiny_wav(2);
        let p1 = src_dir.join("one.wav");
        let p2 = src_dir.join("two.wav");
        std::fs::write(&p1, &wav1).unwrap();
        std::fs::write(&p2, &wav2).unwrap();

        let t1 = Track { uri: "local:0000000000000001".into(), name: "One".into(), artists: "Art".into(), duration_ms: 200_000, ..Default::default() };
        let t2 = Track { uri: "local:0000000000000002".into(), name: "Two".into(), artists: "Art".into(), duration_ms: 180_000, ..Default::default() };
        let mut map = HashMap::new();
        map.insert(t1.uri.clone(), p1.clone());
        map.insert(t2.uri.clone(), p2.clone());

        let target = out_dir.join("Mix");
        std::fs::create_dir_all(&target).unwrap();
        // Pre-populate track 1 with a non-empty sentinel (must be skipped untouched).
        let f1 = target.join(track_filename(1, 2, &t1, "wav"));
        let sentinel = b"already-exported-sentinel";
        std::fs::write(&f1, sentinel).unwrap();
        // Pre-populate track 2 with a 0-byte leftover (must be overwritten!).
        let f2 = target.join(track_filename(2, 2, &t2, "wav"));
        std::fs::write(&f2, b"").unwrap();

        let summary = export_playlist_with(
            "Mix",
            &[t1, t2],
            &out_dir,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!("local tracks must never fetch"),
            |_, _, _, _, _, _, _| unreachable!("local tracks must never transcode"),
        );

        assert!(!summary.cancelled && summary.failed.is_empty(), "{summary:?}");
        assert_eq!(summary.skipped, 1);
        assert_eq!(summary.exported, 1);
        assert_eq!(std::fs::read(&f1).unwrap(), sentinel, "non-empty target should be skipped cleanly");
        assert_eq!(std::fs::read(&f2).unwrap(), wav2, "0-byte leftover should be overwritten");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m3u8_round_trip_and_path_traversal_rejection() {
        let dir = temp_dir("m3u8");
        let pl_dir = dir.join("Café Mix");
        std::fs::create_dir_all(&pl_dir).unwrap();
        let outside = dir.join("secret.wav");
        std::fs::write(&outside, tiny_wav(9)).unwrap();

        let entries = vec![
            ManifestTrack {
                index: 1,
                filename: "01 - Björk - Jóga.wav".into(),
                uri: "local:a".into(),
                name: "Jóga".into(),
                artists: "Björk".into(),
                album: "Homogenic".into(),
                duration_ms: 305_000,
                source: "local".into(),
            },
            ManifestTrack {
                index: 2,
                filename: "02 - 坂本龍一 - Merry Christmas.wav".into(),
                uri: "local:b".into(),
                name: "Merry Christmas".into(),
                artists: "坂本龍一".into(),
                album: String::new(),
                duration_ms: 240_000,
                source: "local".into(),
            },
        ];
        std::fs::write(pl_dir.join(&entries[0].filename), tiny_wav(11)).unwrap();
        std::fs::write(pl_dir.join(&entries[1].filename), tiny_wav(22)).unwrap();

        let rendered = render_m3u8("Café Mix", &entries);
        assert!(rendered.starts_with("#EXTM3U\n"));
        assert!(rendered.contains("#EXTINF:305,Björk - Jóga\n01 - Björk - Jóga.wav\n"));
        let parsed = parse_m3u8(&rendered);
        assert_eq!(parsed.name.as_deref(), Some("Café Mix"));
        assert_eq!(parsed.entries.len(), 2);
        assert_eq!((parsed.entries[0].artist.as_str(), parsed.entries[0].title.as_str(), parsed.entries[0].duration_ms), ("Björk", "Jóga", 305_000));
        assert_eq!(parsed.entries[1].path, "02 - 坂本龍一 - Merry Christmas.wav");

        // Append malicious traversal, ADS, & absolute paths to an M3U8 file and import it.
        let mut with_bad = rendered.clone();
        with_bad.push_str("#EXTINF:10,Evil - Traversal\n../secret.wav\n");
        with_bad.push_str("#EXTINF:10,Evil - WinTrav\n..\\secret.wav\n");
        with_bad.push_str(&format!("#EXTINF:10,Evil - Abs\n{}\n", outside.display()));
        with_bad.push_str("#EXTINF:10,Evil - Url\nhttps://example.com/a.mp3\n");
        with_bad.push_str("#EXTINF:10,Evil - Ads\n01 - Björk - Jóga.wav:hidden\n");
        with_bad.push_str("#EXTINF:10,Evil - AdsData\n01 - Björk - Jóga.wav:$DATA\n");
        let m3u8_path = pl_dir.join(M3U8_FILE);
        std::fs::write(&m3u8_path, with_bad).unwrap();

        let imported = import_m3u8(&m3u8_path).unwrap();
        assert_eq!(imported.name, "Café Mix");
        // All 6 unsafe paths (traversal/absolute/URL/ADS) are rejected as files: each is
        // kept by the name its #EXTINF gives alone, never by its path.
        assert_eq!(imported.tracks.len(), 8);
        assert_eq!(imported.missing, 0);
        for t in &imported.tracks[2..] {
            assert!(crate::resolve::is_named(&t.uri) && t.artists == "Evil" && !crate::local::is_local(&t.uri), "{}", t.uri);
        }
        assert_eq!(imported.tracks[0].name, "Jóga");
        assert_eq!(imported.tracks[0].artists, "Björk");
        assert_eq!(imported.tracks[1].name, "Merry Christmas");
        assert_eq!(imported.tracks[1].artists, "坂本龍一");

        let uris: Vec<String> = imported.tracks.iter().map(|t| t.uri.clone()).collect();
        crate::local::forget(&uris);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manifest_json_round_trip_and_missing_file_fallback() {
        let manifest = Manifest {
            version: MANIFEST_VERSION,
            name: "Late Night".into(),
            exported_at: 1_750_000_000,
            format: Format::Mp3,
            tracks: vec![
                ManifestTrack {
                    index: 1,
                    filename: "01 - Artist A - First.wav".into(),
                    uri: "local:1111111111111111".into(),
                    name: "First".into(),
                    artists: "Artist A".into(),
                    album: "Album One".into(),
                    duration_ms: 195_000,
                    source: "local".into(),
                },
                ManifestTrack {
                    index: 2,
                    filename: "02 - Artist B - Second.mp3".into(),
                    uri: "spotify:track:4P6B85nK5qQPYycpgNq7Jb".into(),
                    name: "Second".into(),
                    artists: "Artist B".into(),
                    album: "Album Two".into(),
                    duration_ms: 242_000,
                    source: "spotify".into(),
                },
                ManifestTrack {
                    index: 3,
                    filename: "03 - Artist C - MissingLocal.wav".into(),
                    uri: "local:3333333333333333".into(),
                    name: "MissingLocal".into(),
                    artists: "Artist C".into(),
                    album: String::new(),
                    duration_ms: 120_000,
                    source: "local".into(),
                },
            ],
        };
        let json = render_manifest(&manifest).unwrap();
        let decoded = parse_manifest(&json).unwrap();
        assert_eq!(decoded, manifest);

        // Write only track 1's file on disk; track 2 falls back to its Spotify URI, track 3 counted missing.
        let dir = temp_dir("manifest");
        std::fs::write(dir.join("01 - Artist A - First.wav"), tiny_wav(33)).unwrap();
        let mpath = dir.join(MANIFEST_FILE);
        std::fs::write(&mpath, &json).unwrap();

        let imported = import_manifest(&mpath).unwrap();
        assert_eq!(imported.name, "Late Night");
        assert_eq!(imported.tracks.len(), 2);
        assert_eq!(imported.missing, 1);
        assert!(crate::local::is_local(&imported.tracks[0].uri));
        assert_eq!((imported.tracks[0].name.as_str(), imported.tracks[0].artists.as_str(), imported.tracks[0].album.as_str(), imported.tracks[0].duration_ms), ("First", "Artist A", "Album One", 195_000));
        assert_eq!(imported.tracks[1].uri, "spotify:track:4P6B85nK5qQPYycpgNq7Jb");
        assert_eq!(imported.tracks[1].name, "Second");

        crate::local::forget(&[imported.tracks[0].uri.clone()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn end_to_end_local_export_and_folder_m3u8_json_import_preserve_order_and_bytes() {
        let dir = temp_dir("e2e");
        let src = dir.join("src");
        let out = dir.join("exported");
        std::fs::create_dir_all(&src).unwrap();

        // Deliberately name sources Z, A, M so alphabetical order != playlist order.
        let specs = [
            ("z_first.wav", "Zebra Song", "Artist One", "Debut", 181_000u32, 41u8),
            ("a_second.wav", "Alpha Song", "Artist Two", "Second LP", 212_000u32, 42u8),
            ("m_third.wav", "Middle Song", "Artist Three", "Third LP", 163_000u32, 43u8),
        ];
        let mut tracks = Vec::new();
        let mut orig_bytes = Vec::new();
        let mut path_map = HashMap::new();
        for (file, title, artist, album, dur, seed) in specs {
            let bytes = tiny_wav(seed);
            let p = src.join(file);
            std::fs::write(&p, &bytes).unwrap();
            let t = crate::local::import_with_meta(&p, Some(title), Some(artist), Some(album), Some(dur)).unwrap();
            path_map.insert(t.uri.clone(), p);
            orig_bytes.push(bytes);
            tracks.push(t);
        }

        let summary = export_playlist_with(
            "Road Trip: 2026",
            &tracks,
            &out,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| path_map.get(uri).cloned(),
            |_, _, _| unreachable!("local-only export must not fetch"),
            |_, _, _, _, _, _, _| unreachable!("local-only export must not transcode"),
        );

        assert!(!summary.cancelled && summary.failed.is_empty(), "{summary:?}");
        assert_eq!((summary.exported, summary.skipped), (3, 0));
        assert!(summary.target_dir.join(M3U8_FILE).is_file());
        assert!(summary.target_dir.join(MANIFEST_FILE).is_file());
        assert!(is_playlist_drop(&summary.target_dir));
        assert!(is_playlist_drop(&summary.target_dir.join(M3U8_FILE)));
        assert!(is_playlist_drop(&summary.target_dir.join(MANIFEST_FILE)));

        // Verify untouched original bytes on disk.
        let manifest = parse_manifest(&std::fs::read_to_string(summary.target_dir.join(MANIFEST_FILE)).unwrap()).unwrap();
        assert_eq!(manifest.tracks.len(), 3);
        for (i, mt) in manifest.tracks.iter().enumerate() {
            assert_eq!(std::fs::read(summary.target_dir.join(&mt.filename)).unwrap(), orig_bytes[i], "track {i} bytes altered");
        }

        // 1. Import whole folder (picks noobify-playlist.json).
        let by_folder = import_folder(&summary.target_dir).unwrap();
        assert_eq!(by_folder.name, "Road Trip: 2026");
        assert_eq!(by_folder.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Zebra Song", "Alpha Song", "Middle Song"]);
        assert_eq!(by_folder.tracks.iter().map(|t| t.album.as_str()).collect::<Vec<_>>(), ["Debut", "Second LP", "Third LP"]);

        // 2. Import M3U8 directly.
        let by_m3u8 = import_m3u8(&summary.target_dir.join(M3U8_FILE)).unwrap();
        assert_eq!(by_m3u8.name, "Road Trip: 2026");
        assert_eq!(by_m3u8.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Zebra Song", "Alpha Song", "Middle Song"]);

        // 3. Remove both manifests -> folder fallback imports sorted numbered audio files in exact order!
        std::fs::remove_file(summary.target_dir.join(MANIFEST_FILE)).unwrap();
        std::fs::remove_file(summary.target_dir.join(M3U8_FILE)).unwrap();
        let by_sorted = import_folder(&summary.target_dir).unwrap();
        assert_eq!(by_sorted.tracks.len(), 3);
        // Same content hashes as the original tracks, in exact 01, 02, 03 order.
        assert_eq!(by_sorted.tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), tracks.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>());

        let uris: Vec<String> = tracks.iter().map(|t| t.uri.clone()).collect();
        crate::local::forget(&uris);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancellation_stops_cleanly_mid_export_without_corrupting_written_files() {
        let dir = temp_dir("cancel");
        let src = dir.join("src");
        let out = dir.join("out");
        std::fs::create_dir_all(&src).unwrap();

        let mut tracks = Vec::new();
        let mut map = HashMap::new();
        let mut expected_bytes = Vec::new();
        for i in 1..=5u8 {
            let bytes = tiny_wav(100 + i);
            let p = src.join(format!("s{i}.wav"));
            std::fs::write(&p, &bytes).unwrap();
            let uri = format!("local:00000000000000c{i}");
            map.insert(uri.clone(), p);
            expected_bytes.push(bytes);
            tracks.push(Track { uri, name: format!("Song {i}"), artists: "Band".into(), duration_ms: 150_000, ..Default::default() });
        }

        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_hook = cancel.clone();
        let summary = export_playlist_with(
            "Cancel Test",
            &tracks,
            &out,
            Format::Original,
            cancel,
            move |p| {
                // Cancel once 2 tracks have been exported and track 3 is about to start.
                if p.exported >= 2 {
                    cancel_hook.store(true, Ordering::Relaxed);
                }
            },
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );

        assert!(summary.cancelled, "expected cancelled summary");
        assert!(summary.exported >= 2 && summary.exported < 5, "exported={}", summary.exported);
        // No leftover .part files and all written files match original bytes exactly.
        for e in std::fs::read_dir(&summary.target_dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            assert!(!name.ends_with(".part"), "leftover .part file: {name}");
        }
        for i in 0..summary.exported {
            let fname = track_filename(i + 1, tracks.len(), &tracks[i], "wav");
            assert_eq!(std::fs::read(summary.target_dir.join(fname)).unwrap(), expected_bytes[i]);
        }

        // Resuming the export finishes the remaining tracks cleanly without re-copying the first ones.
        let resumed = export_playlist_with(
            "Cancel Test",
            &tracks,
            &out,
            Format::Original,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert!(!resumed.cancelled && resumed.failed.is_empty());
        assert_eq!(resumed.skipped, summary.exported);
        assert_eq!(resumed.exported, tracks.len() - summary.exported);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_audio_extension_from_magic_bytes() {
        let dir = temp_dir("magic");
        let check = |name: &str, bytes: &[u8], want: &str| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            assert_eq!(detect_audio_ext(&p), want, "{name}");
        };
        check("a.audio", b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81", "webm");
        check("b.audio", b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00", "m4a");
        check("c.audio", b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x13OpusHead", "opus");
        check("d.audio", b"OggS\x00\x02\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x01\x1evorbis", "ogg");
        check("e.audio", b"fLaC\x00\x00\x00\x22", "flac");
        check("f.audio", &tiny_wav(1), "wav");
        check("g.audio", b"ID3\x04\x00\x00\x00\x00\x00\x00", "mp3");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ffmpeg_missing_surfaces_error_and_original_fallback_succeeds() {
        let dir = temp_dir("ffmpeg-missing");
        let cached = dir.join("sp-abc.audio");
        let webm_bytes = b"\x1A\x45\xDF\xA3\x9F\x42\x86\x81cached-opus-stream";
        std::fs::write(&cached, webm_bytes).unwrap();
        let out = dir.join("out");
        let track = Track {
            uri: "spotify:track:4P6B85nK5qQPYycpgNq7Jb".into(),
            name: "Stream Song".into(),
            artists: "Stream Artist".into(),
            duration_ms: 205_000,
            ..Default::default()
        };

        let missing = export_playlist_with(
            "Fallback List",
            std::slice::from_ref(&track),
            &out,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |_| None,
            |_, _, _| Ok(cached.clone()),
            |_, _, _, _, _, _, _| Err(TranscodeErr::FfmpegMissing),
        );
        assert!(missing.ffmpeg_missing);
        assert!(missing.toast_message().contains("ffmpeg") && missing.toast_message().contains("Original audio"));

        // Falling back to Original copies the cached stream as .webm without invoking transcode.
        let orig = export_playlist_with(
            "Fallback List",
            std::slice::from_ref(&track),
            &out,
            Format::Original,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |_| None,
            |_, _, _| Ok(cached.clone()),
            |_, _, _, _, _, _, _| unreachable!("Original format must not invoke ffmpeg"),
        );
        assert!(!orig.ffmpeg_missing && orig.failed.is_empty() && orig.exported == 1);
        let exported_file = orig.target_dir.join("01 - Stream Artist - Stream Song.webm");
        assert_eq!(std::fs::read(&exported_file).unwrap(), webm_bytes);

        // Re-running Original skips the existing .webm without even calling fetch_remote,
        // and lists it as the app's (one exported before the list was kept, say).
        let _noting = crate::origin::noting_for_test();
        crate::origin::filled_for_test();
        let resumed = export_playlist_with(
            "Fallback List",
            std::slice::from_ref(&track),
            &out,
            Format::Original,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |_| None,
            |_, _, _| unreachable!("existing Original file must be skipped before fetching"),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert_eq!((resumed.exported, resumed.skipped), (0, 1));
        assert!(resumed.failed.is_empty());
        assert!(crate::origin::listed(&crate::origin::ids_of(&exported_file).unwrap()));
        crate::origin::reset_for_test();

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelled_reexport_preserves_existing_manifests() {
        let dir = temp_dir("cancel-reexport");
        let src = dir.join("src");
        let out = dir.join("out");
        std::fs::create_dir_all(&src).unwrap();

        let mut tracks = Vec::new();
        let mut map = HashMap::new();
        for i in 1..=3u8 {
            let p = src.join(format!("t{i}.wav"));
            std::fs::write(&p, tiny_wav(60 + i)).unwrap();
            let uri = format!("local:00000000000000d{i}");
            map.insert(uri.clone(), p);
            tracks.push(Track { uri, name: format!("Track {i}"), artists: "Artist".into(), duration_ms: 180_000, ..Default::default() });
        }

        // First export completes all 3 tracks and writes 3-track manifests.
        let first = export_playlist_with(
            "Complete Mix",
            &tracks,
            &out,
            Format::Original,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert!(!first.cancelled && first.exported == 3 && first.failed.is_empty());
        let orig_m3u8 = std::fs::read_to_string(first.target_dir.join(M3U8_FILE)).unwrap();
        let orig_json = std::fs::read_to_string(first.target_dir.join(MANIFEST_FILE)).unwrap();
        assert_eq!(parse_m3u8(&orig_m3u8).entries.len(), 3);
        assert_eq!(parse_manifest(&orig_json).unwrap().tracks.len(), 3);

        // Re-export into the same folder, cancelling after track 1.
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_hook = cancel.clone();
        let second = export_playlist_with(
            "Complete Mix",
            &tracks,
            &out,
            Format::Original,
            cancel,
            move |p| {
                if p.skipped >= 1 {
                    cancel_hook.store(true, Ordering::Relaxed);
                }
            },
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert!(second.cancelled, "re-export should have cancelled mid-way");
        assert_eq!(
            std::fs::read_to_string(first.target_dir.join(M3U8_FILE)).unwrap(),
            orig_m3u8,
            "existing 3-track playlist.m3u8 must remain intact on cancelled re-export"
        );
        assert_eq!(
            std::fs::read_to_string(first.target_dir.join(MANIFEST_FILE)).unwrap(),
            orig_json,
            "existing 3-track noobify-playlist.json must remain intact on cancelled re-export"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folder_drop_only_matches_exported_manifest_folders() {
        let dir = temp_dir("drop-narrow");
        let ripped_album = dir.join("Ripped Album");
        let exported_pl = dir.join("Exported Playlist");
        std::fs::create_dir_all(&ripped_album).unwrap();
        std::fs::create_dir_all(&exported_pl).unwrap();

        // A ripped album folder with an .m3u8 must NOT hijack watched music folder drops.
        let album_m3u8 = ripped_album.join("album.m3u8");
        std::fs::write(ripped_album.join("01.wav"), tiny_wav(1)).unwrap();
        std::fs::write(&album_m3u8, "#EXTM3U\n01.wav\n").unwrap();
        assert!(!is_playlist_drop(&ripped_album), "folder with only .m3u8 must stay a watched music folder");
        // Dropping the .m3u8 file directly STILL counts as a playlist import.
        assert!(is_playlist_drop(&album_m3u8));

        // An exported playlist folder with noobify-playlist.json DOES match as a playlist drop.
        let manifest_path = exported_pl.join(MANIFEST_FILE);
        std::fs::write(&manifest_path, r#"{"version":1,"name":"X","exported_at":1,"format":"mp3","tracks":[]}"#).unwrap();
        assert!(is_playlist_drop(&exported_pl));
        assert!(is_playlist_drop(&manifest_path));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An `.m3u` from another PC or app, its files not here: each entry is kept by the
    /// "Artist - Title" its #EXTINF line gives (and its length), in order, never dropped;
    /// one with no artist to find it by is counted missing.
    #[test]
    fn an_m3u_of_files_not_here_keeps_its_songs_by_name() {
        let dir = temp_dir("by-name");
        let m3u = dir.join("Road Trip.m3u8");
        std::fs::write(&m3u, "#EXTM3U\n#EXTINF:320,Daft Punk - One More Time\nD:\\Music\\one more time.mp3\n#EXTINF:258,Oasis - Wonderwall\n/home/someone/wonderwall.flac\n#EXTINF:100,Untitled\nmissing.mp3\n").unwrap();
        let imported = import_m3u8(&m3u).unwrap();
        assert_eq!(imported.name, "Road Trip");
        let rows: Vec<(&str, &str, u32)> = imported.tracks.iter().map(|t| (t.artists.as_str(), t.name.as_str(), t.duration_ms)).collect();
        assert_eq!(rows, [("Daft Punk", "One More Time", 320_000), ("Oasis", "Wonderwall", 258_000)]);
        assert_eq!(imported.tracks[0].uri, crate::resolve::named_uri("Daft Punk", "One More Time"));
        assert_eq!(imported.missing, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_target_dir_prevents_nesting_and_remembers_parent() {
        let dir = temp_dir("anti-nest");
        let parent = dir.join("Exports");
        let exact_leaf = parent.join("rip");
        let upper_leaf = parent.join("RIP");
        let custom_dir = parent.join("My Custom Backup");
        std::fs::create_dir_all(&exact_leaf).unwrap();
        std::fs::create_dir_all(&upper_leaf).unwrap();
        std::fs::create_dir_all(&custom_dir).unwrap();

        // Parent dir appends sanitized playlist name.
        let from_parent = resolve_target_dir(&parent, "rip");
        assert_eq!(from_parent, exact_leaf);
        assert_eq!(remember_parent_dir(&parent, &from_parent), parent);

        // Picking exact leaf dir stays in that dir and remembers parent.
        let from_exact = resolve_target_dir(&exact_leaf, "rip");
        assert_eq!(from_exact, exact_leaf);
        assert_eq!(remember_parent_dir(&exact_leaf, &from_exact), parent);

        // Different-case leaf dir stays in that dir and remembers parent.
        let from_upper = resolve_target_dir(&upper_leaf, "rip");
        assert_eq!(from_upper, upper_leaf);
        assert_eq!(remember_parent_dir(&upper_leaf, &from_upper), parent);

        // Custom-named dir containing matching noobify-playlist.json stays in that dir.
        let manifest = Manifest {
            version: MANIFEST_VERSION,
            name: "rip".into(),
            exported_at: 1,
            format: Format::Mp3,
            tracks: Vec::new(),
        };
        std::fs::write(custom_dir.join(MANIFEST_FILE), render_manifest(&manifest).unwrap()).unwrap();
        let from_custom = resolve_target_dir(&custom_dir, "rip");
        assert_eq!(from_custom, custom_dir);
        assert_eq!(remember_parent_dir(&custom_dir, &from_custom), parent);

        // Unrelated manifest in a custom dir still nests under the playlist name.
        let other_dir = parent.join("Other Backup");
        std::fs::create_dir_all(&other_dir).unwrap();
        let other_manifest = Manifest { name: "Something Else".into(), ..manifest };
        std::fs::write(other_dir.join(MANIFEST_FILE), render_manifest(&other_manifest).unwrap()).unwrap();
        assert_eq!(resolve_target_dir(&other_dir, "rip"), other_dir.join("rip"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn re_picking_playlist_folder_resumes_without_nesting_and_emits_skip_progress() {
        let dir = temp_dir("resume-no-nest");
        let src = dir.join("src");
        let out = dir.join("Exports");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&out).unwrap();

        let mut map = HashMap::new();
        let mut tracks = Vec::new();
        for i in 1..=3u8 {
            let p = src.join(format!("t{i}.wav"));
            std::fs::write(&p, tiny_wav(40 + i)).unwrap();
            let uri = format!("local:00000000000000e{i}");
            map.insert(uri.clone(), p);
            tracks.push(Track { uri, name: format!("Song {i}"), artists: "Dev".into(), duration_ms: 120_000, ..Default::default() });
        }

        let name = "rip";
        let first = export_playlist_with(
            name,
            &tracks,
            &out,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert_eq!(first.target_dir, out.join(name));
        assert_eq!(first.exported, 3);
        assert_eq!(first.skipped, 0);

        // User mistakenly picks Exports/rip directly on the second run.
        let mut events = Vec::new();
        let second = export_playlist_with(
            name,
            &tracks,
            &out.join(name),
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |p| events.push(p),
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert_eq!(second.target_dir, out.join(name));
        assert_eq!(second.skipped, 3);
        assert_eq!(second.exported, 0);
        assert!(second.failed.is_empty());
        assert!(!out.join(name).join(name).exists(), "must never create nested rip/rip folder");
        assert!(events.iter().any(|p| p.skipped > 0), "skipping existing tracks must emit progress updates");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pending_export_persistence_and_count_existing_tracks() {
        let dir = temp_dir("pending-count");
        let pending_file = dir.join(PENDING_EXPORT_FILE);
        let target = dir.join("rip");
        std::fs::create_dir_all(&target).unwrap();

        let pending = PendingExport {
            playlist_key: "playlist-abc123".into(),
            playlist_name: "rip".into(),
            target_dir: target.clone(),
            format: Format::Mp3,
        };
        assert_eq!(load_pending_from(&pending_file), None);
        save_pending_to(&pending_file, &pending).unwrap();
        assert_eq!(load_pending_from(&pending_file).as_ref(), Some(&pending));
        assert!(pending.matches("playlist-abc123", "other"));
        assert!(!pending.matches("playlist-other", "rip"));

        // Clear removes persisted file (clean completion path); skipping clear keeps it (cancel path).
        clear_pending_at(&pending_file);
        assert_eq!(load_pending_from(&pending_file), None);
        save_pending_to(&pending_file, &pending).unwrap();
        assert!(load_pending_from(&pending_file).is_some());

        // count_existing_tracks counts MP3, WAV, Original, and local files while ignoring 0-byte and .part files.
        let local_src = dir.join("local.flac");
        std::fs::write(&local_src, b"flacdata").unwrap();
        let mut local_map = HashMap::new();
        local_map.insert("local:00000000000000f1".to_owned(), local_src);

        let tracks = vec![
            Track { uri: "local:00000000000000f1".into(), name: "Local One".into(), artists: "A".into(), duration_ms: 100_000, ..Default::default() },
            Track { uri: "youtube:aaaaaaaaaaa".into(), name: "Stream Two".into(), artists: "B".into(), duration_ms: 100_000, ..Default::default() },
            Track { uri: "youtube:bbbbbbbbbbb".into(), name: "Stream Three".into(), artists: "C".into(), duration_ms: 100_000, ..Default::default() },
            Track { uri: "youtube:ccccccccccc".into(), name: "Stream Four".into(), artists: "D".into(), duration_ms: 100_000, ..Default::default() },
        ];
        let total = tracks.len();
        // Track 1 (local): non-empty flac
        std::fs::write(target.join(track_filename(1, total, &tracks[0], "flac")), b"ok").unwrap();
        // Track 2 (stream): non-empty mp3, wav, and opus
        std::fs::write(target.join(track_filename(2, total, &tracks[1], "mp3")), b"ok").unwrap();
        std::fs::write(target.join(track_filename(2, total, &tracks[1], "wav")), b"ok").unwrap();
        std::fs::write(target.join(track_filename(2, total, &tracks[1], "opus")), b"ok").unwrap();
        // Track 3 (stream): 0-byte mp3/wav/opus -> MUST be ignored
        std::fs::write(target.join(track_filename(3, total, &tracks[2], "mp3")), b"").unwrap();
        std::fs::write(target.join(track_filename(3, total, &tracks[2], "wav")), b"").unwrap();
        std::fs::write(target.join(track_filename(3, total, &tracks[2], "opus")), b"").unwrap();
        // Track 4 (stream): non-empty .part leftover -> MUST be ignored
        std::fs::write(part_path(&target.join(track_filename(4, total, &tracks[3], "mp3"))), b"partial").unwrap();

        assert_eq!(count_existing_tracks_with(&target, &tracks, Format::Mp3, |u| local_map.get(u).cloned()), 2);
        assert_eq!(count_existing_tracks_with(&target, &tracks, Format::Wav, |u| local_map.get(u).cloned()), 2);
        assert_eq!(count_existing_tracks_with(&target, &tracks, Format::Original, |u| local_map.get(u).cloned()), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolve_target_dir_guards_populated_general_folders() {
        let dir = temp_dir("general-folder-guard");

        // Populated general folder (e.g. C:\Users\x\Music) with unrelated files must nest Music/Music/.
        let music_general = dir.join("a").join("Music");
        std::fs::create_dir_all(music_general.join("Albums")).unwrap();
        std::fs::write(music_general.join("random.mp3"), b"audio").unwrap();
        assert_eq!(resolve_target_dir(&music_general, "Music"), music_general.join("Music"));

        // Folder with a numbered export track (^\d{2,} - ) reuses Music/ directly.
        let music_numbered = dir.join("b").join("Music");
        std::fs::create_dir_all(&music_numbered).unwrap();
        std::fs::write(music_numbered.join("01 - Artist - Song.mp3"), b"audio").unwrap();
        assert_eq!(resolve_target_dir(&music_numbered, "Music"), music_numbered);

        // Folder with playlist.m3u8 reuses Music/ directly.
        let music_m3u8 = dir.join("c").join("Music");
        std::fs::create_dir_all(&music_m3u8).unwrap();
        std::fs::write(music_m3u8.join(M3U8_FILE), b"#EXTM3U\n").unwrap();
        assert_eq!(resolve_target_dir(&music_m3u8, "Music"), music_m3u8);

        // Empty folder named Music reuses Music/ directly.
        let music_empty = dir.join("d").join("Music");
        std::fs::create_dir_all(&music_empty).unwrap();
        assert_eq!(resolve_target_dir(&music_empty, "Music"), music_empty);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn direct_target_resumes_renamed_playlist_without_nesting() {
        let dir = temp_dir("direct-resume-renamed");
        let src = dir.join("src");
        let out = dir.join("Exports");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(&out).unwrap();

        let mut map = HashMap::new();
        let mut tracks = Vec::new();
        for i in 1..=3u8 {
            let p = src.join(format!("t{i}.wav"));
            std::fs::write(&p, tiny_wav(50 + i)).unwrap();
            let uri = format!("local:00000000000000c{i}");
            map.insert(uri.clone(), p);
            tracks.push(Track { uri, name: format!("Track {i}"), artists: "Dev".into(), duration_ms: 120_000, ..Default::default() });
        }

        // First export under original name "rip" -> Exports/rip
        let first = export_playlist_with(
            "rip",
            &tracks,
            &out,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert_eq!(first.target_dir, out.join("rip"));
        assert_eq!(first.exported, 3);

        // Playlist was renamed to "rip v2"; Continue export resumes directly into Exports/rip with zero nesting.
        let resumed = export_playlist_inner(
            "rip v2",
            &tracks,
            &first.target_dir,
            true,
            Format::Mp3,
            Arc::new(AtomicBool::new(false)),
            |_| {},
            |uri| map.get(uri).cloned(),
            |_, _, _| unreachable!(),
            |_, _, _, _, _, _, _| unreachable!(),
        );
        assert_eq!(resumed.target_dir, out.join("rip"));
        assert_eq!(resumed.skipped, 3);
        assert_eq!(resumed.exported, 0);
        assert!(resumed.failed.is_empty());
        assert!(!out.join("rip").join("rip v2").exists(), "renamed direct resume must never nest rip/rip v2");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
