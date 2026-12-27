//! How a playlist's songs run into each other when it is played as a mix: a way of
//! handing over (and how long) for the whole list, and for any two songs in it, one
//! after the other. Kept beside the lists, in `transitions.json`, never in them: the
//! same for the listener's own playlists, Spotify's, imported ones, folders and the
//! liked songs, and a list's own file is never written for it.
//!
//! A seam is known by the two songs either side of it (by uri), so it stays with them
//! when songs are put in, taken out or moved; where the same song is in a list twice,
//! the place of the first of the two (`from_slot`) tells its seams apart.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The longest hand-over (s), as Settings' crossfade.
pub const MAX_FADE_SECS: u8 = crate::player::CROSSFADE_MAX_SECS;

/// The most a song may be left early by, or the next started into (ms).
pub const MAX_TRIM_MS: u32 = 30_000;

/// A list's own way given without a length: this long (s).
pub const DEFAULT_FADE_SECS: u8 = 6;

/// How one song hands over to the next (see `output::TransitionSpec`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TransitionMode {
    /// Each fades into the other along an equal-power curve (as Settings' crossfade).
    #[default]
    Fade,
    /// The next song's highs come in over this one's; halfway, the basses swap; then
    /// this one's highs go. Two kick drums never play at once.
    BassSwap,
    /// Both play at full: this one holds on as the next comes in quickly, and only
    /// then goes.
    Overlap,
    /// The next song rises in bright and thin, filling out to its full sound as this
    /// one dips away under it.
    Rise,
    /// No blend: a clean cut from one to the next.
    HardCut,
    /// Auto (DJ): the way, length and cues chosen per pair of songs by their readings
    /// (see `analyze::auto_plan`), beat on beat where they can be; a smooth fade where
    /// either isn't read yet. Never a seam's own (the editor makes those by hand), and
    /// never heard as itself: the player resolves it to one of the others first.
    Auto,
}

impl TransitionMode {
    /// As the seam editor lists them.
    pub const ALL: [TransitionMode; 5] = [TransitionMode::Fade, TransitionMode::BassSwap, TransitionMode::Overlap, TransitionMode::Rise, TransitionMode::HardCut];

    pub fn name(self) -> &'static str {
        match self {
            TransitionMode::Fade => "Fade",
            TransitionMode::BassSwap => "Bass Swap",
            TransitionMode::Overlap => "Overlap",
            TransitionMode::Rise => "Rise",
            TransitionMode::HardCut => "No blend",
            TransitionMode::Auto => "Auto (DJ)",
        }
    }

    /// What it does, in a line (the editor's hint).
    pub fn hint(self) -> &'static str {
        match self {
            TransitionMode::Fade => "A smooth equal-power crossfade, as Settings' crossfade",
            TransitionMode::BassSwap => "The next song's highs come in first, the basses swap halfway, so two kicks never clash",
            TransitionMode::Overlap => "Both play at full: this song holds on while the next comes in fast",
            TransitionMode::Rise => "The next song sweeps in bright and thin, filling out as this one dips away",
            TransitionMode::HardCut => "A clean cut, no blend (Exit early and Start next at still apply)",
            TransitionMode::Auto => "Picks the blend, its length and the beat it starts on for each pair of songs, gliding their tempos together",
        }
    }

    /// As it is kept in the file (and named to a listening party: see `along::PartyMixCue`).
    pub(crate) fn key(self) -> &'static str {
        match self {
            TransitionMode::Fade => "fade",
            TransitionMode::BassSwap => "bass_swap",
            TransitionMode::Overlap => "overlap",
            TransitionMode::Rise => "rise",
            TransitionMode::HardCut => "hard_cut",
            TransitionMode::Auto => "auto",
        }
    }

    /// From the file: one a later noobify kept that this one doesn't know is a fade.
    /// (An older one reads `auto` so too: a smooth fade.)
    pub(crate) fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().chain([TransitionMode::Auto]).find(|m| m.key() == key).unwrap_or_default()
    }

    /// As heard: Auto (DJ), not resolved to a way to blend by, is a fade.
    pub fn heard(self) -> Self {
        if self == TransitionMode::Auto { TransitionMode::Fade } else { self }
    }
}

impl Serialize for TransitionMode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.key())
    }
}

impl<'de> Deserialize<'de> for TransitionMode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(Self::from_key(&String::deserialize(d)?))
    }
}

/// One seam made by hand: from the song `from_uri` into `to_uri`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TransitionEdge {
    pub from_uri: String,
    pub to_uri: String,
    /// Where the first song is in the list (from 0), kept only where the same song is
    /// in it more than once: which of its seams this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_slot: Option<usize>,
    pub mode: TransitionMode,
    /// How long the two blend (s, up to `MAX_FADE_SECS`; none for a hard cut).
    pub fade_secs: u8,
    /// The first song left this long before its end (ms).
    pub out_trim_ms: u32,
    /// The next song started this far in (ms).
    pub in_offset_ms: u32,
}

impl TransitionEdge {
    /// Within what can be done: lengths kept to their limits, a hard cut no blend.
    pub fn sane(mut self) -> Self {
        self.fade_secs = if self.mode == TransitionMode::HardCut { 0 } else { self.fade_secs.min(MAX_FADE_SECS) };
        self.out_trim_ms = self.out_trim_ms.min(MAX_TRIM_MS);
        self.in_offset_ms = self.in_offset_ms.min(MAX_TRIM_MS);
        self
    }

    fn is(&self, from: &str, to: &str, slot: Option<usize>) -> bool {
        self.from_uri == from && self.to_uri == to && self.from_slot == slot
    }

    /// Whether it does anything at all (a fade of no length with nothing trimmed does not).
    pub fn acts(&self) -> bool {
        self.fade_secs > 0 || self.out_trim_ms > 0 || self.in_offset_ms > 0 || self.mode == TransitionMode::HardCut
    }
}

/// A playlist's mix: whether it is on, its own way between any two songs, and the seams
/// made by hand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistMix {
    /// Mix is on for the list (its seams shown, and played).
    pub enabled: bool,
    /// The list's own way between songs; none: Settings' crossfade.
    pub default_mode: Option<TransitionMode>,
    /// How long, for the list's own way (s; none: `DEFAULT_FADE_SECS`).
    pub default_fade_secs: Option<u8>,
    pub edges: Vec<TransitionEdge>,
}

impl PlaylistMix {
    /// The list's own way, as a seam between `from` and `to`; none when it plays by
    /// Settings' crossfade.
    fn default_edge(&self, from: &str, to: &str) -> Option<TransitionEdge> {
        if self.default_mode.is_none() && self.default_fade_secs.is_none() {
            return None;
        }
        // (No way kept: Settings' crossfade's.)
        let mode = self.default_mode.unwrap_or_else(crate::player::crossfade_mode);
        // (No length kept, or none at all, a blend's own: a cut keeps none.)
        let fade_secs = self.default_fade_secs.filter(|&s| s > 0).unwrap_or(DEFAULT_FADE_SECS);
        Some(TransitionEdge { from_uri: from.to_owned(), to_uri: to.to_owned(), from_slot: None, mode, fade_secs, out_trim_ms: 0, in_offset_ms: 0 }.sane())
    }

    /// The seam made by hand from `from` into `to`, at `slot` if one is kept there, else
    /// any between the two.
    pub fn edge(&self, from: &str, to: &str, slot: Option<usize>) -> Option<&TransitionEdge> {
        slot.and_then(|at| self.edges.iter().find(|e| e.is(from, to, Some(at)))).or_else(|| self.edges.iter().find(|e| e.from_uri == from && e.to_uri == to))
    }

    /// How the song `from` (at `slot` in the list) hands over to `to`: the seam made by
    /// hand, else the list's own way. None (Settings' crossfade) while Mix is off.
    pub fn resolve(&self, from: &str, to: &str, slot: Option<usize>) -> Option<TransitionEdge> {
        if !self.enabled {
            return None;
        }
        self.edge(from, to, slot).cloned().map(TransitionEdge::sane).or_else(|| self.default_edge(from, to))
    }

    /// How `from` hands over to `to` played shuffled: the list's own way only (a seam
    /// made by hand is for the two played one after the other, as the list has them).
    /// None (Settings' crossfade) while Mix is off, or the list keeps no way of its own.
    pub fn resolve_default(&self, from: &str, to: &str) -> Option<TransitionEdge> {
        if !self.enabled {
            return None;
        }
        self.default_edge(from, to)
    }

    /// Whether anything is made by hand here (the list's own way, or a seam).
    pub fn custom(&self) -> bool {
        self.default_mode.is_some() || self.default_fade_secs.is_some() || !self.edges.is_empty()
    }

    /// What it is, in a few words, as a shared list's page says it: "Mix · Bass Swap 6s",
    /// "Mix · 3 custom seams", or both.
    pub fn summary(&self) -> String {
        let seams = self.edges.len();
        let seams = (seams > 0).then(|| format!("{seams} custom seam{}", if seams == 1 { "" } else { "s" }));
        let way = self.default_mode.map(|m| match m {
            TransitionMode::HardCut | TransitionMode::Auto => m.name().to_owned(),
            _ => format!("{} {}s", m.name(), self.default_fade_secs.filter(|&s| s > 0).unwrap_or(DEFAULT_FADE_SECS).min(MAX_FADE_SECS)),
        });
        match (way, seams) {
            (Some(way), Some(seams)) => format!("Mix \u{b7} {way} + {seams}"),
            (Some(one), None) | (None, Some(one)) => format!("Mix \u{b7} {one}"),
            (None, None) => "Mix".to_owned(),
        }
    }

    /// Within what can be done: the list's own length as `set_default` keeps it, and
    /// only seams that do something, each kept to its limits.
    fn sane(mut self) -> Self {
        self.default_fade_secs = default_fade(self.default_mode, self.default_fade_secs);
        self.edges = self.edges.into_iter().map(TransitionEdge::sane).filter(TransitionEdge::acts).collect();
        self
    }
}

/// Every list's mix, by the list's id (see `list_id`).
pub type TransitionStore = HashMap<String, PlaylistMix>;

fn file() -> std::path::PathBuf {
    crate::config::dir().join("transitions.json")
}

static MIXES: crate::store::Store<TransitionStore> = crate::store::Store::new(file, "your playlists' mixes");

/// The mixes of lists opened but not kept (a shared list, by its `shared-list:<id>`),
/// as their sharer played them: played by while open, never written anywhere.
static EPHEMERAL: std::sync::LazyLock<std::sync::Mutex<TransitionStore>> = std::sync::LazyLock::new(Default::default);

/// The id a list's mix is kept under, for the lists that keep one: a playlist (the
/// listener's own, Spotify's, imported, a folder's) by its id, and the liked songs; and
/// a shared list opened from its link (its mix only held, see `set_ephemeral`).
pub fn list_id(kind: crate::Kind, card_id: &str) -> Option<String> {
    match kind {
        crate::Kind::Playlist if !card_id.is_empty() => Some(card_id.to_owned()),
        crate::Kind::Liked => Some("liked".to_owned()),
        crate::Kind::YtList if card_id.starts_with(crate::SHARED_LIST) => Some(card_id.to_owned()),
        _ => None,
    }
}

/// The list a queued song was played from, as `list_id` has it.
pub fn list_of(from: Option<&crate::jump::Source>) -> Option<String> {
    from.and_then(|f| list_id(f.kind, &f.card.id))
}

/// The list's mix: as kept, else as held for a list opened but not kept (see
/// `set_ephemeral`); none if neither.
fn find(list: &str) -> Option<PlaylistMix> {
    MIXES.read(|all| all.get(list).cloned()).or_else(|| crate::lock(&*EPHEMERAL).get(list).cloned())
}

/// The list's mix as kept (off, nothing made, if none).
pub fn mix(list: &str) -> PlaylistMix {
    find(list).unwrap_or_default()
}

/// How the song `from` (at `slot`) hands over to `to` in the list (see `PlaylistMix::resolve`).
pub fn resolve(list: &str, from: &str, to: &str, slot: Option<usize>) -> Option<TransitionEdge> {
    find(list).and_then(|m| m.resolve(from, to, slot))
}

/// How `from` hands over to `to` in the list played shuffled (see
/// `PlaylistMix::resolve_default`).
pub fn resolve_default(list: &str, from: &str, to: &str) -> Option<TransitionEdge> {
    find(list).and_then(|m| m.resolve_default(from, to))
}

/// Holds `mix` for a list opened but not kept (a shared list), to play by while it is
/// open; none forgets it. Never written: `transitions.json` and Home know nothing of it.
pub fn set_ephemeral(list: &str, mix: Option<PlaylistMix>) {
    let changed = {
        let mut held = crate::lock(&*EPHEMERAL);
        match mix {
            Some(mix) => held.insert(list.to_owned(), mix.clone()).as_ref() != Some(&mix),
            None => held.remove(list).is_some(),
        }
    };
    if changed {
        crate::player::mix_changed();
    }
}

/// Keeps `mix` as the list's own (a shared list saved to the library): on, within what
/// can be done, in place of anything kept for it before.
pub fn import_mix(list: &str, mut mix: PlaylistMix) {
    mix.enabled = true;
    let mix = mix.sane();
    change(list, |m| *m = mix);
}

/// The song `old` in the list is `new` now (one known by name, found): its seams go
/// with it. One already made for the found song between the same two stays as it is.
pub fn rekey_uri(list: &str, old: &str, new: &str) {
    if old == new {
        return;
    }
    change(list, |m| {
        let (moved, mut kept): (Vec<TransitionEdge>, Vec<TransitionEdge>) = m.edges.drain(..).partition(|e| e.from_uri == old || e.to_uri == old);
        for mut e in moved {
            if e.from_uri == old {
                e.from_uri = new.to_owned();
            }
            if e.to_uri == old {
                e.to_uri = new.to_owned();
            }
            if !kept.iter().any(|k| k.is(&e.from_uri, &e.to_uri, e.from_slot)) {
                kept.push(e);
            }
        }
        m.edges = kept;
    });
}

/// Changes the list's mix, and tells the player (the song playing may be at a seam
/// changed). A mix left as it always was is not kept.
fn change(list: &str, f: impl FnOnce(&mut PlaylistMix)) {
    let changed = MIXES.edit_if(|all| {
        let was = all.get(list).cloned().unwrap_or_default();
        let mut now = was.clone();
        f(&mut now);
        let changed = now != was;
        if now == PlaylistMix::default() {
            all.remove(list);
        } else {
            all.insert(list.to_owned(), now);
        }
        (changed, changed)
    });
    if changed == Some(true) {
        crate::player::mix_changed();
    }
}

/// Mix on or off for the list (what was made for it is kept either way).
pub fn set_enabled(list: &str, on: bool) {
    change(list, |m| m.enabled = on);
}

/// The list's own way between songs (none: Settings' crossfade).
pub fn set_default(list: &str, mode: Option<TransitionMode>, fade_secs: Option<u8>) {
    let fade_secs = default_fade(mode, fade_secs);
    change(list, |m| (m.default_mode, m.default_fade_secs) = (mode, fade_secs));
}

/// How long the list's own way blends, as kept: none for a hard cut (it has no blend,
/// and a 0 kept would leave the next way picked blending for no time at all), nor for
/// no length; else within `MAX_FADE_SECS`.
fn default_fade(mode: Option<TransitionMode>, fade_secs: Option<u8>) -> Option<u8> {
    if mode == Some(TransitionMode::HardCut) {
        return None;
    }
    fade_secs.filter(|&s| s > 0).map(|s| s.min(MAX_FADE_SECS))
}

/// Keeps a seam made by hand, in place of any kept for the same two songs at the same slot.
pub fn set_edge(list: &str, edge: TransitionEdge) {
    let edge = edge.sane();
    change(list, |m| match m.edges.iter_mut().find(|e| e.is(&edge.from_uri, &edge.to_uri, edge.from_slot)) {
        Some(kept) => *kept = edge,
        None => m.edges.push(edge),
    });
}

/// The seam between the two songs (at `slot`) goes back to the list's own way.
pub fn reset_edge(list: &str, from: &str, to: &str, slot: Option<usize>) {
    change(list, |m| m.edges.retain(|e| !e.is(from, to, slot)));
}

/// Every seam made by hand, and the list's own way, gone (Mix stays as it is).
pub fn clear(list: &str) {
    change(list, |m| {
        m.edges.clear();
        m.default_mode = None;
        m.default_fade_secs = None;
    });
}

/// Where the seam after the song at `row` (of `uris`, the list as played) is kept: its
/// place, only where that song is in the list more than once.
pub fn slot_for(uris: &[&str], row: usize) -> Option<usize> {
    let uri = uris.get(row)?;
    (uris.iter().filter(|u| *u == uri).count() > 1).then_some(row)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edge(from: &str, to: &str, slot: Option<usize>, mode: TransitionMode, secs: u8) -> TransitionEdge {
        TransitionEdge { from_uri: from.into(), to_uri: to.into(), from_slot: slot, mode, fade_secs: secs, ..Default::default() }
    }

    /// What older (and newer) noobifys wrote still reads: fields not there take their
    /// defaults, ways not known are a fade, and a seam without a slot is written so.
    #[test]
    fn older_and_newer_files_read() {
        let old: TransitionStore = serde_json::from_str(r#"{"p1":{"edges":[{"from_uri":"a","to_uri":"b"}]},"p2":{}}"#).unwrap();
        assert_eq!(old["p1"].edges[0], TransitionEdge { from_uri: "a".into(), to_uri: "b".into(), ..Default::default() });
        assert!(!old["p1"].enabled && old["p2"] == PlaylistMix::default());
        let newer: TransitionStore = serde_json::from_str(r#"{"p":{"enabled":true,"default_mode":"spin_back","later":1,"edges":[{"from_uri":"a","to_uri":"b","mode":"bass_swap","fade_secs":8,"what":2}]}}"#).unwrap();
        assert_eq!(newer["p"].default_mode, Some(TransitionMode::Fade));
        assert_eq!(newer["p"].edges[0].mode, TransitionMode::BassSwap);
        let written = serde_json::to_string(&edge("a", "b", None, TransitionMode::HardCut, 0)).unwrap();
        assert!(!written.contains("from_slot") && written.contains("\"hard_cut\""), "{written}");
        for m in TransitionMode::ALL {
            assert_eq!(serde_json::from_str::<TransitionMode>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
        }
    }

    /// A seam is found by both songs and, where the same song is in the list twice, by
    /// its place; then by the two songs anywhere; then the list's own way; and nothing
    /// at all while Mix is off.
    #[test]
    fn a_seam_is_found_by_its_songs_and_their_place() {
        let mut m = PlaylistMix { enabled: true, ..Default::default() };
        m.edges.push(edge("a", "b", Some(0), TransitionMode::BassSwap, 8));
        m.edges.push(edge("a", "b", Some(4), TransitionMode::Rise, 4));
        m.edges.push(edge("c", "d", None, TransitionMode::Overlap, 5));
        assert_eq!(m.resolve("a", "b", Some(4)).unwrap().mode, TransitionMode::Rise);
        assert_eq!(m.resolve("a", "b", Some(0)).unwrap().mode, TransitionMode::BassSwap);
        // (A place since moved: the seam between the two songs, wherever.)
        assert_eq!(m.resolve("a", "b", Some(9)).unwrap().mode, TransitionMode::BassSwap);
        assert_eq!(m.resolve("c", "d", Some(7)).unwrap().fade_secs, 5);
        // Nothing made for these two, nor for the list: Settings' crossfade.
        assert_eq!(m.resolve("b", "c", None), None);
        m.default_mode = Some(TransitionMode::Rise);
        let own = m.resolve("b", "c", None).unwrap();
        assert_eq!((own.mode, own.fade_secs, own.from_uri.as_str(), own.to_uri.as_str()), (TransitionMode::Rise, DEFAULT_FADE_SECS, "b", "c"));
        m.default_fade_secs = Some(3);
        assert_eq!(m.resolve("b", "c", None).unwrap().fade_secs, 3);
        m.enabled = false;
        assert_eq!(m.resolve("a", "b", Some(0)), None);
        assert_eq!(m.resolve("b", "c", None), None);
    }

    /// Shuffled, a list plays by its own way between any two songs: a seam made by
    /// hand (for two songs one after the other) isn't used, and with no way of its own
    /// ("Use global"), or Mix off, it plays by Settings' crossfade.
    #[test]
    fn shuffled_a_list_plays_by_its_own_way() {
        let mut m = PlaylistMix { enabled: true, default_mode: Some(TransitionMode::BassSwap), default_fade_secs: Some(6), ..Default::default() };
        m.edges.push(edge("a", "b", None, TransitionMode::Overlap, 3));
        assert_eq!(m.resolve("a", "b", None).unwrap().mode, TransitionMode::Overlap);
        let own = m.resolve_default("a", "b").unwrap();
        assert_eq!((own.mode, own.fade_secs, own.from_uri.as_str(), own.to_uri.as_str()), (TransitionMode::BassSwap, 6, "a", "b"));
        m.enabled = false;
        assert_eq!(m.resolve_default("a", "b"), None);
        let global = PlaylistMix { enabled: true, default_mode: None, default_fade_secs: None, edges: vec![edge("a", "b", None, TransitionMode::Rise, 4)] };
        assert_eq!(global.resolve_default("a", "b"), None, "Use global: Settings' crossfade");
        assert_eq!(global.resolve_default("x", "y"), None);
    }

    /// The list's own way switched from a blend to a hard cut and on to another blend
    /// blends for its usual length: the cut keeps no length of its own, and a 0 kept
    /// before (by an older build) reads as none.
    #[test]
    fn a_hard_cut_between_blends_leaves_no_blend_of_no_length() {
        use crate::player::{seam_plan, CrossfadeBars};
        let mut m = PlaylistMix { enabled: true, ..Default::default() };
        let pick = |m: &mut PlaylistMix, mode: TransitionMode| {
            let secs = default_fade(Some(mode), m.default_fade_secs);
            (m.default_mode, m.default_fade_secs) = (Some(mode), secs);
        };
        pick(&mut m, TransitionMode::BassSwap);
        m.default_fade_secs = default_fade(Some(TransitionMode::BassSwap), Some(8));
        assert_eq!(m.default_fade_secs, Some(8));
        pick(&mut m, TransitionMode::HardCut);
        assert_eq!(m.default_fade_secs, None);
        assert_eq!(m.resolve("a", "b", None).unwrap().fade_secs, 0);
        pick(&mut m, TransitionMode::Rise);
        let own = m.resolve("a", "b", None).unwrap();
        assert_eq!((own.mode, own.fade_secs), (TransitionMode::Rise, DEFAULT_FADE_SECS));
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, CrossfadeBars::default(), Some(&own)).expect("a blend, not nothing");
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::Rise, DEFAULT_FADE_SECS as u32 * 1000));
        // (A 0 kept by an older build, under a blend: its usual length.)
        m.default_fade_secs = Some(0);
        assert_eq!(m.resolve("a", "b", None).unwrap().fade_secs, DEFAULT_FADE_SECS);
        assert_eq!(default_fade(Some(TransitionMode::Rise), Some(0)), None);
        assert_eq!(default_fade(Some(TransitionMode::Rise), Some(200)), Some(MAX_FADE_SECS));
        assert_eq!(default_fade(None, Some(4)), Some(4));
    }

    /// Seams stay with their songs as songs are put in and moved, and a slot is only
    /// kept for a song that is in the list more than once.
    #[test]
    fn seams_stay_with_their_songs_through_changes() {
        let mut m = PlaylistMix { enabled: true, ..Default::default() };
        let list = ["a", "b", "a", "c"];
        assert_eq!(slot_for(&list, 0), Some(0));
        assert_eq!(slot_for(&list, 1), None);
        assert_eq!(slot_for(&list, 2), Some(2));
        assert_eq!(slot_for(&list, 9), None);
        m.edges.push(edge("a", "b", slot_for(&list, 0), TransitionMode::HardCut, 0));
        m.edges.push(edge("a", "c", slot_for(&list, 2), TransitionMode::Overlap, 6));
        m.edges.push(edge("b", "a", slot_for(&list, 1), TransitionMode::Rise, 6));
        // A song put in first, and the list moved about: every seam still between its songs.
        let moved = ["x", "b", "a", "x", "a", "b"];
        let find = |from: &str, to: &str, row| m.resolve(from, to, slot_for(&moved, row)).map(|e| e.mode);
        assert_eq!(find("b", "a", 1), Some(TransitionMode::Rise));
        assert_eq!(find("a", "b", 4), Some(TransitionMode::HardCut));
        assert_eq!(find("x", "a", 3), None);
    }

    /// Lengths are kept within limits, and a hard cut never blends.
    #[test]
    fn a_seam_is_kept_within_limits() {
        let e = TransitionEdge { fade_secs: 40, out_trim_ms: 99_000, in_offset_ms: 31_000, ..edge("a", "b", None, TransitionMode::Fade, 0) }.sane();
        assert_eq!((e.fade_secs, e.out_trim_ms, e.in_offset_ms), (MAX_FADE_SECS, MAX_TRIM_MS, MAX_TRIM_MS));
        assert_eq!(edge("a", "b", None, TransitionMode::HardCut, 9).sane().fade_secs, 0);
        assert!(edge("a", "b", None, TransitionMode::HardCut, 0).acts());
        assert!(!edge("a", "b", None, TransitionMode::Fade, 0).acts());
    }

    /// Seams set, changed, reset and cleared are kept in the file, and a list's mix left
    /// as it always was isn't kept at all.
    #[test]
    fn a_lists_mix_is_kept_and_cleared() {
        crate::store::test_profile();
        let list = "mix-test-list";
        assert_eq!(mix(list), PlaylistMix::default());
        set_enabled(list, true);
        set_edge(list, edge("a", "b", None, TransitionMode::BassSwap, 8));
        set_edge(list, edge("a", "b", None, TransitionMode::Overlap, 5));
        set_edge(list, edge("b", "c", Some(1), TransitionMode::HardCut, 7));
        set_default(list, Some(TransitionMode::Rise), Some(40));
        let saved: TransitionStore = serde_json::from_str(&std::fs::read_to_string(file()).unwrap()).unwrap();
        let kept = &saved[list];
        assert!(kept.enabled);
        assert_eq!(kept.edges.len(), 2, "the same seam twice kept once");
        assert_eq!((kept.edges[0].mode, kept.edges[0].fade_secs), (TransitionMode::Overlap, 5));
        assert_eq!(kept.edges[1].fade_secs, 0, "a hard cut never blends");
        assert_eq!((kept.default_mode, kept.default_fade_secs), (Some(TransitionMode::Rise), Some(MAX_FADE_SECS)));
        assert_eq!(resolve(list, "b", "c", Some(1)).unwrap().mode, TransitionMode::HardCut);
        reset_edge(list, "b", "c", Some(1));
        assert_eq!(resolve(list, "b", "c", Some(1)).unwrap().mode, TransitionMode::Rise, "back to the list's own way");
        clear(list);
        let left = mix(list);
        assert!(left.enabled && !left.custom());
        set_enabled(list, false);
        assert!(!std::fs::read_to_string(file()).unwrap().contains(list), "a mix as it always was is kept");
        // The lists' own files are never written for it.
        assert!(!file().ends_with("library.json") && !file().ends_with("spotify-playlists.json"));
    }

    #[test]
    fn a_lists_id() {
        assert_eq!(list_id(crate::Kind::Playlist, "own:123").as_deref(), Some("own:123"));
        assert_eq!(list_id(crate::Kind::Liked, "whatever").as_deref(), Some("liked"));
        assert_eq!(list_id(crate::Kind::Album, "x"), None);
        assert_eq!(list_id(crate::Kind::Playlist, ""), None);
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    fn edge(from: &str, to: &str, mode: TransitionMode, secs: u8) -> TransitionEdge {
        TransitionEdge { from_uri: from.into(), to_uri: to.into(), mode, fade_secs: secs, ..Default::default() }
    }

    /// A shared list's mix is played by while it's open (by its `shared-list:` id), and
    /// written nowhere; a list's own kept mix comes first.
    #[test]
    fn a_shared_lists_mix_is_held_never_kept() {
        crate::store::test_profile();
        let list = format!("{}EphTest01", crate::SHARED_LIST);
        assert_eq!(list_id(crate::Kind::YtList, &list).as_deref(), Some(list.as_str()));
        let shared = PlaylistMix { enabled: true, default_mode: Some(TransitionMode::BassSwap), default_fade_secs: Some(6), edges: vec![edge("a", "b", TransitionMode::Rise, 8)] };
        set_ephemeral(&list, Some(shared.clone()));
        assert_eq!(mix(&list), shared);
        assert_eq!(resolve(&list, "a", "b", None).unwrap().mode, TransitionMode::Rise);
        assert_eq!(resolve(&list, "b", "c", None).unwrap().mode, TransitionMode::BassSwap);
        assert_eq!(resolve_default(&list, "a", "b").unwrap().mode, TransitionMode::BassSwap);
        assert!(!std::fs::read_to_string(file()).unwrap_or_default().contains(&list), "never written");
        // (Kept, it plays by what is kept.)
        set_enabled(&list, true);
        set_edge(&list, edge("a", "b", TransitionMode::Overlap, 3));
        assert_eq!(resolve(&list, "a", "b", None).unwrap().mode, TransitionMode::Overlap);
        assert_eq!(resolve(&list, "b", "c", None), None, "the kept mix, not the held one");
        clear(&list);
        set_enabled(&list, false);
        assert_eq!(resolve(&list, "a", "b", None).unwrap().mode, TransitionMode::Rise, "nothing kept: held again");
        set_ephemeral(&list, None);
        assert_eq!(mix(&list), PlaylistMix::default());
    }

    /// Saved, a shared list's mix is the new playlist's own: on, and within limits.
    #[test]
    fn a_mix_saved_is_kept_on_and_sane() {
        crate::store::test_profile();
        let list = "own:import-mix-test";
        let raw = PlaylistMix {
            enabled: false,
            default_mode: Some(TransitionMode::HardCut),
            default_fade_secs: Some(9),
            edges: vec![edge("a", "b", TransitionMode::Fade, 40), edge("b", "c", TransitionMode::Fade, 0), edge("c", "d", TransitionMode::HardCut, 5)],
        };
        import_mix(list, raw);
        let kept: TransitionStore = serde_json::from_str(&std::fs::read_to_string(file()).unwrap()).unwrap();
        let kept = &kept[list];
        assert!(kept.enabled);
        assert_eq!((kept.default_mode, kept.default_fade_secs), (Some(TransitionMode::HardCut), None));
        assert_eq!(kept.edges.iter().map(|e| (e.from_uri.as_str(), e.fade_secs)).collect::<Vec<_>>(), [("a", MAX_FADE_SECS), ("c", 0)], "only seams that do something, within limits");
        clear(list);
        set_enabled(list, false);
    }

    /// A song known by name, found, takes its seams with it; one already made for the
    /// found song stays as it was.
    #[test]
    fn seams_follow_a_song_found_by_name() {
        crate::store::test_profile();
        let list = "own:rekey-test";
        set_enabled(list, true);
        set_edge(list, edge("named:x", "b", TransitionMode::Rise, 4));
        set_edge(list, edge("a", "named:x", TransitionMode::Overlap, 5));
        set_edge(list, edge("youtube:x", "b", TransitionMode::Fade, 9));
        rekey_uri(list, "named:x", "youtube:x");
        let m = mix(list);
        assert!(m.edges.iter().all(|e| e.from_uri != "named:x" && e.to_uri != "named:x"));
        assert_eq!(m.edge("a", "youtube:x", None).unwrap().mode, TransitionMode::Overlap);
        assert_eq!(m.edge("youtube:x", "b", None).unwrap().mode, TransitionMode::Fade, "the found song's own seam kept");
        assert_eq!(m.edges.len(), 2);
        rekey_uri("own:no-such-list", "named:x", "youtube:x");
        assert_eq!(mix("own:no-such-list"), PlaylistMix::default());
        clear(list);
        set_enabled(list, false);
    }

    #[test]
    fn a_mix_says_what_it_is() {
        let mut m = PlaylistMix { enabled: true, default_mode: Some(TransitionMode::BassSwap), default_fade_secs: Some(6), ..Default::default() };
        assert_eq!(m.summary(), "Mix \u{b7} Bass Swap 6s");
        m.edges = vec![edge("a", "b", TransitionMode::Rise, 4); 3];
        assert_eq!(m.summary(), "Mix \u{b7} Bass Swap 6s + 3 custom seams");
        m.default_mode = None;
        m.edges.truncate(1);
        assert_eq!(m.summary(), "Mix \u{b7} 1 custom seam");
    }

    /// Mixes in the shape the first version with them wrote (0.5.4-beta.1; 0.5.0,
    /// `update::FLOOR`, had none, so read as none) still read, every field kept.
    #[test]
    fn mixes_written_by_the_oldest_kept_version_still_read() {
        let old: TransitionStore = serde_json::from_str(include_str!("fixtures/golden-0.5.0/transitions.json")).unwrap();
        let mix = &old["noobify-list-1"];
        assert!(mix.enabled && mix.default_mode == Some(TransitionMode::BassSwap) && mix.default_fade_secs == Some(6));
        assert_eq!(mix.edges[0], TransitionEdge { from_uri: "spotify:track:4uLU6hMCjMI75M1A2tKUQC".into(), to_uri: "youtube:dQw4w9WgXcQ".into(), from_slot: None, mode: TransitionMode::HardCut, fade_secs: 0, out_trim_ms: 1500, in_offset_ms: 250 });
        assert_eq!((mix.edges[1].from_slot, mix.edges[1].mode, mix.edges[1].fade_secs), (Some(3), TransitionMode::Rise, 8));
        assert_eq!(old["noobify-list-2"], PlaylistMix::default());
    }
}
