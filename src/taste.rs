//! Continuous local taste engine (100% local, zero telemetry).
//!
//! Replaces the binary 3-skip 90-day ban cliff, flat 600-play artist window, and
//! keyword-only family attenuation with a single lazily decayed multi-level model
//! (`tracks`, `artists`, `tags`, `sources`) persisted atomically to `taste.json` (v3).
//!
//! - `not-interested.json` remains completely separate as the ONLY permanent hard-block list.
//! - `skips.json` is migrated lazily on first load and NEVER deleted, so rolling back via
//!   `Settings -> Older versions` stays safe.
//! - Cross-platform library protection keys by normalized `song_key` (`norm(artist)|norm(title)`)
//!   across `youtube::saved()`, `Nav::Liked` snapshot, `youtube::all_extras()`, and saved pages:
//!   skipping a Deezer/YouTube copy of a liked Spotify track NEVER penalizes it.

use crate::api::Track;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, RwLock};

pub const VERSION: u8 = 3;
pub const MAX_TRACKS: usize = 4_000;
pub const MAX_ARTISTS: usize = 1_500;
pub const MAX_TAGS: usize = 400;

const DAY_SECS: u64 = 86_400;
const HOUR_SECS: u64 = 3_600;

const TRACK_HALF_POS_DAYS: f32 = 45.0;
const TRACK_HALF_NEG_DAYS: f32 = 21.0;
const ARTIST_HALF_POS_DAYS: f32 = 60.0;
const ARTIST_HALF_NEG_DAYS: f32 = 30.0;
const TAG_HALF_POS_DAYS: f32 = 45.0;
const TAG_HALF_NEG_DAYS: f32 = 21.0;
const SOURCE_HALF_DAYS: f32 = 30.0;

const REPLAY_WINDOW_SECS: u64 = 15 * 60;
const MOOD_WINDOW_SECS: u64 = 60;
const MOOD_RING_LEN: usize = 5;

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct TasteModel {
    pub version: u8,
    /// Key: song_key ("norm(artist)|norm(title)"), bounded LRU to `MAX_TRACKS`.
    pub tracks: HashMap<String, Affinity>,
    /// Key: norm(lead_artist), bounded LRU to `MAX_ARTISTS`.
    pub artists: HashMap<String, Affinity>,
    /// Key: "crate:<name>" | "family:<0..6>" | "style:<norm>" | "modifier:<group>" | "upload:<class>", bounded LRU to `MAX_TAGS`.
    pub tags: HashMap<String, Affinity>,
    /// Exponentially decayed share of completed listening by source kind.
    pub sources: SourceTaste,
    /// Daily YouTube-playlist-based 7-family weights `(day, [f32; 7])`, migrated from v2 `taste.json`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub families: Option<(u64, [f32; 7])>,
    /// Human-readable display labels (`track:<key>` -> `"Artist - Title"`, `artist:<key>` -> `"Artist"`).
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub labels: HashMap<String, String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug)]
#[serde(default)]
pub struct Affinity {
    /// Continuous score in `[-1.0, +1.0]`, lazily decayed toward `0.0` on read/write.
    pub score: f32,
    /// Unix seconds of last update (anchor for lazy exponential decay).
    pub updated_at: u64,
    /// Soft cooldown deadline (unix seconds): track/artist is deferred, never permanently banned.
    pub cooldown_until: u64,
    /// Lightweight audit counters for Settings transparency & mood-skip scaling.
    pub completions: u16,
    pub skips: u16,
    pub consecutive_skips: u8,
    /// Unix seconds of the last early skip (for same-day library mood-breather escalation 6h -> 18h).
    #[serde(skip_serializing_if = "is_zero_u64")]
    pub last_skip_at: u64,
}

#[derive(Serialize, Deserialize, Default, Clone, Copy, Debug)]
#[serde(default)]
pub struct SourceTaste {
    /// Spotify / Deezer / Discogs / Local.
    pub record: f32,
    /// YouTube non-record uploads (live, leaks, flips, etc.).
    pub yt_upload: f32,
    /// SoundCloud tracks.
    pub soundcloud: f32,
    pub updated_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    AutoEnd,
    RepeatLoop,
    ManualNext,
    DirectPick,
    NotInterested,
    OfflineCut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Autoplay, Smart Shuffle, Radio, Dig, or For You (`w_origin = 1.2`).
    Suggested,
    /// User's own playlist / album / library (`w_origin = 0.5`).
    Library,
    /// Neutral / direct search / unknown (`w_origin = 1.0`).
    Neutral,
}

impl Origin {
    pub fn weight(self) -> f32 {
        match self {
            Origin::Suggested => 1.2,
            Origin::Library => 0.5,
            Origin::Neutral => 1.0,
        }
    }
}

/// Kind of entry shown in the Settings V2 `"Show / Forgive"` drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CooledKind {
    Track,
    Artist,
}

/// One track or artist currently cooled down or below `-0.25` affinity.
#[derive(Clone, Debug, PartialEq)]
pub struct CooledEntry {
    pub kind: CooledKind,
    pub key: String,
    pub label: String,
    pub reason: String,
    pub score: f32,
    pub cooldown_until: u64,
    pub updated_at: u64,
}

/// In-memory session damper for rapid mood-skipping and replay detection.
#[derive(Default, Clone, Debug)]
pub struct SessionMood {
    early_skips: VecDeque<u64>,
    last_started: HashMap<String, u64>,
}

impl SessionMood {
    /// Records an early skip timestamp and returns `(k, m_mood)` where `k` is the count
    /// of manual early skips within the last 60 seconds (including this one).
    pub fn note_early_skip(&mut self, now: u64) -> (usize, f32) {
        self.early_skips.push_back(now);
        while self.early_skips.len() > MOOD_RING_LEN {
            self.early_skips.pop_front();
        }
        let k = self.early_skips.iter().filter(|&&ts| now.saturating_sub(ts) <= MOOD_WINDOW_SECS).count();
        let m = match k {
            0..=2 => 1.0,
            3 => 0.35,
            _ => 0.15,
        };
        (k, m)
    }

    /// Returns true if `key` was also heard/started within the last 15 minutes (replay),
    /// and updates its timestamp.
    pub fn check_replay(&mut self, key: &str, now: u64) -> bool {
        if key.is_empty() {
            return false;
        }
        let prev = self.last_started.insert(key.to_owned(), now);
        if self.last_started.len() > 64 {
            self.last_started.retain(|_, &mut ts| now.saturating_sub(ts) <= REPLAY_WINDOW_SECS);
        }
        prev.is_some_and(|ts| now.saturating_sub(ts) <= REPLAY_WINDOW_SECS)
    }
}

/// Lazy asymmetric exponential decay toward 0.0.
pub fn decay_score(score: f32, elapsed_secs: u64, half_pos_days: f32, half_neg_days: f32) -> f32 {
    if score == 0.0 || elapsed_secs == 0 {
        return score;
    }
    let days = elapsed_secs as f32 / DAY_SECS as f32;
    let h = if score > 0.0 { half_pos_days } else { half_neg_days };
    score * 2.0f32.powf(-days / h)
}

/// Bounded saturating score update: `clamp(s + delta * (1 - |s| * 0.5), -1.0, 1.0)`.
fn apply_delta(decayed: f32, delta: f32) -> f32 {
    (decayed + delta * (1.0 - decayed.abs() * 0.5)).clamp(-1.0, 1.0)
}

/// Soft cooldown multiplier `C(t, now)`:
/// - `0.05` while `now < cooldown_until`
/// - linearly ramps `0.05 -> 1.0` over the 24h after `cooldown_until`
/// - `1.0` thereafter
pub fn cooldown_multiplier(cooldown_until: u64, now: u64) -> f32 {
    if cooldown_until == 0 {
        return 1.0;
    }
    if now < cooldown_until {
        return 0.05;
    }
    let past = now - cooldown_until;
    if past >= DAY_SECS {
        return 1.0;
    }
    0.05 + 0.95 * (past as f32 / DAY_SECS as f32)
}

/// Normalized cross-platform song key: `norm(artist)|norm(title)`.
pub fn song_key(t: &Track) -> String {
    let (artist, title, _) = crate::lyrics::wanted(t);
    format!("{}|{}", crate::lyrics::norm(&artist), crate::lyrics::norm(&title))
}

fn valid_song_key(key: &str) -> bool {
    !key.is_empty() && !key.starts_with('|') && !key.ends_with('|')
}

/// Normalized lead artist key for a track.
pub fn artist_key(t: &Track) -> String {
    let artist = crate::dig::subject(t).unwrap_or_else(|| crate::stats::first_artist(t));
    crate::lyrics::norm(&artist)
}

fn artist_display(t: &Track) -> String {
    let artist = crate::dig::subject(t).unwrap_or_else(|| crate::stats::first_artist(t));
    artist.trim().to_owned()
}

fn track_display(t: &Track) -> String {
    let (artist, title, _) = crate::lyrics::wanted(t);
    let (a, b) = (artist.trim(), title.trim());
    if !a.is_empty() && !b.is_empty() {
        format!("{a} - {b}")
    } else if !b.is_empty() {
        b.to_owned()
    } else {
        t.name.clone()
    }
}

pub(crate) fn crate_of(t: &Track) -> Option<&'static crate::dig::Crate> {
    t.album.split(" · ").next().and_then(crate::dig::by_name)
}

impl SourceTaste {
    pub fn decay_to(&mut self, now: u64) {
        if self.updated_at == 0 || now <= self.updated_at {
            if self.updated_at == 0 {
                self.updated_at = now;
            }
            return;
        }
        let f = decay_score(1.0, now - self.updated_at, SOURCE_HALF_DAYS, SOURCE_HALF_DAYS);
        self.record *= f;
        self.yt_upload *= f;
        self.soundcloud *= f;
        self.updated_at = now;
    }

    pub fn add(&mut self, uri: &str, amount: f32, now: u64) {
        self.decay_to(now);
        if crate::youtube::is_sound(uri) {
            self.soundcloud += amount;
        } else if crate::youtube::is_video(uri) {
            self.yt_upload += amount;
        } else {
            self.record += amount;
        }
    }
}

impl TasteModel {
    pub fn new() -> Self {
        Self { version: VERSION, ..Default::default() }
    }

    /// The decayed share of listening by source (records, YouTube uploads, SoundCloud)
    /// as of `now`, without changing the model: what `blend::upload_budget` reads.
    pub fn source_taste(&self, now: u64) -> SourceTaste {
        let mut s = self.sources;
        s.decay_to(now);
        s
    }

    /// Whether `t` (or its artist) is inside a soft cooldown's hard window right now
    /// (see `cooldown_multiplier`): blended uploads skip it until the cooldown ends.
    /// Honours the skip-memory switch, as `multiplier_with` does.
    pub fn cooling(&self, t: &Track, now: u64, skip_memory: bool) -> bool {
        skip_memory && self.track_cooldown(t, now).min(self.artist_cooldown_for(t, now)) <= 0.05
    }

    pub fn track_score(&self, t: &Track, now: u64) -> f32 {
        let key = song_key(t);
        self.tracks.get(&key).map_or(0.0, |a| decay_score(a.score, now.saturating_sub(a.updated_at), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS))
    }

    pub fn track_cooldown(&self, t: &Track, now: u64) -> f32 {
        let key = song_key(t);
        self.tracks.get(&key).map_or(1.0, |a| cooldown_multiplier(a.cooldown_until, now))
    }

    pub fn artist_score(&self, norm_artist: &str, now: u64) -> f32 {
        if norm_artist.is_empty() {
            return 0.0;
        }
        self.artists.get(norm_artist).map_or(0.0, |a| decay_score(a.score, now.saturating_sub(a.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS))
    }

    #[cfg(test)]
    pub fn artist_score_for(&self, t: &Track, now: u64) -> f32 {
        self.artist_score(&artist_key(t), now)
    }

    pub fn artist_cooldown_for(&self, t: &Track, now: u64) -> f32 {
        let key = artist_key(t);
        if key.is_empty() {
            return 1.0;
        }
        self.artists.get(&key).map_or(1.0, |a| cooldown_multiplier(a.cooldown_until, now))
    }

    pub fn tag_score(&self, tag: &str, now: u64) -> f32 {
        self.tags.get(tag).map_or(0.0, |a| decay_score(a.score, now.saturating_sub(a.updated_at), TAG_HALF_POS_DAYS, TAG_HALF_NEG_DAYS))
    }

    /// Lazily decayed upload-class affinity in `[-1.0, +1.0]` (`"upload:unreleased"`,
    /// `"upload:live"`, `"upload:remix"`, `"upload:underground"`), or `0.0` if absent.
    pub fn upload_class_score(&self, tag: &str, now: u64) -> f32 {
        self.tag_score(tag, now).clamp(-1.0, 1.0)
    }

    /// Unified O(1) scoring multiplier `M(t, now)` in `[0.15, 2.20] * C(t, now)`.
    /// When `skip_memory` is false, skip-derived negative scores and skip cooldowns are
    /// immediately bypassed while positive affinity and explicit `"Not interested"` remain active.
    pub fn multiplier_with(&self, t: &Track, now: u64, skip_memory: bool) -> f32 {
        let mut s_track = self.track_score(t, now);
        let akey = artist_key(t);
        let mut s_artist = self.artist_score(&akey, now);
        let mut s_tag = self.tag_score_for_with(t, now, skip_memory);
        if !skip_memory {
            s_track = s_track.max(0.0);
            if s_artist < 0.0 && self.artists.get(&akey).is_some_and(|a| a.skips > 0) {
                s_artist = 0.0;
            }
            s_tag = s_tag.clamp(-1.0, 1.0);
        }
        let base = (1.0 + 0.55 * s_track + 0.35 * s_artist + 0.20 * s_tag).clamp(0.15, 2.20);
        let c = if skip_memory { self.track_cooldown(t, now).min(self.artist_cooldown_for(t, now)) } else { 1.0 };
        base * c
    }

    /// Unified O(1) scoring multiplier `M(t, now)` with skip memory enabled.
    #[cfg(test)]
    pub fn multiplier(&self, t: &Track, now: u64) -> f32 {
        self.multiplier_with(t, now, true)
    }

    fn tag_score_for_with(&self, t: &Track, now: u64, skip_memory: bool) -> f32 {
        let mut sum = 0.0f32;
        let mut count = 0u32;
        if let Some(cr) = crate_of(t) {
            let ck = format!("crate:{}", cr.name);
            let mut s = self.tag_score(&ck, now);
            if !skip_memory && s < 0.0 && self.tags.get(&ck).is_some_and(|a| a.skips > 0) {
                s = 0.0;
            }
            if s != 0.0 {
                sum += s;
                count += 1;
            }
            let fs = self.tag_score(&format!("family:{}", cr.family), now);
            if fs != 0.0 {
                sum += fs;
                count += 1;
            }
        }
        if skip_memory {
            for m in crate::dig::track_modifiers(t) {
                let ms = self.tag_score(&format!("modifier:{m}"), now);
                if ms != 0.0 {
                    sum += ms;
                    count += 1;
                }
            }
        }
        if let Some(utag) = crate::blend::upload_class_tag(t) {
            let mut us = self.tag_score(utag, now);
            if !skip_memory && us < 0.0 && self.tags.get(utag).is_some_and(|a| a.skips > 0) {
                us = 0.0;
            }
            if us != 0.0 {
                sum += us;
                count += 1;
            }
        }
        if count == 0 { 0.0 } else { (sum / count as f32).clamp(-1.0, 1.0) }
    }

    /// `(track_score, artist_score, cooldown)` for Smart Shuffle `shuffle::fit`,
    /// respecting `skip_memory` (when off, bypasses skip-derived negative scores & cooldowns).
    pub fn scores_for_with(&self, t: &Track, now: u64, skip_memory: bool) -> (f32, f32, f32) {
        let mut s_track = self.track_score(t, now);
        let akey = artist_key(t);
        let mut s_artist = self.artist_score(&akey, now);
        if !skip_memory {
            s_track = s_track.max(0.0);
            if s_artist < 0.0 && self.artists.get(&akey).is_some_and(|a| a.skips > 0) {
                s_artist = 0.0;
            }
        }
        let c = if skip_memory { self.track_cooldown(t, now).min(self.artist_cooldown_for(t, now)) } else { 1.0 };
        (s_track, s_artist, c)
    }

    /// Softly re-ranks a candidate list by `source_rank_score * M(t, now)` where
    /// `source_rank_score = 1.0 / (1.0 + 0.08 * idx)`. When all tracks have `M == 1.0`,
    /// the original source order is preserved identically.
    pub fn rerank_with(&self, list: &mut [Track], now: u64, skip_memory: bool) {
        if list.len() <= 1 {
            return;
        }
        let mut scored: Vec<(usize, f32)> = list
            .iter()
            .enumerate()
            .map(|(idx, t)| {
                let rank_score = 1.0 / (1.0 + 0.08 * idx as f32);
                (idx, rank_score * self.multiplier_with(t, now, skip_memory))
            })
            .collect();
        scored.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let orig: Vec<Track> = list.to_vec();
        for (slot, (idx, _)) in scored.into_iter().enumerate() {
            list[slot] = orig[idx].clone();
        }
    }

    /// Current skip count for a track (used by `shuffle::smart_seed` / `dig::skip_times`).
    /// Returns 0 if `skip_memory` is off or the track has no active negative/skip memory.
    pub fn skip_times_for(&self, t: &Track, now: u64, skip_memory: bool) -> u32 {
        if !skip_memory {
            return 0;
        }
        let key = song_key(t);
        self.tracks
            .get(&key)
            .filter(|a| a.skips > 0 && (a.cooldown_until > now || decay_score(a.score, now.saturating_sub(a.updated_at), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS) < -0.05))
            .map_or(0, |a| a.skips as u32)
    }

    /// Decayed crate affinity score.
    pub fn crate_score(&self, name: &str, now: u64) -> f32 {
        self.tag_score(&format!("crate:{name}"), now)
    }

    /// Family attenuation `[0..7]` from negative artist & tag affinities.
    pub fn family_attenuation_with(&self, now: u64, skip_memory: bool) -> [f32; 7] {
        let mut off = [0.0f32; 7];
        for f in 0..7 {
            let s = self.tag_score(&format!("family:{f}"), now);
            if s < 0.0 {
                off[f] += (-s).min(0.6);
            }
        }
        for (artist, aff) in &self.artists {
            if !skip_memory && aff.skips > 0 {
                continue;
            }
            let s = decay_score(aff.score, now.saturating_sub(aff.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
            if s < -0.25 {
                if let Some(kinds) = crate::dig::artist_families_known(artist) {
                    let weight = (-s - 0.25) * 0.20;
                    for (o, k) in off.iter_mut().zip(kinds) {
                        *o += weight * k;
                    }
                }
            }
        }
        off
    }

    fn update_track(&mut self, key: &str, display: &str, now: u64, f: impl FnOnce(&mut Affinity, f32)) {
        if !valid_song_key(key) {
            return;
        }
        let entry = self.tracks.entry(key.to_owned()).or_default();
        let decayed = decay_score(entry.score, now.saturating_sub(entry.updated_at), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
        f(entry, decayed);
        entry.updated_at = now;
        if !display.is_empty() {
            self.labels.insert(format!("track:{key}"), display.to_owned());
        }
        self.evict_tracks();
    }

    fn update_artist(&mut self, key: &str, display: &str, now: u64, f: impl FnOnce(&mut Affinity, f32)) {
        if key.is_empty() {
            return;
        }
        let entry = self.artists.entry(key.to_owned()).or_default();
        let decayed = decay_score(entry.score, now.saturating_sub(entry.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
        f(entry, decayed);
        entry.updated_at = now;
        if !display.is_empty() {
            self.labels.insert(format!("artist:{key}"), display.to_owned());
        }
        self.evict_artists();
    }

    fn update_tag(&mut self, tag: &str, now: u64, f: impl FnOnce(&mut Affinity, f32)) {
        if tag.is_empty() {
            return;
        }
        let entry = self.tags.entry(tag.to_owned()).or_default();
        let decayed = decay_score(entry.score, now.saturating_sub(entry.updated_at), TAG_HALF_POS_DAYS, TAG_HALF_NEG_DAYS);
        f(entry, decayed);
        entry.updated_at = now;
        self.evict_tags();
    }

    fn evict_tracks(&mut self) {
        if self.tracks.len() <= MAX_TRACKS {
            return;
        }
        let excess = self.tracks.len() - MAX_TRACKS;
        let mut order: Vec<(u64, String)> = self.tracks.iter().map(|(k, v)| (v.updated_at, k.clone())).collect();
        order.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, k) in order.into_iter().take(excess) {
            self.tracks.remove(&k);
            self.labels.remove(&format!("track:{k}"));
        }
    }

    fn evict_artists(&mut self) {
        if self.artists.len() <= MAX_ARTISTS {
            return;
        }
        let excess = self.artists.len() - MAX_ARTISTS;
        let mut order: Vec<(u64, String)> = self.artists.iter().map(|(k, v)| (v.updated_at, k.clone())).collect();
        order.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, k) in order.into_iter().take(excess) {
            self.artists.remove(&k);
            self.labels.remove(&format!("artist:{k}"));
        }
    }

    fn evict_tags(&mut self) {
        if self.tags.len() <= MAX_TAGS {
            return;
        }
        let excess = self.tags.len() - MAX_TAGS;
        let mut order: Vec<(u64, String)> = self.tags.iter().map(|(k, v)| (v.updated_at, k.clone())).collect();
        order.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, k) in order.into_iter().take(excess) {
            self.tags.remove(&k);
        }
    }

    /// Unified playback outcome handler (pure / deterministic for testing).
    pub fn record_playback(
        &mut self,
        t: &Track,
        heard_ms: u32,
        reason: LeaveReason,
        origin: Origin,
        in_library: bool,
        skip_memory: bool,
        now: u64,
        mood: &mut SessionMood,
    ) -> bool {
        if matches!(reason, LeaveReason::OfflineCut | LeaveReason::NotInterested) {
            return false;
        }
        if heard_ms < 1_500 && !matches!(reason, LeaveReason::AutoEnd | LeaveReason::RepeatLoop) {
            return false;
        }

        let effective_dur_ms = if t.duration_ms > 0 { t.duration_ms.min(360_000) } else { 180_000 };
        let r = (heard_ms as f32 / effective_dur_ms as f32).clamp(0.0, 1.0);
        let tkey = song_key(t);
        let tdisp = track_display(t);
        let akey = artist_key(t);
        let adisp = artist_display(t);
        let cr = crate_of(t);
        let mods = crate::dig::track_modifiers(t);
        let upload_tag = crate::blend::upload_class_tag(t);
        let w_origin = origin.weight();

        let is_replay = reason == LeaveReason::RepeatLoop || ((r >= 0.55 || reason == LeaveReason::AutoEnd) && mood.check_replay(&tkey, now));

        if is_replay {
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                let base = decayed.max(0.0);
                e.score = apply_delta(base, 0.55);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            self.update_artist(&akey, &adisp, now, |e, decayed| {
                e.score = apply_delta(decayed, 0.18);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            if let Some(cr) = cr {
                self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.20);
                    e.cooldown_until = 0;
                });
            }
            if let Some(utag) = upload_tag {
                self.update_tag(utag, now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.22);
                    e.cooldown_until = 0;
                    e.completions = e.completions.saturating_add(1);
                });
            }
            self.sources.add(&t.uri, 1.0, now);
            return true;
        }

        if r >= 0.85 || reason == LeaveReason::AutoEnd {
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                e.score = apply_delta(decayed, 0.38);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            self.update_artist(&akey, &adisp, now, |e, decayed| {
                e.score = apply_delta(decayed, 0.12);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            if let Some(cr) = cr {
                self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.15);
                    e.cooldown_until = 0;
                });
            }
            if let Some(utag) = upload_tag {
                self.update_tag(utag, now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.16);
                    e.cooldown_until = 0;
                    e.completions = e.completions.saturating_add(1);
                });
            }
            self.sources.add(&t.uri, 1.0, now);
            return true;
        }

        if r >= 0.55 {
            // Substantial listen (even manual Next on outro!) forgives skips and clears cooldown.
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                e.score = apply_delta(decayed, 0.24 * r);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            self.update_artist(&akey, &adisp, now, |e, decayed| {
                e.score = apply_delta(decayed, 0.08 * r);
                e.cooldown_until = 0;
                e.consecutive_skips = 0;
                e.completions = e.completions.saturating_add(1);
            });
            if let Some(cr) = cr {
                self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.10 * r);
                    e.cooldown_until = 0;
                });
            }
            if let Some(utag) = upload_tag {
                self.update_tag(utag, now, |e, decayed| {
                    e.score = apply_delta(decayed, 0.10 * r);
                    e.cooldown_until = 0;
                    e.completions = e.completions.saturating_add(1);
                });
            }
            self.sources.add(&t.uri, r, now);
            return true;
        }

        // Negative / leave signals respect Config::skip_memory.
        if !skip_memory {
            return false;
        }

        if r >= 0.20 {
            // Mid-track leave: gentle 4h cooldown; small negative delta only if non-library.
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                if !in_library {
                    e.score = apply_delta(decayed, -0.06 * w_origin);
                } else {
                    e.score = decayed;
                }
                e.cooldown_until = e.cooldown_until.max(now + 4 * HOUR_SECS);
            });
            return true;
        }

        // Early skip (heard_ms >= 1_500 && r < 0.20)
        let (k, m_mood) = mood.note_early_skip(now);

        if in_library {
            // Cross-platform library protection: 0.0 negative delta; only a gentle mood breather
            // (6h, or 18h on 2nd skip same day).
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                e.score = decayed;
                let same_day = e.last_skip_at > 0 && now.saturating_sub(e.last_skip_at) < DAY_SECS;
                let breather = if same_day { 18 * HOUR_SECS } else { 6 * HOUR_SECS };
                e.cooldown_until = e.cooldown_until.max(now + breather);
                e.last_skip_at = now;
            });
            // Crate tag still steps back mildly if the song came from a crate.
            if let Some(cr) = cr {
                self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                    e.score = apply_delta(decayed, -0.12 * m_mood);
                });
            }
            return true;
        }

        self.update_track(&tkey, &tdisp, now, |e, decayed| {
            e.score = apply_delta(decayed, -0.32 * m_mood * w_origin);
            e.skips = e.skips.saturating_add(1);
            e.consecutive_skips = e.consecutive_skips.saturating_add(1);
            e.last_skip_at = now;
            let cd = if k >= 3 {
                4 * HOUR_SECS
            } else {
                let shift = e.consecutive_skips.saturating_sub(1).min(3) as u32;
                12 * HOUR_SECS * (1u64 << shift)
            };
            e.cooldown_until = e.cooldown_until.max(now + cd);
        });
        self.update_artist(&akey, &adisp, now, |e, decayed| {
            e.score = apply_delta(decayed, -0.09 * m_mood * w_origin);
            e.skips = e.skips.saturating_add(1);
            e.consecutive_skips = e.consecutive_skips.saturating_add(1);
            e.last_skip_at = now;
        });
        if let Some(cr) = cr {
            self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                e.score = apply_delta(decayed, -0.12 * m_mood);
                e.skips = e.skips.saturating_add(1);
            });
        }
        for m in mods {
            self.update_tag(&format!("modifier:{m}"), now, |e, decayed| {
                e.score = apply_delta(decayed, -0.12 * m_mood);
            });
        }
        if let Some(utag) = upload_tag {
            self.update_tag(utag, now, |e, decayed| {
                e.score = apply_delta(decayed, -0.14 * m_mood * w_origin);
                e.skips = e.skips.saturating_add(1);
            });
        }
        true
    }

    /// Explicit `"Remove from queue"` on an auto-suggested (`Autoplay` / `SmartShuffle`) track.
    pub fn record_queue_remove(&mut self, t: &Track, in_library: bool, skip_memory: bool, now: u64) -> bool {
        if !skip_memory {
            return false;
        }
        let tkey = song_key(t);
        let tdisp = track_display(t);
        let akey = artist_key(t);
        let adisp = artist_display(t);
        let cr = crate_of(t);
        let mods = crate::dig::track_modifiers(t);
        let upload_tag = crate::blend::upload_class_tag(t);

        if in_library {
            self.update_track(&tkey, &tdisp, now, |e, decayed| {
                e.score = decayed;
                e.cooldown_until = e.cooldown_until.max(now + 6 * HOUR_SECS);
                e.last_skip_at = now;
            });
            return true;
        }

        self.update_track(&tkey, &tdisp, now, |e, decayed| {
            e.score = apply_delta(decayed, -0.35);
            e.skips = e.skips.saturating_add(1);
            e.consecutive_skips = e.consecutive_skips.saturating_add(1);
            e.last_skip_at = now;
            let shift = e.consecutive_skips.saturating_sub(1).min(2) as u32;
            let cd = 24 * HOUR_SECS * (1u64 << shift);
            e.cooldown_until = e.cooldown_until.max(now + cd);
        });
        self.update_artist(&akey, &adisp, now, |e, decayed| {
            e.score = apply_delta(decayed, -0.10);
            e.skips = e.skips.saturating_add(1);
        });
        if let Some(cr) = cr {
            self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                e.score = apply_delta(decayed, -0.12);
            });
        }
        for m in mods {
            self.update_tag(&format!("modifier:{m}"), now, |e, decayed| {
                e.score = apply_delta(decayed, -0.25);
            });
        }
        if let Some(utag) = upload_tag {
            self.update_tag(utag, now, |e, decayed| {
                e.score = apply_delta(decayed, -0.18);
                e.skips = e.skips.saturating_add(1);
            });
        }
        true
    }

    /// Explicit Like / Save / Add-to-playlist positive boost (wipes negative affinity & cooldown).
    pub fn record_like(&mut self, t: &Track, now: u64) {
        let tkey = song_key(t);
        let tdisp = track_display(t);
        let akey = artist_key(t);
        let adisp = artist_display(t);
        self.update_track(&tkey, &tdisp, now, |e, decayed| {
            let base = decayed.max(0.0);
            e.score = apply_delta(base, 0.80).max(0.50);
            e.cooldown_until = 0;
            e.consecutive_skips = 0;
        });
        self.update_artist(&akey, &adisp, now, |e, decayed| {
            e.score = apply_delta(decayed.max(0.0), 0.28);
            e.cooldown_until = 0;
            e.consecutive_skips = 0;
        });
        if let Some(cr) = crate_of(t) {
            self.update_tag(&format!("crate:{}", cr.name), now, |e, decayed| {
                e.score = apply_delta(decayed.max(0.0), 0.35);
                e.cooldown_until = 0;
            });
        }
        if let Some(utag) = crate::blend::upload_class_tag(t) {
            self.update_tag(utag, now, |e, decayed| {
                e.score = apply_delta(decayed.max(0.0), 0.25);
                e.cooldown_until = 0;
            });
        }
    }

    /// Explicit crate save (`like_crate(..., true)`).
    pub fn record_crate_like(&mut self, name: &str, now: u64) {
        self.update_tag(&format!("crate:{name}"), now, |e, decayed| {
            e.score = apply_delta(decayed.max(0.0), 0.35).max(0.35);
            e.cooldown_until = 0;
            e.consecutive_skips = 0;
        });
    }

    /// Mirrors an explicit `"Not interested"` action into `TasteModel` for smooth artist & family attenuation.
    /// Hard blocking remains solely in `not-interested.json`.
    pub fn record_not_interested(&mut self, kind: u8, key: &str, label: &str, now: u64) {
        match kind {
            1 => {
                let norm = crate::lyrics::norm(key);
                self.update_artist(&norm, label, now, |e, _| {
                    e.score = -1.0;
                    e.cooldown_until = 0;
                });
                if let Some(kinds) = crate::dig::artist_families_known(key) {
                    for (f, w) in kinds.into_iter().enumerate() {
                        if w > 0.0 {
                            self.update_tag(&format!("family:{f}"), now, |e, decayed| {
                                e.score = apply_delta(decayed, -0.10 * w);
                            });
                        }
                    }
                }
            }
            2 => {
                self.update_tag(&format!("crate:{key}"), now, |e, _| {
                    e.score = -1.0;
                    e.cooldown_until = 0;
                });
                if let Some(cr) = crate::dig::by_name(key) {
                    self.update_tag(&format!("family:{}", cr.family), now, |e, decayed| {
                        e.score = apply_delta(decayed, -0.25);
                    });
                }
            }
            0 => {
                if let Some((artist, _)) = label.split_once(" - ") {
                    let norm = crate::lyrics::norm(artist);
                    self.update_artist(&norm, artist.trim(), now, |e, decayed| {
                        e.score = apply_delta(decayed, -0.18);
                    });
                    if let Some(kinds) = crate::dig::artist_families_known(artist) {
                        for (f, w) in kinds.into_iter().enumerate() {
                            if w > 0.0 {
                                self.update_tag(&format!("family:{f}"), now, |e, decayed| {
                                    e.score = apply_delta(decayed, -0.10 * w);
                                });
                            }
                        }
                    }
                }
                let hits = crate::dig::families_in(label);
                let total: f32 = hits.iter().sum();
                if total > 0.0 {
                    for (f, h) in hits.into_iter().enumerate() {
                        if h > 0.0 {
                            self.update_tag(&format!("family:{f}"), now, |e, decayed| {
                                e.score = apply_delta(decayed, -0.12 * h / total);
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Clears mirrored negative penalties in `TasteModel` when items are taken back
    /// from `"Not interested"` (`dig::unpass`), so un-blocking an artist/crate/song does
    /// not leave them demoted for weeks.
    pub fn record_unpass(&mut self, removed: &[(u8, String, String)], now: u64) {
        let lift_tag = |model: &mut Self, tag: &str, delta: f32| {
            if let Some(e) = model.tags.get_mut(tag) {
                let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), TAG_HALF_POS_DAYS, TAG_HALF_NEG_DAYS);
                if decayed < 0.0 {
                    e.score = (decayed + delta).min(0.0);
                    e.updated_at = now;
                }
            }
        };
        for (kind, key, label) in removed {
            match *kind {
                1 => {
                    let norm = crate::lyrics::norm(key);
                    if let Some(e) = self.artists.get_mut(&norm) {
                        let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
                        e.score = decayed.max(0.0);
                        e.cooldown_until = 0;
                        e.updated_at = now;
                    }
                    if let Some(kinds) = crate::dig::artist_families_known(key) {
                        for (f, w) in kinds.into_iter().enumerate() {
                            if w > 0.0 {
                                lift_tag(self, &format!("family:{f}"), 0.10 * w);
                            }
                        }
                    }
                }
                2 => {
                    let tag = format!("crate:{key}");
                    if let Some(e) = self.tags.get_mut(&tag) {
                        let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), TAG_HALF_POS_DAYS, TAG_HALF_NEG_DAYS);
                        e.score = decayed.max(0.0);
                        e.cooldown_until = 0;
                        e.updated_at = now;
                    }
                    if let Some(cr) = crate::dig::by_name(key) {
                        lift_tag(self, &format!("family:{}", cr.family), 0.25);
                    }
                }
                0 => {
                    if let Some((artist, _)) = label.split_once(" - ") {
                        let norm = crate::lyrics::norm(artist);
                        if let Some(e) = self.artists.get_mut(&norm) {
                            let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
                            if decayed < 0.0 {
                                e.score = (decayed + 0.18).min(0.0);
                                e.updated_at = now;
                            }
                        }
                        if let Some(kinds) = crate::dig::artist_families_known(artist) {
                            for (f, w) in kinds.into_iter().enumerate() {
                                if w > 0.0 {
                                    lift_tag(self, &format!("family:{f}"), 0.10 * w);
                                }
                            }
                        }
                    }
                    let hits = crate::dig::families_in(label);
                    let total: f32 = hits.iter().sum();
                    if total > 0.0 {
                        for (f, h) in hits.into_iter().enumerate() {
                            if h > 0.0 {
                                lift_tag(self, &format!("family:{f}"), 0.12 * h / total);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Forgives one track or artist: resets negative affinity, cooldown, and skip counters,
    /// decaying any existing positive score before advancing `updated_at` so positive
    /// scores are never artificially inflated.
    pub fn forgive(&mut self, kind: CooledKind, key: &str, now: u64) -> bool {
        let (entry, half_pos, half_neg) = match kind {
            CooledKind::Track => (self.tracks.get_mut(key), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS),
            CooledKind::Artist => (self.artists.get_mut(key), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS),
        };
        let Some(e) = entry else { return false };
        let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), half_pos, half_neg);
        e.score = decayed.max(0.0);
        e.cooldown_until = 0;
        e.skips = 0;
        e.consecutive_skips = 0;
        e.last_skip_at = 0;
        e.updated_at = now;
        true
    }

    /// Resets all negative skip affinities & cooldowns across tracks, artists, and tags,
    /// decaying positive scores before advancing `updated_at` (never inflating them).
    /// Does NOT delete `skips.json` (preserving rollback safety).
    pub fn reset_skips(&mut self, now: u64) {
        let reset_map = |map: &mut HashMap<String, Affinity>, half_pos: f32, half_neg: f32| {
            for e in map.values_mut() {
                if e.score < 0.0 || e.cooldown_until > 0 || e.skips > 0 || e.consecutive_skips > 0 || e.last_skip_at > 0 {
                    let decayed = decay_score(e.score, now.saturating_sub(e.updated_at), half_pos, half_neg);
                    e.score = decayed.max(0.0);
                    e.cooldown_until = 0;
                    e.skips = 0;
                    e.consecutive_skips = 0;
                    e.last_skip_at = 0;
                    e.updated_at = now;
                }
            }
        };
        reset_map(&mut self.tracks, TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
        reset_map(&mut self.artists, ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
        reset_map(&mut self.tags, TAG_HALF_POS_DAYS, TAG_HALF_NEG_DAYS);
    }

    /// Tracks and artists currently cooled down or below `-0.25` affinity, excluding items
    /// explicitly in `"Not interested"` (`passed`) so they never leak into the `"Forgive"`
    /// drawer even after decaying above `-0.99`. Library tracks with only a gentle mood
    /// breather (`score >= 0` and `skips == 0`) are excluded.
    pub fn cooled_down_excluding(&self, now: u64, passed: &[(u8, String, String)]) -> Vec<CooledEntry> {
        let passed_artists: HashSet<&str> = passed.iter().filter(|(k, ..)| *k == 1).map(|(_, key, _)| key.as_str()).collect();
        let passed_songs: HashSet<&str> = passed.iter().filter(|(k, ..)| *k == crate::dig::SONG_AS_NAMED).map(|(_, key, _)| key.as_str()).collect();
        let mut out = Vec::new();
        for (key, a) in &self.tracks {
            if passed_songs.contains(key.as_str()) {
                continue;
            }
            let s = decay_score(a.score, now.saturating_sub(a.updated_at), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
            let active_cd = a.cooldown_until > now && (s < 0.0 || a.skips > 0);
            if active_cd || s < -0.25 {
                let label = self.labels.get(&format!("track:{key}")).cloned().unwrap_or_else(|| key.replace('|', " - "));
                let reason = format_reason(a.skips, s, a.cooldown_until, now, TRACK_HALF_NEG_DAYS);
                out.push(CooledEntry { kind: CooledKind::Track, key: key.clone(), label, reason, score: s, cooldown_until: a.cooldown_until, updated_at: a.updated_at });
            }
        }
        for (key, a) in &self.artists {
            if passed_artists.contains(key.as_str()) {
                continue;
            }
            let s = decay_score(a.score, now.saturating_sub(a.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
            let active_cd = a.cooldown_until > now && (s < 0.0 || a.skips > 0);
            if active_cd || s < -0.25 {
                let base = self.labels.get(&format!("artist:{key}")).cloned().unwrap_or_else(|| key.clone());
                let label = format!("{base} (Artist)");
                let reason = format_reason(a.skips, s, a.cooldown_until, now, ARTIST_HALF_NEG_DAYS);
                out.push(CooledEntry { kind: CooledKind::Artist, key: key.clone(), label, reason, score: s, cooldown_until: a.cooldown_until, updated_at: a.updated_at });
            }
        }
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then_with(|| a.score.total_cmp(&b.score)));
        out
    }

    /// Count of cooled-down items without building or sorting display entries.
    pub fn cooled_down_count_excluding(&self, now: u64, passed: &[(u8, String, String)]) -> usize {
        let passed_artists: HashSet<&str> = passed.iter().filter(|(k, ..)| *k == 1).map(|(_, key, _)| key.as_str()).collect();
        let passed_songs: HashSet<&str> = passed.iter().filter(|(k, ..)| *k == crate::dig::SONG_AS_NAMED).map(|(_, key, _)| key.as_str()).collect();
        let tracks = self
            .tracks
            .iter()
            .filter(|(key, a)| {
                if passed_songs.contains(key.as_str()) {
                    return false;
                }
                let s = decay_score(a.score, now.saturating_sub(a.updated_at), TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
                (a.cooldown_until > now && (s < 0.0 || a.skips > 0)) || s < -0.25
            })
            .count();
        let artists = self
            .artists
            .iter()
            .filter(|(key, a)| {
                if passed_artists.contains(key.as_str()) {
                    return false;
                }
                let s = decay_score(a.score, now.saturating_sub(a.updated_at), ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
                (a.cooldown_until > now && (s < 0.0 || a.skips > 0)) || s < -0.25
            })
            .count();
        tracks + artists
    }

    #[cfg(test)]
    pub fn cooled_down(&self, now: u64) -> Vec<CooledEntry> {
        self.cooled_down_excluding(now, &[])
    }

    /// One-time lazy bootstrap from existing `plays`, `taste_seed`, `skips.json`, and optional
    /// legacy `v2` family weights. Never deletes `skips.json`.
    pub fn migrate_from(
        plays: &[crate::stats::Play],
        seed_artists: &[(String, f32)],
        legacy_skips: &HashMap<String, (u32, u64)>,
        legacy_families: Option<(u64, [f32; 7])>,
        now: u64,
    ) -> Self {
        let mut model = Self::new();
        model.families = legacy_families;

        let mut track_acc: HashMap<String, (f32, u64, u16, String)> = HashMap::new();
        let mut artist_acc: HashMap<String, (f32, u64, u16, String)> = HashMap::new();

        for p in plays.iter().rev().take(2_500) {
            if p.ms < 30_000 {
                continue;
            }
            let w = p.weight();
            let elapsed = now.saturating_sub(p.at);
            let t = Track { uri: p.uri.clone(), name: p.name.clone(), artists: p.artist.clone(), album: p.album.clone(), duration_ms: p.dur, ..Default::default() };

            let tkey = song_key(&t);
            if valid_song_key(&tkey) {
                let dw = w * decay_score(1.0, elapsed, TRACK_HALF_POS_DAYS, TRACK_HALF_POS_DAYS);
                let e = track_acc.entry(tkey).or_insert((0.0, p.at, 0, track_display(&t)));
                e.0 += dw;
                e.1 = e.1.max(p.at);
                e.2 = e.2.saturating_add(1);
            }

            let akey = artist_key(&t);
            if !akey.is_empty() {
                let dw = w * decay_score(1.0, elapsed, ARTIST_HALF_POS_DAYS, ARTIST_HALF_POS_DAYS);
                let e = artist_acc.entry(akey).or_insert((0.0, p.at, 0, artist_display(&t)));
                e.0 += dw;
                e.1 = e.1.max(p.at);
                e.2 = e.2.saturating_add(1);
            }

            let sw = w * decay_score(1.0, elapsed, SOURCE_HALF_DAYS, SOURCE_HALF_DAYS);
            if crate::youtube::is_sound(&p.uri) {
                model.sources.soundcloud += sw;
            } else if crate::youtube::is_video(&p.uri) {
                model.sources.yt_upload += sw;
            } else {
                model.sources.record += sw;
            }
        }
        model.sources.updated_at = now;

        for (k, (acc, last_at, count, disp)) in track_acc {
            let score = (1.0 - (-acc / 4.0).exp()).clamp(0.0, 0.95);
            if score > 0.001 {
                model.tracks.insert(k.clone(), Affinity { score, updated_at: now.max(last_at), completions: count, ..Default::default() });
                if !disp.is_empty() {
                    model.labels.insert(format!("track:{k}"), disp);
                }
            }
        }

        for (k, (acc, last_at, count, disp)) in artist_acc {
            let score = (1.0 - (-acc / 12.0).exp()).clamp(0.0, 0.95);
            if score > 0.001 {
                model.artists.insert(k.clone(), Affinity { score, updated_at: now.max(last_at), completions: count, ..Default::default() });
                if !disp.is_empty() {
                    model.labels.insert(format!("artist:{k}"), disp);
                }
            }
        }

        for (name, say) in seed_artists.iter().take(60) {
            let k = crate::lyrics::norm(name);
            if k.is_empty() {
                continue;
            }
            let seeded = (say * 0.4).clamp(0.0, 0.4);
            let e = model.artists.entry(k.clone()).or_insert(Affinity { score: 0.0, updated_at: now, ..Default::default() });
            if seeded > e.score {
                e.score = seeded;
                e.updated_at = now;
            }
            model.labels.entry(format!("artist:{k}")).or_insert_with(|| name.clone());
        }

        // Convert legacy skips.json into soft decaying negative scores + 7d cooldown instead of 90d hard bans.
        let today = now / DAY_SECS;
        for (key, &(times, on)) in legacy_skips {
            if times == 0 {
                continue;
            }
            let age_days = today.saturating_sub(on) as f32;
            let decay = 2.0f32.powf(-age_days / TRACK_HALF_NEG_DAYS);
            if let Some(crate_name) = key.strip_prefix("crate|") {
                let s = (-0.15 * times as f32 * decay).clamp(-1.0, 0.0);
                model.tags.insert(format!("crate:{crate_name}"), Affinity { score: s, updated_at: now, skips: times.min(u16::MAX as u32) as u16, ..Default::default() });
            } else if times >= 3 && today <= on.saturating_add(90) {
                let s = (-0.75 * decay).clamp(-1.0, 0.0);
                model.tracks.insert(
                    key.clone(),
                    Affinity {
                        score: s,
                        updated_at: now,
                        cooldown_until: now + 7 * DAY_SECS,
                        skips: times.min(u16::MAX as u32) as u16,
                        consecutive_skips: times.min(255) as u8,
                        ..Default::default()
                    },
                );
            } else {
                let s = (-0.25 * times as f32 * decay).clamp(-1.0, 0.0);
                model.tracks.insert(
                    key.clone(),
                    Affinity {
                        score: s,
                        updated_at: now,
                        skips: times.min(u16::MAX as u32) as u16,
                        consecutive_skips: times.min(255) as u8,
                        ..Default::default()
                    },
                );
            }
        }

        model.evict_tracks();
        model.evict_artists();
        model.evict_tags();
        model
    }
}

fn format_reason(skips: u16, score: f32, cooldown_until: u64, now: u64, half_neg_days: f32) -> String {
    let prefix = if skips > 0 { format!("Skipped {skips}x") } else { "Stepped back".to_owned() };
    let cd_rem = cooldown_until.saturating_sub(now);
    let decay_rem = if score < -0.25 {
        let days = half_neg_days * ((-score) / 0.25).log2();
        (days.max(0.0) * DAY_SECS as f32).ceil() as u64
    } else {
        0
    };
    let rem = cd_rem.max(decay_rem);
    let recovers = if rem < HOUR_SECS {
        "recovers soon".to_owned()
    } else if rem < DAY_SECS {
        format!("recovers in {}h", rem.div_ceil(HOUR_SECS))
    } else {
        format!("recovers in {}d", rem.div_ceil(DAY_SECS))
    };
    format!("{prefix} · {recovers}")
}

// ---- Global persisted store (isolated per test run via `limits::tag().run`) ----

/// Distinct v3 taste model path (`taste-model.json`), kept separate from legacy v2
/// `taste.json` so rolling back via `Settings -> Older versions` never clobbers v3 data.
pub(crate) fn taste_file() -> PathBuf {
    #[cfg(test)]
    if crate::limits::tag().run != 0 {
        return crate::config::dir().join(format!("taste-model-{}.json", crate::limits::tag().run));
    }
    crate::config::dir().join("taste-model.json")
}

/// Legacy v2 daily families cache (`taste.json`), read during migration and kept updated
/// with the v2 `(day, 2u8, [f32; 7])` tuple for rollback compatibility.
pub(crate) fn legacy_families_file() -> PathBuf {
    #[cfg(test)]
    if crate::limits::tag().run != 0 {
        return crate::config::dir().join(format!("taste-{}.json", crate::limits::tag().run));
    }
    crate::config::dir().join("taste.json")
}

fn skips_file() -> PathBuf {
    crate::config::dir().join("skips.json")
}

static MODELS: OnceLock<RwLock<HashMap<PathBuf, TasteModel>>> = OnceLock::new();
static SAVE_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static MOOD: OnceLock<Mutex<SessionMood>> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct CooledCache {
    key: (PathBuf, u64, u64),
    count: Option<usize>,
    list: Option<Vec<CooledEntry>>,
}

static COOLED_CACHE: OnceLock<Mutex<CooledCache>> = OnceLock::new();

fn models() -> &'static RwLock<HashMap<PathBuf, TasteModel>> {
    MODELS.get_or_init(Default::default)
}

fn save_lock() -> &'static Mutex<()> {
    SAVE_LOCK.get_or_init(Default::default)
}

fn mood() -> &'static Mutex<SessionMood> {
    MOOD.get_or_init(Default::default)
}

fn cooled_cache() -> &'static Mutex<CooledCache> {
    COOLED_CACHE.get_or_init(Default::default)
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub fn bump_generation() {
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

fn read_legacy_families(path: &PathBuf) -> Option<(u64, [f32; 7])> {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<(u64, u8, [f32; 7])>(&b).ok())
        .filter(|k| k.1 == 2)
        .map(|(day, _, w)| (day, w))
}

fn save_legacy_families(path: &PathBuf, day: u64, weights: [f32; 7]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(&(day, 2u8, weights)) {
        let _ = crate::config::save(path, json);
    }
}

fn load_or_migrate(path: &PathBuf, legacy_path: &PathBuf, now: u64) -> TasteModel {
    if let Ok(bytes) = std::fs::read(path) {
        if let Ok(m) = serde_json::from_slice::<TasteModel>(&bytes) {
            if m.version == VERSION {
                return m;
            }
        }
    }
    // Migrate legacy v2 daily family weights `(day, 2u8, [f32; 7])` from `taste.json`
    // without overwriting or deleting `taste.json` or `skips.json`.
    let legacy_families = read_legacy_families(legacy_path);

    let plays = crate::stats::shared();
    let seed = crate::stats::taste_seed(60);
    // Do NOT read shared skips.json into isolated test runs (where `run != 0`).
    #[cfg(test)]
    let read_skips = crate::limits::tag().run == 0;
    #[cfg(not(test))]
    let read_skips = true;
    let legacy_skips: HashMap<String, (u32, u64)> = if read_skips {
        std::fs::read(skips_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    } else {
        HashMap::new()
    };

    let model = TasteModel::migrate_from(&plays, &seed, &legacy_skips, legacy_families, now);
    save_model(path, &model);
    model
}

fn save_model(path: &PathBuf, model: &TasteModel) {
    let _io = save_lock().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_vec(model) {
        let _ = crate::config::save(path, json);
    }
}

pub fn read<T>(f: impl FnOnce(&TasteModel) -> T) -> T {
    let path = taste_file();
    if let Some(m) = models().read().unwrap_or_else(|e| e.into_inner()).get(&path) {
        return f(m);
    }
    let loaded = load_or_migrate(&path, &legacy_families_file(), crate::now_secs());
    let mut guard = models().write().unwrap_or_else(|e| e.into_inner());
    // (In tests, many runs create distinct paths; cap cache size so memory stays tiny.)
    if guard.len() >= 16 {
        guard.clear();
    }
    let entry = guard.entry(path).or_insert(loaded);
    f(entry)
}

pub fn edit<T>(f: impl FnOnce(&mut TasteModel) -> T) -> T {
    let path = taste_file();
    let legacy_path = legacy_families_file();
    let now = crate::now_secs();
    // Ensure model is loaded BEFORE acquiring the write lock if absent, so disk I/O
    // never runs while holding the shared RwLock.
    if !models().read().unwrap_or_else(|e| e.into_inner()).contains_key(&path) {
        let loaded = load_or_migrate(&path, &legacy_path, now);
        let mut guard = models().write().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.entry(path.clone()).or_insert(loaded);
    }
    let (out, snapshot) = {
        let mut guard = models().write().unwrap_or_else(|e| e.into_inner());
        let model = guard.entry(path.clone()).or_insert_with(TasteModel::new);
        let out = f(model);
        let snapshot = model.clone();
        GENERATION.fetch_add(1, Ordering::Relaxed);
        (out, snapshot)
    };
    // RwLock is released BEFORE serializing & writing to disk!
    save_model(&path, &snapshot);
    out
}

/// Drops the in-memory cache for the current `taste_file()` (used in tests when writing fixtures).
#[cfg(test)]
pub fn invalidate_cache() {
    let path = taste_file();
    models().write().unwrap_or_else(|e| e.into_inner()).remove(&path);
    bump_generation();
}

// ---- Cross-platform library index (by URI AND normalized song_key) ----

static LIBRARY_GEN: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
struct LibraryCache {
    rev: u64,
    at: u64,
    uris: HashSet<String>,
    keys: HashSet<String>,
}

static LIBRARY_CACHE: OnceLock<RwLock<LibraryCache>> = OnceLock::new();

/// Signals that saved songs or playlist extras changed so the cross-platform library
/// index refreshes immediately on next check.
pub fn invalidate_library() {
    LIBRARY_GEN.fetch_add(1, Ordering::Relaxed);
}

fn note_library_track(uris: &mut HashSet<String>, keys: &mut HashSet<String>, t: &Track) {
    if !t.uri.is_empty() {
        uris.insert(t.uri.clone());
    }
    let k = song_key(t);
    if valid_song_key(&k) {
        keys.insert(k);
    }
}

fn build_library_index(now: u64, rev: u64) -> LibraryCache {
    let mut uris = crate::bank::in_library();
    let mut keys = HashSet::new();
    for t in crate::youtube::saved() {
        note_library_track(&mut uris, &mut keys, &t);
    }
    for t in crate::youtube::all_extras() {
        note_library_track(&mut uris, &mut keys, &t);
    }
    // `Nav::Liked` snapshot and any downloaded (`kept_pages`) snapshots.
    let mut pages = crate::config::load().kept_pages;
    if !pages.iter().any(|k| k == "liked") {
        pages.push("liked".to_owned());
    }
    for key in pages {
        let Some(file) = crate::snapshot_path(&key) else { continue };
        let Ok(raw) = std::fs::read_to_string(file) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) else { continue };
        let Some(tracks) = v["tracks"].as_array() else { continue };
        for item in tracks {
            if let Ok(t) = serde_json::from_value::<Track>(item.clone()) {
                note_library_track(&mut uris, &mut keys, &t);
            } else if let Some(uri) = item["uri"].as_str() {
                uris.insert(uri.to_owned());
            }
        }
    }
    LibraryCache { rev, at: now, uris, keys }
}

/// True if `t` (or any cross-platform copy of `t` with the same normalized `song_key`)
/// is in the listener's library (`youtube::saved()`, `Nav::Liked` snapshot,
/// `youtube::all_extras()`, or saved playlist pages).
pub fn in_library(t: &Track) -> bool {
    let rev = LIBRARY_GEN.load(Ordering::Relaxed);
    let now = crate::now_secs();
    let cache = LIBRARY_CACHE.get_or_init(Default::default);
    // In tests, always stay tight with `rev` (and refresh after 5s in production in case
    // a snapshot file updated on disk).
    let fresh = {
        let r = cache.read().unwrap_or_else(|e| e.into_inner());
        r.rev == rev && now.saturating_sub(r.at) < 5
    };
    if !fresh {
        let rebuilt = build_library_index(now, rev);
        *cache.write().unwrap_or_else(|e| e.into_inner()) = rebuilt;
    }
    let r = cache.read().unwrap_or_else(|e| e.into_inner());
    if !t.uri.is_empty() && r.uris.contains(&t.uri) {
        return true;
    }
    let k = song_key(t);
    valid_song_key(&k) && r.keys.contains(&k)
}

// ---- Public high-level API ----

pub fn multiplier(t: &Track, now: u64) -> f32 {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.multiplier_with(t, now, skip_mem))
}

pub fn scores_for(t: &Track, now: u64) -> (f32, f32, f32) {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.scores_for_with(t, now, skip_mem))
}

pub fn source_taste(now: u64) -> SourceTaste {
    read(|m| m.source_taste(now))
}

pub fn cooling(t: &Track, now: u64) -> bool {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.cooling(t, now, skip_mem))
}

pub fn rerank(list: &mut [Track], now: u64) {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.rerank_with(list, now, skip_mem));
}

pub fn skip_times(t: &Track) -> u32 {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.skip_times_for(t, crate::now_secs(), skip_mem))
}

pub fn crate_score(name: &str, now: u64) -> f32 {
    read(|m| m.crate_score(name, now))
}

pub fn upload_class_score(tag: &str, now: u64) -> f32 {
    read(|m| m.upload_class_score(tag, now))
}

pub fn family_attenuation(now: u64) -> [f32; 7] {
    let skip_mem = crate::dig::skip_memory_on();
    read(|m| m.family_attenuation_with(now, skip_mem))
}

pub fn cached_families() -> Option<(u64, [f32; 7])> {
    read(|m| m.families).or_else(|| read_legacy_families(&legacy_families_file()))
}

pub fn set_cached_families(day: u64, weights: [f32; 7]) {
    edit(|m| {
        m.families = Some((day, weights));
    });
    // Also keep legacy v2 `taste.json` up to date so rolling back via Older versions
    // keeps its daily family cache intact without touching `taste-model.json`.
    save_legacy_families(&legacy_families_file(), day, weights);
}

pub fn record_playback(t: &Track, heard_ms: u32, reason: LeaveReason, origin: Origin) {
    let in_lib = in_library(t);
    let skip_mem = crate::dig::skip_memory_on();
    let now = crate::now_secs();
    let mut mood_guard = mood().lock().unwrap_or_else(|e| e.into_inner());
    edit(|m| {
        m.record_playback(t, heard_ms, reason, origin, in_lib, skip_mem, now, &mut mood_guard);
    });
}

pub fn record_queue_remove(t: &Track) {
    let in_lib = in_library(t);
    let skip_mem = crate::dig::skip_memory_on();
    let now = crate::now_secs();
    edit(|m| {
        m.record_queue_remove(t, in_lib, skip_mem, now);
    });
}

pub fn record_like(t: &Track) {
    let now = crate::now_secs();
    edit(|m| m.record_like(t, now));
}

pub fn record_crate_like(name: &str) {
    let now = crate::now_secs();
    edit(|m| m.record_crate_like(name, now));
}

pub fn record_not_interested(kind: u8, key: &str, label: &str) {
    let now = crate::now_secs();
    edit(|m| m.record_not_interested(kind, key, label, now));
}

pub fn record_unpass(removed: &[(u8, String, String)]) {
    if removed.is_empty() {
        return;
    }
    let now = crate::now_secs();
    edit(|m| m.record_unpass(removed, now));
}

/// Cached O(1) count of cooled-down tracks & artists (excludes explicit `"Not interested"`),
/// invalidated whenever `generation()` changes or every 60 seconds.
pub fn cooled_down_count(now: u64) -> usize {
    let key = (taste_file(), generation(), now / 60);
    {
        let c = cooled_cache().lock().unwrap_or_else(|e| e.into_inner());
        if c.key == key {
            if let Some(n) = c.count {
                return n;
            }
        }
    }
    let passed = crate::dig::passed();
    let n = read(|m| m.cooled_down_count_excluding(now, &passed));
    let mut c = cooled_cache().lock().unwrap_or_else(|e| e.into_inner());
    if c.key != key {
        c.key = key;
        c.list = None;
    }
    c.count = Some(n);
    n
}

/// Cached sorted list of cooled-down tracks & artists (excludes explicit `"Not interested"`),
/// rebuilt & sorted ONLY when the Settings drawer is expanded and `generation()` or the
/// 60-second bucket changed.
pub fn cooled_down_cached(now: u64) -> Vec<CooledEntry> {
    let key = (taste_file(), generation(), now / 60);
    {
        let c = cooled_cache().lock().unwrap_or_else(|e| e.into_inner());
        if c.key == key {
            if let Some(list) = &c.list {
                return list.clone();
            }
        }
    }
    let passed = crate::dig::passed();
    let list = read(|m| m.cooled_down_excluding(now, &passed));
    let mut c = cooled_cache().lock().unwrap_or_else(|e| e.into_inner());
    c.key = key;
    c.count = Some(list.len());
    c.list = Some(list.clone());
    list
}

pub fn forgive(kind: CooledKind, key: &str) {
    let now = crate::now_secs();
    edit(|m| {
        m.forgive(kind, key, now);
    });
}

pub fn reset_skips() {
    let now = crate::now_secs();
    edit(|m| m.reset_skips(now));
}

/// Top artists ranked by decayed `Play::weight()` (60-day half-life) from `stats::shared()`,
/// enriched with `stats::taste_seed(limit)` at `0.4x` when recent listens are sparse (or for
/// cold-start/imported Spotify exports), falling back to `dig::history()` when < 20 plays.
/// Replaces the flat 600-play raw-`ms` cliff in `dig::heard_artists`.
pub fn top_artists(limit: usize) -> Vec<(String, f32)> {
    let plays = crate::stats::shared();
    let recent_listens: Vec<&crate::stats::Play> = plays.iter().rev().take(600).filter(|p| p.ms >= 30_000).collect();
    let all_listens: Vec<&crate::stats::Play> = plays.iter().rev().take(2_500).filter(|p| p.ms >= 30_000).collect();
    let now = crate::now_secs();

    if all_listens.len() < 20 {
        let mut tally: HashMap<String, (String, u32, f32)> = HashMap::new();
        for t in crate::dig::history().into_iter().take(300) {
            let Some(artist) = crate::dig::subject(&t).filter(|a| a.len() > 2) else { continue };
            let key = crate::lyrics::norm(&artist);
            let e = tally.entry(key).or_insert((artist, 0, 0.0));
            e.1 += 1;
            e.2 += 1.0;
        }
        let mut items: Vec<(String, f32)> = tally.into_values().filter(|(_, times, _)| *times >= 2).map(|(a, _, w)| (a, w)).collect();
        items.sort_by(|a, b| b.1.total_cmp(&a.1));
        items.truncate(limit);
        let most = items.first().map_or(1.0, |e| e.1).max(1e-6);
        let mut out: Vec<(String, f32)> = items.into_iter().map(|(a, w)| (a, (w / most).sqrt())).collect();
        for (artist, say) in crate::stats::taste_seed(limit) {
            if out.len() < limit && !out.iter().any(|(a, _)| crate::lyrics::norm(a) == crate::lyrics::norm(&artist)) {
                out.push((artist, say * 0.4));
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        return out;
    }

    // Anchor decay to the latest play if all timestamps are in the past (still respects real
    // elapsed time relative to `now`, while avoiding floating-point underflow on old fixtures).
    let anchor = all_listens.iter().map(|p| p.at).max().unwrap_or(now).max(now);
    let mut tally: HashMap<String, (String, u32, u64, f64)> = HashMap::new();
    for p in &all_listens {
        let t = Track { uri: p.uri.clone(), name: p.name.clone(), artists: p.artist.clone(), ..Default::default() };
        let Some(artist) = crate::dig::subject(&t).filter(|a| a.len() > 2) else { continue };
        let key = crate::lyrics::norm(&artist);
        let elapsed_days = anchor.saturating_sub(p.at) as f64 / DAY_SECS as f64;
        let dw = p.weight() as f64 * 2.0f64.powf(-elapsed_days / ARTIST_HALF_POS_DAYS as f64);
        let e = tally.entry(key).or_insert((artist, 0, 0, 0.0));
        e.1 += 1;
        e.2 += p.ms as u64;
        e.3 += dw;
    }
    let mut ranked: Vec<(String, f64)> = tally
        .into_values()
        .filter(|(_, times, ms, _)| *times >= 2 && *ms >= 300_000)
        .map(|(a, _, _, w)| (a, w))
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let most = ranked.first().map_or(1.0, |e| e.1);
    // Drop artists decayed to negligible noise (< 0.01% of top artist) so decade-old exports
    // don't linger once recent listening is rich.
    let mut out: Vec<(String, f32)> = ranked
        .into_iter()
        .filter(|(_, w)| most > 0.0 && (*w / most) >= 1e-4)
        .take(limit)
        .map(|(artist, w)| (artist, ((w / most) as f32).sqrt()))
        .collect();

    if recent_listens.len() < 600 {
        for (artist, say) in crate::stats::taste_seed(limit) {
            if out.len() < limit && !out.iter().any(|(a, _)| crate::lyrics::norm(a) == crate::lyrics::norm(&artist)) {
                out.push((artist, say * 0.4));
            }
        }
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_750_000_000;

    fn song(uri: &str, artist: &str, name: &str, dur_ms: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: artist.into(), duration_ms: dur_ms, ..Default::default() }
    }

    #[test]
    fn asymmetric_half_life_decay_fades_skips_faster_than_favorites() {
        // Track: H+ = 45d, H- = 21d.
        let pos_21d = decay_score(1.0, 21 * DAY_SECS, TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
        let neg_21d = decay_score(-1.0, 21 * DAY_SECS, TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
        assert!((neg_21d - (-0.5)).abs() < 1e-4, "negative half-life 21d: {neg_21d}");
        assert!(pos_21d > 0.70, "positive decays slower (45d): {pos_21d}");

        let pos_45d = decay_score(1.0, 45 * DAY_SECS, TRACK_HALF_POS_DAYS, TRACK_HALF_NEG_DAYS);
        assert!((pos_45d - 0.5).abs() < 1e-4, "positive half-life 45d: {pos_45d}");

        // Artist: H+ = 60d, H- = 30d.
        let a_neg = decay_score(-0.8, 30 * DAY_SECS, ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
        let a_pos = decay_score(0.8, 60 * DAY_SECS, ARTIST_HALF_POS_DAYS, ARTIST_HALF_NEG_DAYS);
        assert!((a_neg - (-0.4)).abs() < 1e-4);
        assert!((a_pos - 0.4).abs() < 1e-4);
    }

    #[test]
    fn mood_skip_burst_damper_protects_against_next_mashing() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let tracks: Vec<Track> = (0..4).map(|i| song(&format!("deezer:{i}"), &format!("Artist{i}"), &format!("Track{i}"), 200_000)).collect();

        // 4 rapid early skips within 15 seconds.
        for (i, t) in tracks.iter().enumerate() {
            model.record_playback(t, 5_000, LeaveReason::ManualNext, Origin::Neutral, false, true, NOW + i as u64 * 4, &mut mood);
        }
        let s0 = model.track_score(&tracks[0], NOW + 20);
        let s1 = model.track_score(&tracks[1], NOW + 20);
        let s2 = model.track_score(&tracks[2], NOW + 20);
        let s3 = model.track_score(&tracks[3], NOW + 20);

        // k=1,2 get full -0.32; k=3 gets 0.35x (-0.112); k=4 gets 0.15x (-0.048).
        assert!((s0 - (-0.32)).abs() < 1e-3, "k=1: {s0}");
        assert!((s1 - (-0.32)).abs() < 1e-3, "k=2: {s1}");
        assert!((s2 - (-0.112)).abs() < 1e-3, "k=3 damped: {s2}");
        assert!((s3 - (-0.048)).abs() < 1e-3, "k=4 heavily damped: {s3}");

        // k>=3 also gets a 4h session breather instead of 12h+ cooldown.
        let cd0 = model.tracks[&song_key(&tracks[0])].cooldown_until - NOW;
        let cd3 = model.tracks[&song_key(&tracks[3])].cooldown_until - (NOW + 12);
        assert_eq!(cd0, 12 * HOUR_SECS);
        assert_eq!(cd3, 4 * HOUR_SECS);
    }

    #[test]
    fn outro_skip_forgives_prior_skip_and_clears_cooldown() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let t = song("spotify:track:outro1", "SZA", "Snooze", 200_000);

        // Early skip puts it negative + on cooldown.
        model.record_playback(&t, 6_000, LeaveReason::ManualNext, Origin::Suggested, false, true, NOW, &mut mood);
        let after_skip = model.track_score(&t, NOW);
        assert!(after_skip < -0.3, "{after_skip}");
        assert!(model.track_cooldown(&t, NOW) < 0.1);

        // Later manual Next at 70% (outro skip, r = 0.70 >= 0.55) applies positive delta,
        // clears cooldown, and resets consecutive_skips.
        model.record_playback(&t, 140_000, LeaveReason::ManualNext, Origin::Neutral, false, true, NOW + 600, &mut mood);
        let after_outro = model.track_score(&t, NOW + 600);
        assert!(after_outro > after_skip, "outro listen lifts score: {after_skip} -> {after_outro}");
        assert_eq!(model.track_cooldown(&t, NOW + 600), 1.0, "cooldown cleared");
        assert_eq!(model.tracks[&song_key(&t)].consecutive_skips, 0);
    }

    #[test]
    fn repeat_loop_gives_strong_positive_boost_and_clears_negative_score() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let t = song("youtube:repeat00001", "Frank Ocean", "Nights", 300_000);

        model.record_playback(&t, 5_000, LeaveReason::ManualNext, Origin::Neutral, false, true, NOW, &mut mood);
        assert!(model.track_score(&t, NOW) < 0.0);

        model.record_playback(&t, 300_000, LeaveReason::RepeatLoop, Origin::Neutral, false, true, NOW + 300, &mut mood);
        let score = model.track_score(&t, NOW + 300);
        assert!((score - 0.55).abs() < 1e-3, "replay clears negative and adds +0.55: {score}");
        assert_eq!(model.track_cooldown(&t, NOW + 300), 1.0);
    }

    #[test]
    fn cross_platform_library_protection_guards_by_song_key() {
        let _ = std::fs::create_dir_all(crate::config::dir());
        let spotify = song("spotify:track:CrossPlatLib00000001", "Daft Punk", "Something About Us", 230_000);
        let deezer = song("deezer:99887766", "Daft Punk", "Something About Us", 230_000);
        let yt = song("youtube:CrossPlat01", "Daft Punk - Topic", "Daft Punk - Something About Us (Official Video)", 230_000);

        // Like the Spotify copy.
        crate::youtube::set_saved(&spotify, true);
        let in_lib_deezer = in_library(&deezer);
        let in_lib_yt = in_library(&yt);
        crate::youtube::set_saved(&spotify, false);

        assert!(in_lib_deezer, "Deezer copy matches liked Spotify track by normalized song_key");
        assert!(in_lib_yt, "YouTube copy matches liked Spotify track by normalized song_key");

        // Skipping the Deezer copy when in_library == true gives 0.0 negative score delta and
        // only a 6h -> 18h gentle mood breather, never appearing in cooled_down.
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        model.record_playback(&deezer, 5_000, LeaveReason::ManualNext, Origin::Suggested, true, true, NOW, &mut mood);
        assert_eq!(model.track_score(&spotify, NOW), 0.0);
        assert_eq!(model.artist_score_for(&spotify, NOW), 0.0);
        assert_eq!(model.tracks[&song_key(&deezer)].cooldown_until, NOW + 6 * HOUR_SECS);
        assert!(model.cooled_down(NOW).is_empty(), "liked song never listed as cooled down");

        // 2nd skip same day extends breather to 18h, still 0 negative delta.
        model.record_playback(&deezer, 5_000, LeaveReason::ManualNext, Origin::Suggested, true, true, NOW + 3600, &mut mood);
        assert_eq!(model.track_score(&spotify, NOW + 3600), 0.0);
        assert_eq!(model.tracks[&song_key(&deezer)].cooldown_until, NOW + 3600 + 18 * HOUR_SECS);
    }

    #[test]
    fn skip_memory_off_disables_skip_penalties_but_keeps_positive_listening() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let t = song("deezer:skipmem1", "Artist X", "Track Y", 200_000);

        // With skip_memory = false, early skips and queue removals do nothing.
        assert!(!model.record_playback(&t, 5_000, LeaveReason::ManualNext, Origin::Suggested, false, false, NOW, &mut mood));
        assert!(!model.record_queue_remove(&t, false, false, NOW));
        assert_eq!(model.track_score(&t, NOW), 0.0);
        assert_eq!(model.track_cooldown(&t, NOW), 1.0);

        // Positive full listen still works when skip_memory = false.
        assert!(model.record_playback(&t, 200_000, LeaveReason::AutoEnd, Origin::Neutral, false, false, NOW + 200, &mut mood));
        assert!(model.track_score(&t, NOW + 200) > 0.3);
    }

    #[test]
    fn lazy_migration_converts_skips_to_soft_cooldown_without_deleting_skips_json() {
        let dir = crate::config::dir();
        let _ = std::fs::create_dir_all(&dir);
        let skips_path = dir.join("skips-migration-test.json");
        let today = NOW / DAY_SECS;
        let mut legacy = HashMap::new();
        legacy.insert("artist|banned".to_owned(), (3u32, today));
        legacy.insert("artist|mild".to_owned(), (1u32, today));
        legacy.insert("crate|Phonk".to_owned(), (4u32, today));
        std::fs::write(&skips_path, serde_json::to_vec(&legacy).unwrap()).unwrap();

        let plays = vec![
            crate::stats::Play { at: NOW - 2 * DAY_SECS, ms: 200_000, uri: "spotify:track:fav1".into(), name: "Fav".into(), artist: "Loved Artist".into(), dur: 200_000, ..Default::default() },
        ];
        let model = TasteModel::migrate_from(&plays, &[("Old Fav".into(), 1.0)], &legacy, Some((today, [0.5; 7])), NOW);

        // Old 3-skip entry becomes soft negative score + 7d cooldown (not 90d hard ban).
        let banned = model.tracks.get("artist|banned").unwrap();
        assert!((banned.score - (-0.75)).abs() < 1e-3);
        assert_eq!(banned.cooldown_until, NOW + 7 * DAY_SECS);
        // Crate skip migrated to soft negative tag score.
        assert!(model.crate_score("Phonk", NOW) < -0.5);
        // Positive plays & taste_seed migrated.
        assert!(model.artist_score(&crate::lyrics::norm("Loved Artist"), NOW) > 0.0);
        assert!((model.artist_score(&crate::lyrics::norm("Old Fav"), NOW) - 0.4).abs() < 1e-3);
        // Legacy v2 families preserved.
        assert_eq!(model.families, Some((today, [0.5; 7])));
        // Original skips file untouched on disk for rollback safety.
        assert!(skips_path.exists());
        let _ = std::fs::remove_file(&skips_path);
    }

    #[test]
    fn forgive_clears_negative_affinity_and_cooldown_immediately() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let t = song("soundcloud:12345", "DJ Shadow", "Midnight", 220_000);

        model.record_playback(&t, 4_000, LeaveReason::ManualNext, Origin::Suggested, false, true, NOW, &mut mood);
        let cooled = model.cooled_down(NOW);
        assert_eq!(cooled.len(), 1);
        assert_eq!(cooled[0].kind, CooledKind::Track);
        assert!(cooled[0].reason.contains("Skipped 1x"), "{}", cooled[0].reason);
        assert!(model.multiplier(&t, NOW) < 0.1);

        // 1-click Forgive resets negative affinity & cooldown immediately.
        assert!(model.forgive(CooledKind::Track, &cooled[0].key, NOW + 10));
        assert_eq!(model.track_score(&t, NOW + 10), 0.0);
        assert_eq!(model.track_cooldown(&t, NOW + 10), 1.0);
        assert!(model.cooled_down(NOW + 10).is_empty());
    }

    #[test]
    fn queue_remove_on_suggested_track_applies_cooldown_and_modifier_penalty() {
        let mut model = TasteModel::new();
        let t = song("spotify:track:slowed1", "SZA", "Snooze (Slowed + Reverb)", 240_000);
        assert!(model.record_queue_remove(&t, false, true, NOW));
        assert!(model.track_score(&t, NOW) < -0.3);
        assert_eq!(model.tracks[&song_key(&t)].cooldown_until, NOW + 24 * HOUR_SECS);
        assert!(model.tag_score("modifier:slowed", NOW) < -0.2);
        assert!(model.tag_score("modifier:reverb", NOW) < -0.2);

        // Library-protected track gets 0 negative delta on queue remove.
        let lib = song("deezer:libremove1", "Sade", "Smooth Operator", 240_000);
        assert!(model.record_queue_remove(&lib, true, true, NOW));
        assert_eq!(model.track_score(&lib, NOW), 0.0);
        assert_eq!(model.tracks[&song_key(&lib)].cooldown_until, NOW + 6 * HOUR_SECS);
    }

    #[test]
    fn lru_eviction_handles_all_uri_and_key_formats_cleanly() {
        // Covers every key format per AGENTS-RULES.md: own:, deezer:, discogs:, soundcloud:, PL_, youtube:, spotify:track:.
        let mut model = TasteModel::new();
        let prefixes = ["own:list1", "deezer:100", "discogs:200", "soundcloud:300", "PL_abc123", "youtube:vid12345678", "spotify:track:sp123456"];
        for i in 0..(MAX_TRACKS + 20) {
            let prefix = prefixes[i % prefixes.len()];
            let t = song(&format!("{prefix}_{i}"), &format!("Band{i}"), &format!("Title{i}"), 180_000);
            let k = song_key(&t);
            let ts = NOW + i as u64;
            model.update_track(&k, &track_display(&t), ts, |e, _| e.score = 0.2);
        }
        assert_eq!(model.tracks.len(), MAX_TRACKS);
        // Oldest 20 evicted, newest retained.
        let oldest = song_key(&song("own:list1_0", "Band0", "Title0", 180_000));
        let newest = song_key(&song(&format!("{}_{}", prefixes[(MAX_TRACKS + 19) % prefixes.len()], MAX_TRACKS + 19), &format!("Band{}", MAX_TRACKS + 19), &format!("Title{}", MAX_TRACKS + 19), 180_000));
        assert!(!model.tracks.contains_key(&oldest));
        assert!(!model.labels.contains_key(&format!("track:{oldest}")));
        assert!(model.tracks.contains_key(&newest));
    }

    #[test]
    fn cooldown_ramps_linearly_after_deadline() {
        let end = NOW + 12 * HOUR_SECS;
        assert!((cooldown_multiplier(end, NOW) - 0.05).abs() < 1e-5);
        assert!((cooldown_multiplier(end, end) - 0.05).abs() < 1e-5);
        assert!((cooldown_multiplier(end, end + 12 * HOUR_SECS) - 0.525).abs() < 1e-4);
        assert!((cooldown_multiplier(end, end + DAY_SECS) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn offline_cut_and_accidental_under_1500ms_are_ignored() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let t = song("youtube:short000001", "Artist", "Song", 200_000);
        assert!(!model.record_playback(&t, 1_499, LeaveReason::ManualNext, Origin::Suggested, false, true, NOW, &mut mood));
        assert!(!model.record_playback(&t, 10_000, LeaveReason::OfflineCut, Origin::Suggested, false, true, NOW, &mut mood));
        assert!(!model.record_playback(&t, 10_000, LeaveReason::NotInterested, Origin::Suggested, false, true, NOW, &mut mood));
        assert_eq!(model.track_score(&t, NOW), 0.0);
        assert!(model.tracks.is_empty());
    }

    #[test]
    fn v3_persists_to_taste_model_json_leaving_v2_taste_json_intact_for_rollback() {
        let run = crate::dig::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let v3_path = taste_file();
            let v2_path = legacy_families_file();
            assert_ne!(v3_path, v2_path);
            assert!(v3_path.file_name().unwrap().to_string_lossy().starts_with("taste-model-"));
            assert!(v2_path.file_name().unwrap().to_string_lossy().starts_with("taste-"));

            // Seed a legacy v2 tuple in taste.json (as an older noobify build writes).
            let day = NOW / DAY_SECS;
            let legacy_w = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 1.0];
            std::fs::write(&v2_path, serde_json::to_vec(&(day, 2u8, legacy_w)).unwrap()).unwrap();
            invalidate_cache();

            // Mutating v3 writes taste-model.json while preserving the v2 tuple in taste.json.
            let t = song("deezer:rollback1", "Rollback Band", "Rollback Song", 200_000);
            record_like(&t);
            assert!(v3_path.exists());
            let v3_loaded: TasteModel = serde_json::from_slice(&std::fs::read(&v3_path).unwrap()).unwrap();
            assert_eq!(v3_loaded.version, VERSION);
            assert_eq!(v3_loaded.families, Some((day, legacy_w)));

            // Legacy taste.json is still a readable v2 tuple for older builds on rollback.
            let v2_loaded: (u64, u8, [f32; 7]) = serde_json::from_slice(&std::fs::read(&v2_path).unwrap()).unwrap();
            assert_eq!(v2_loaded, (day, 2u8, legacy_w));

            // Updating families writes BOTH v3 taste-model.json and v2 taste.json.
            let next_w = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            set_cached_families(day + 1, next_w);
            let v2_after: (u64, u8, [f32; 7]) = serde_json::from_slice(&std::fs::read(&v2_path).unwrap()).unwrap();
            assert_eq!(v2_after, (day + 1, 2u8, next_w));
            let v3_after: TasteModel = serde_json::from_slice(&std::fs::read(&v3_path).unwrap()).unwrap();
            assert_eq!(v3_after.version, VERSION);
            assert!(v3_after.tracks.contains_key(&song_key(&t)));

            let _ = std::fs::remove_file(&v3_path);
            let _ = std::fs::remove_file(&v2_path);
        });
    }

    #[test]
    fn skip_memory_off_immediately_stops_existing_skip_penalties_and_keeps_positive() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let skipped = song("deezer:sm_skip1", "Skip Artist", "Skip Track", 200_000);
        let loved = song("deezer:sm_love1", "Love Artist", "Love Track", 200_000);

        model.record_playback(&skipped, 4_000, LeaveReason::ManualNext, Origin::Suggested, false, true, NOW, &mut mood);
        model.record_like(&loved, NOW);

        // With skip_memory ON: skipped track is heavily penalized + cooled down.
        assert!(model.multiplier_with(&skipped, NOW, true) < 0.1);
        assert!(model.scores_for_with(&skipped, NOW, true).2 < 0.1);
        assert!(model.multiplier_with(&loved, NOW, true) > 1.3);

        // Toggle skip_memory OFF: existing skip penalties & cooldowns stop IMMEDIATELY!
        assert!((model.multiplier_with(&skipped, NOW, false) - 1.0).abs() < 1e-4, "no skip penalty when off");
        let (ts, as_, cd) = model.scores_for_with(&skipped, NOW, false);
        assert_eq!((ts, as_, cd), (0.0, 0.0, 1.0));
        // Positive affinity still boosts when skip_memory is OFF.
        assert!(model.multiplier_with(&loved, NOW, false) > 1.3);
        // Rerank with skip_memory OFF preserves original order between neutral & skipped.
        let neutral = song("deezer:sm_neutral", "Neutral Artist", "Neutral Track", 200_000);
        let mut list = vec![skipped.clone(), neutral.clone()];
        model.rerank_with(&mut list, NOW, false);
        assert_eq!(list[0].uri, skipped.uri);
    }

    #[test]
    fn not_interested_artist_never_leaks_into_forgive_drawer_and_unpass_clears_penalty() {
        let mut model = TasteModel::new();
        let key = crate::lyrics::norm("Blocked Artist");
        let passed = vec![(1u8, key.clone(), "Blocked Artist".to_owned())];
        model.record_not_interested(1, "Blocked Artist", "Blocked Artist", NOW);
        assert!((model.artist_score(&key, NOW) - (-1.0)).abs() < 1e-4);

        // Advance 15 days so decayed score is ~-0.707 (well above -0.99!): still NEVER leaks into Forgive drawer.
        let later = NOW + 15 * DAY_SECS;
        assert!(model.artist_score(&key, later) > -0.90);
        assert!(model.cooled_down_excluding(later, &passed).is_empty(), "passed artist must never leak into Forgive");
        assert_eq!(model.cooled_down_count_excluding(later, &passed), 0);

        // Taking back ("unpass") clears the mirrored -1.0 artist penalty immediately.
        model.record_unpass(&passed, later);
        assert_eq!(model.artist_score(&key, later), 0.0, "unpass must clear mirrored negative artist penalty");

        // End-to-end check through dig::pass -> cooled_down_cached -> dig::unpass.
        let run = crate::dig::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let name = "Unpass Audit Artist 91e2";
            let k = crate::lyrics::norm(name);
            let now = crate::now_secs();
            crate::dig::pass(1, name, name);
            assert!(read(|m| m.artist_score(&k, now)) < -0.9);
            assert!(!cooled_down_cached(now).iter().any(|e| e.key == k));
            crate::dig::unpass(Some(&k));
            assert_eq!(read(|m| m.artist_score(&k, now)), 0.0, "dig::unpass clears mirrored TasteModel artist penalty");
            let _ = std::fs::remove_file(taste_file());
        });
    }

    #[test]
    fn cooled_down_cache_tracks_generation_and_positive_scores_never_inflate_on_reset() {
        let run = crate::dig::counts::new_run();
        crate::limits::with_tag(crate::limits::Tag { run, ..Default::default() }, || {
            let _ = std::fs::create_dir_all(crate::config::dir());
            let now = crate::now_secs();
            let g0 = generation();
            let t = song("deezer:cache1", "Cache Band", "Cache Song", 200_000);
            let old_pos = song("deezer:pos1", "Pos Band", "Pos Song", 200_000);
            edit(|m| {
                // Positive track updated 45 days ago (+0.80 -> decayed to +0.40 now), with a skip counter.
                m.tracks.insert(
                    song_key(&old_pos),
                    Affinity { score: 0.80, updated_at: now - 45 * DAY_SECS, skips: 1, ..Default::default() },
                );
                let mut mood = SessionMood::default();
                m.record_playback(&t, 4_000, LeaveReason::ManualNext, Origin::Suggested, false, true, now, &mut mood);
            });
            let g1 = generation();
            assert!(g1 > g0);
            assert_eq!(cooled_down_count(now), 1);
            assert_eq!(cooled_down_cached(now).len(), 1);

            // Reset skips clears the skipped track AND decays (never inflates) the 45-day-old positive score.
            reset_skips();
            assert!(generation() > g1);
            assert_eq!(cooled_down_count(now), 0);
            assert!(cooled_down_cached(now).is_empty());
            let pos_after = read(|m| m.track_score(&old_pos, now));
            assert!((pos_after - 0.40).abs() < 0.02, "positive score must decay rather than inflate: {pos_after}");

            // Migration saturating_add guard against u64::MAX day values.
            let mut extreme = HashMap::new();
            extreme.insert("artist|extreme".to_owned(), (3u32, u64::MAX - 10));
            let migrated = TasteModel::migrate_from(&[], &[], &extreme, None, now);
            assert!(migrated.tracks.contains_key("artist|extreme"));

            let _ = std::fs::remove_file(taste_file());
        });
    }

    #[test]
    fn upload_class_tags_record_unreleased_vs_remix_independently() {
        let mut model = TasteModel::new();
        let mut mood = SessionMood::default();
        let now = 1_900_000_000;

        assert_eq!(model.upload_class_score("upload:unreleased", now), 0.0);
        assert_eq!(model.upload_class_score("upload:remix", now), 0.0);

        // Complete a SoundCloud leak and a local Ye leak track -> positive upload:unreleased, zero upload:remix.
        let sc_leak = song("soundcloud:leak1", "Ye", "Can U Be (Unreleased Leak)", 210_000);
        let local_leak = song("local:ye-v1", "Ye", "New Body (v1)", 200_000);
        model.record_playback(&sc_leak, 210_000, LeaveReason::AutoEnd, Origin::Neutral, false, true, now, &mut mood);
        model.record_playback(&local_leak, 200_000, LeaveReason::AutoEnd, Origin::Library, true, true, now + 10, &mut mood);

        let unrel = model.upload_class_score("upload:unreleased", now + 10);
        assert!(unrel > 0.25, "completing leaks should raise upload:unreleased: {unrel}");
        assert_eq!(model.upload_class_score("upload:remix", now + 10), 0.0, "leaks must not affect upload:remix");

        // Skip and queue-remove SoundCloud remixes -> negative upload:remix, upload:unreleased unchanged.
        let remix1 = song("soundcloud:rmx1", "Ye", "Flashing Lights (Club Remix)", 220_000);
        let remix2 = song("soundcloud:rmx2", "Ye", "Runaway (DJ Flip)", 220_000);
        model.record_playback(&remix1, 4_000, LeaveReason::ManualNext, Origin::Suggested, false, true, now + 20, &mut mood);
        model.record_queue_remove(&remix2, false, true, now + 30);

        assert!(model.upload_class_score("upload:remix", now + 30) < -0.25);
        assert!((model.upload_class_score("upload:unreleased", now + 30) - unrel).abs() < 1e-4, "skipping remixes must not touch upload:unreleased");

        // Plain studio records, plain local tracks, and plain YouTube plays do NOT pollute upload:underground.
        let studio = song("spotify:track:s99", "Ye", "Flashing Lights", 237_000);
        let plain_local = song("local:plain1", "Ye", "Flashing Lights", 237_000);
        let plain_yt = song("youtube:plainvid001", "Ye", "Flashing Lights", 237_000);
        model.record_playback(&studio, 237_000, LeaveReason::AutoEnd, Origin::Neutral, false, true, now + 40, &mut mood);
        model.record_playback(&plain_local, 237_000, LeaveReason::AutoEnd, Origin::Library, true, true, now + 50, &mut mood);
        model.record_playback(&plain_yt, 237_000, LeaveReason::AutoEnd, Origin::Neutral, false, true, now + 55, &mut mood);
        assert_eq!(model.upload_class_score("upload:underground", now + 55), 0.0, "plain YouTube plays must not pollute upload:underground");
        assert_eq!(model.upload_class_score("upload:live", now + 55), 0.0);

        // Plain SoundCloud plays DO record upload:underground.
        let sc_orig = song("soundcloud:orig1", "Indie", "Night Drive", 210_000);
        model.record_playback(&sc_orig, 210_000, LeaveReason::AutoEnd, Origin::Neutral, false, true, now + 60, &mut mood);
        assert!(model.upload_class_score("upload:underground", now + 60) > 0.10);

        // Decays smoothly over 45 days (positive half-life) and keeps schema version 3.
        let decayed = model.upload_class_score("upload:unreleased", now + 10 + 45 * DAY_SECS);
        assert!((decayed - unrel * 0.5).abs() < 0.02, "expected half-life decay: {decayed} vs {}", unrel * 0.5);
        let json = serde_json::to_vec(&model).unwrap();
        let reloaded: TasteModel = serde_json::from_slice(&json).unwrap();
        assert_eq!(reloaded.version, VERSION);
        assert!((reloaded.upload_class_score("upload:unreleased", now + 10) - unrel).abs() < 1e-5);
    }
}
