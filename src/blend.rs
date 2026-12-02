//! Blending YouTube and SoundCloud uploads into suggestions made of records, at no
//! cost in YouTube player checks and with nothing asked of `music.youtube.com`.
//!
//! Three lanes find the uploads (see `candidates`):
//! - S, SoundCloud's own search (`youtube::sound_search`): one question per seed,
//!   kept six hours, through SoundCloud's gate (`limits::SOUNDCLOUD`).
//! - L, what is already on this PC: SoundCloud answers kept on disk for the seed's
//!   artist, and the listener's saved and played uploads by them. No network at all.
//! - Y, YouTube's mix of the video the seed's audio came from (`youtube::matched_id`,
//!   read from the song bank): one `next` call, no search, no player check. Only while
//!   YouTube is calm and not holding noobify back, and never for Home.
//!
//! Each upload is classified from what is known of it here alone (`classify`): its
//! title, uploader, length, plays, and what YouTube already said of it in `music.json`
//! (read, never asked: see `youtube::filed_known`). Junk is never blended; a plain
//! reupload of a record in the list is dropped (or, for a listener who prefers uploads,
//! stands in for it); a live take, an unreleased cut or a remix is a version of its own.
//!
//! How many come in follows the listener's own share of listening to uploads
//! (`taste::source_taste`, see `upload_budget`), and where they go follows `place`.
//! Nothing here may ask YouTube's player: a test reads this file to hold that.

use crate::api::Track;
use crate::taste::SourceTaste;

/// What an upload is, as far as blending goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadClass {
    /// The very recording of a record already in the list (`search::one_song`).
    StudioDuplicate,
    /// A live take or a session: "live", "tiny desk", "colors", "boiler room"…
    LiveOrSession,
    /// "unreleased", "leak", "demo", "snippet", "og", "vault", "rough mix", "v1"…
    UnreleasedOrDemo,
    /// "remix", "edit", "flip", "bootleg", "vip", "dub", "mashup" (not a "radio edit").
    RemixOrFlip,
    /// A clean upload of its own, not a copy of a record in the list.
    UndergroundOriginal,
    /// Never blended: not music, spoken, spam, made by a machine, a sped-up or slowed
    /// copy after a song that isn't one, regional spam, too short or too long, or too
    /// little played.
    Junk,
}

impl UploadClass {
    /// A version of a song worth hearing beside its record.
    pub fn distinct_version(self) -> bool {
        matches!(self, UploadClass::LiveOrSession | UploadClass::UnreleasedOrDemo | UploadClass::RemixOrFlip)
    }
}

/// Which suggestions an upload is being blended into: the plays floor depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Radio,
    Autoplay,
    ForYou,
    Home,
    /// (Dig's crates make their own lists; its lower SoundCloud floor is kept here so
    /// one rule says what an upload needs.)
    #[allow(dead_code)]
    Dig,
}

/// What kind of listening session uploads are being blended into.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Intent {
    /// Normal studio records / playlists (default).
    #[default]
    Studio,
    /// Unreleased cuts, leaks, demos, vault tracks.
    Unreleased,
    /// Live performances, sessions, acoustic / unplugged sets.
    Live,
    /// Remixes, flips, bootlegs, club edits.
    Remix,
}

/// Which lane found an upload (see the module's notes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Sound,
    Local,
    Mix,
}

/// An upload found by a lane, with what the lane knew of it.
#[derive(Clone)]
pub struct Candidate {
    pub track: Track,
    /// How often it was played or viewed, when the lane said.
    pub plays: Option<u64>,
    pub lane: Lane,
    /// Found by searching for the seed's artist: it must then credit them.
    pub by_artist_search: bool,
}

/// What classifying an upload goes by besides the upload itself.
pub struct Context<'a> {
    /// The artist an artist search was for (lower case), for `Candidate::by_artist_search`.
    pub artist: String,
    /// Records already in the list: a plain upload of one of them is a duplicate.
    pub records: &'a [Track],
    pub surface: Surface,
    /// Speed, pitch and effect modifiers the seed carries (see `dig::track_modifiers`).
    pub allowed_mods: Vec<&'static str>,
    /// Whether this listener wants regional uploads (see `dig::regional_ok`).
    pub regional: bool,
}

/// Spoken word and things that are not one song.
const SPOKEN: [&str; 20] = ["podcast", "interview", "reaction", "review", "explained", "documentary", "tutorial", "vlog", "episode", "ep.", "gameplay", "trailer", "full album", "compilation", "1 hour", "nonstop", "jukebox", "vs", "battle", "footage"];
/// Spam, machine-made and derivative copies.
const SPAM: [&str; 23] = [
    "type beat", "[free]", "(free)", "free beat", "rap beat", "hip hop beat", "ai cover", "ai version", "ai remix", "ai hit", "suno", "karaoke", "8d audio", "bass boosted", "tiktok mashup", "piano tutorial", "tribute", "lullaby", "lullabies", "music box", "8-bit", "8 bit", "8bit",
];
/// What marks a title as a cover: "cover" said as one, not as a word of the song's
/// name ("Cover Me Up", "Under Cover of Darkness", "Cover Girl").
const COVER: [&str; 6] = ["(cover)", "[cover]", "cover by", "cover version", "- cover", "| cover"];
/// Kinds of cover named before the word: "piano cover", "female cover".
const COVER_KINDS: [&str; 17] = ["piano", "acoustic", "guitar", "vocal", "drum", "violin", "instrumental", "lofi", "lo-fi", "ai", "full", "male", "female", "rock", "metal", "jazz", "band"];
/// A live take or a session. COLORS by its show's own marks only: "True Colors" is a song.
const LIVE: [&str; 18] = [
    "live", "tiny desk", "colors show", "a colors show", "colors studios", "colorsxstudios", "(colors)", "[colors]", "- colors", "boiler room", "unplugged", "session", "sessions", "freestyle", "bbc", "kexp", "acoustic", "live at",
];
const UNRELEASED: [&str; 13] = ["unreleased", "leak", "leaks", "leaked", "demo", "demos", "snippet", "snippets", "og", "vault", "rough mix", "v1", "v2"];
const REMIX: [&str; 12] = ["remix", "remixes", "edit", "edits", "flip", "flips", "bootleg", "bootlegs", "vip", "dub", "mashup", "mash up"];
/// Strict playlist-title markers for deriving session `Intent`: avoids false positives
/// on generic studio playlist names like "Study Session", "Songs to Live By", "OG Hits",
/// or "Workout Edit".
const TITLE_UNRELEASED: [&str; 7] = ["unreleased", "leak", "leaks", "leaked", "vault", "snippets", "demos"];
const TITLE_REMIX: [&str; 7] = ["remixes", "remix", "bootlegs", "bootleg", "flips", "mashups", "mashup"];
const TITLE_LIVE: [&str; 6] = ["live sets", "live sessions", "tiny desk", "unplugged", "boiler room", "acoustic sessions"];
/// Explicit non-catalog upload markers on YouTube titles that qualify for
/// `"upload:underground"` without polluting it on every plain YouTube play.
const UNDERGROUND_MARKERS: [&str; 5] = ["mixtape", "loosie", "b-side", "cypher", "throwaway"];

/// The length of one song: a minute and a half to ten minutes (a live take, fifteen).
const SHORTEST_MS: u32 = 90_000;
const LONGEST_MS: u32 = 600_000;
const LONGEST_LIVE_MS: u32 = 900_000;
/// Views a YouTube upload needs, when known.
const YOUTUBE_FLOOR: u64 = 3_000;
/// Plays a SoundCloud track needs, when known: fewer in Dig, where the unknown is wanted.
const SOUND_FLOOR: u64 = 1_000;
const SOUND_FLOOR_DIG: u64 = 500;

/// Whether `word` stands in `text` as a word of its own ("live", not "olive").
fn said(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| !text[..at].chars().next_back().is_some_and(char::is_alphanumeric) && !text[at + word.len()..].chars().next().is_some_and(char::is_alphanumeric))
}

fn any_said(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| said(text, w))
}

/// Whether a title (lower case, padded with spaces) says it is a cover (see `COVER`):
/// a cover marked as one, a kind of cover ("piano cover"), or "cover" last.
fn covered(title: &str) -> bool {
    any_said(title, &COVER) || COVER_KINDS.iter().any(|k| said(title, &format!("{k} cover"))) || title.trim_end().ends_with(" cover")
}

/// Whether `t` is a YouTube or SoundCloud upload (not an official studio record or local file).
pub fn is_upload(t: &Track) -> bool {
    crate::youtube::is_video(&t.uri) || crate::youtube::is_sound(&t.uri)
}

/// Pure version-marker classifier on a track's title: `LiveOrSession`,
/// `UnreleasedOrDemo`, or `RemixOrFlip` when explicit markers appear, else `None`.
pub fn title_class(t: &Track) -> Option<UploadClass> {
    let title = format!(" {} ", t.name.to_lowercase());
    // A "radio edit" is the record as played on air, not a flip.
    let plain = title.replace("radio edit", " ");
    if any_said(&title, &LIVE) {
        Some(UploadClass::LiveOrSession)
    } else if any_said(&title, &UNRELEASED) {
        Some(UploadClass::UnreleasedOrDemo)
    } else if any_said(&plain, &REMIX) {
        Some(UploadClass::RemixOrFlip)
    } else {
        None
    }
}

/// The `TasteModel.tags` key for a track's upload class, when it should record
/// upload-class affinity:
/// - Explicitly marked YouTube/SoundCloud/local cuts -> `"upload:live"`,
///   `"upload:unreleased"`, or `"upload:remix"`.
/// - Plain SoundCloud tracks, or YouTube uploads with explicit non-catalog markers
///   (`UNDERGROUND_MARKERS`) -> `"upload:underground"`.
/// - Plain YouTube plays, plain studio records, and plain local tracks -> `None`.
pub fn upload_class_tag(t: &Track) -> Option<&'static str> {
    let cls = title_class(t);
    if is_upload(t) {
        return match cls {
            Some(UploadClass::LiveOrSession) => Some("upload:live"),
            Some(UploadClass::UnreleasedOrDemo) => Some("upload:unreleased"),
            Some(UploadClass::RemixOrFlip) => Some("upload:remix"),
            _ if crate::youtube::is_sound(&t.uri) => Some("upload:underground"),
            _ if any_said(&format!(" {} ", t.name.to_lowercase()), &UNDERGROUND_MARKERS) => Some("upload:underground"),
            _ => None,
        };
    }
    if crate::local::is_local(&t.uri) {
        return match cls {
            Some(UploadClass::LiveOrSession) => Some("upload:live"),
            Some(UploadClass::UnreleasedOrDemo) => Some("upload:unreleased"),
            Some(UploadClass::RemixOrFlip) => Some("upload:remix"),
            _ => None,
        };
    }
    None
}

/// Intent signaled by a playlist title using strict narrow phrases (`TITLE_*`),
/// avoiding false positives on generic studio playlist names.
fn intent_from_text(text: &str) -> Option<Intent> {
    if text.trim().is_empty() {
        return None;
    }
    let s = format!(" {} ", text.to_lowercase());
    let plain = s.replace("radio edit", " ");
    if any_said(&s, &TITLE_UNRELEASED) {
        Some(Intent::Unreleased)
    } else if any_said(&plain, &TITLE_REMIX) {
        Some(Intent::Remix)
    } else if any_said(&s, &TITLE_LIVE) {
        Some(Intent::Live)
    } else {
        None
    }
}

/// Intent signaled by an upload or local track (never inferred from a single
/// non-upload studio catalog record's song title).
fn track_intent(t: &Track) -> Intent {
    if !is_upload(t) && !crate::local::is_local(&t.uri) {
        return Intent::Studio;
    }
    match title_class(t) {
        Some(UploadClass::UnreleasedOrDemo) => Intent::Unreleased,
        Some(UploadClass::RemixOrFlip) => Intent::Remix,
        Some(UploadClass::LiveOrSession) => Intent::Live,
        _ => {
            if !t.album.is_empty() && any_said(&format!(" {} ", t.album.to_lowercase()), &TITLE_UNRELEASED) {
                Intent::Unreleased
            } else {
                Intent::Studio
            }
        }
    }
}

/// Intent contribution of one track inside a multi-track playlist: uploads and local
/// files use `track_intent`; studio catalog tracks only count when their title carries
/// strict `TITLE_*` phrases (so generic studio tracks like "Live Forever" stay Studio).
fn playlist_track_intent(t: &Track) -> Intent {
    if is_upload(t) || crate::local::is_local(&t.uri) {
        return track_intent(t);
    }
    intent_from_text(&t.name).unwrap_or(Intent::Studio)
}

/// Zero-clone iterator variant of `intent_for` for queue/state callers under lock.
pub fn intent_for_iter<'a>(seed: &Track, list_title: Option<&str>, list_tracks: impl IntoIterator<Item = &'a Track>) -> Intent {
    if let Some(title) = list_title {
        if let Some(intent) = intent_from_text(title) {
            return intent;
        }
    }
    let mut sample = 0usize;
    let mut first: Option<&'a Track> = None;
    let (mut unreleased, mut remix, mut live) = (0usize, 0usize, 0usize);
    for t in list_tracks.into_iter().take(60) {
        if first.is_none() {
            first = Some(t);
        }
        sample += 1;
        match playlist_track_intent(t) {
            Intent::Unreleased => unreleased += 1,
            Intent::Remix => remix += 1,
            Intent::Live => live += 1,
            Intent::Studio => {}
        }
    }
    if sample == 0 {
        return track_intent(seed);
    }
    if sample == 1 {
        let only = first.map_or(Intent::Studio, track_intent);
        return if only != Intent::Studio { only } else { track_intent(seed) };
    }
    let min_hits = if sample <= 2 { 1 } else { 2 };
    if unreleased >= min_hits && unreleased * 3 >= sample {
        Intent::Unreleased
    } else if remix >= min_hits && remix * 3 >= sample {
        Intent::Remix
    } else if live >= min_hits && live * 3 >= sample {
        Intent::Live
    } else {
        Intent::Studio
    }
}

/// Derives the session's upload `Intent` from the seed track and (when playing a
/// playlist or Smart Shuffle queue) the active playlist's title and tracks.
pub fn intent_for(seed: &Track, list_title: Option<&str>, list_tracks: &[Track]) -> Intent {
    intent_for_iter(seed, list_title, list_tracks.iter())
}

/// Whether an upload of `class` is allowed into a session with `intent` given the
/// listener's decayed `"upload:remix"` affinity `remix_score`.
pub fn class_allowed(class: UploadClass, intent: Intent, remix_score: f32) -> bool {
    match class {
        UploadClass::Junk | UploadClass::StudioDuplicate => false,
        UploadClass::RemixOrFlip => match intent {
            Intent::Remix => true,
            Intent::Unreleased => remix_score > 0.25,
            Intent::Studio | Intent::Live => remix_score > 0.20,
        },
        UploadClass::UnreleasedOrDemo | UploadClass::LiveOrSession | UploadClass::UndergroundOriginal => true,
    }
}

/// What `music.json` keys a track by.
fn music_id(t: &Track) -> &str {
    t.uri.strip_prefix("youtube:").unwrap_or(&t.uri)
}

/// What upload `c` is, for `cx`. `music`: what YouTube already said of it (see
/// `youtube::filed_known`); only `Some(false)` counts against it, as in the music filter.
pub fn classify(c: &Candidate, cx: &Context, music: Option<bool>) -> UploadClass {
    let t = &c.track;
    if music == Some(false) {
        return UploadClass::Junk;
    }
    let title = format!(" {} ", t.name.to_lowercase());
    let with_by = format!(" {} {} {} ", t.name, t.artists, t.uploader).to_lowercase();
    if any_said(&title, &SPOKEN) || any_said(&with_by, &SPAM) || covered(&title) {
        return UploadClass::Junk;
    }
    if crate::dig::strays_modifier_allowed(&cx.allowed_mods, t) {
        return UploadClass::Junk;
    }
    if !cx.regional && crate::youtube::elsewhere(&with_by) {
        return UploadClass::Junk;
    }
    let class = title_class(t).unwrap_or(UploadClass::UndergroundOriginal);
    let longest = if class == UploadClass::LiveOrSession { LONGEST_LIVE_MS } else { LONGEST_MS };
    // (A length not given says nothing: kept.)
    if t.duration_ms != 0 && !(SHORTEST_MS..=longest).contains(&t.duration_ms) {
        return UploadClass::Junk;
    }
    if let Some(plays) = c.plays {
        let floor = if crate::youtube::is_sound(&t.uri) {
            if cx.surface == Surface::Dig { SOUND_FLOOR_DIG } else { SOUND_FLOOR }
        } else {
            YOUTUBE_FLOOR
        };
        if plays < floor {
            return UploadClass::Junk;
        }
    }
    if c.by_artist_search && !crate::youtube::credits(&with_by, &cx.artist) {
        return UploadClass::Junk;
    }
    if !class.distinct_version() && cx.records.iter().any(|r| !is_upload(r) && crate::search::one_song(r, t)) {
        return UploadClass::StudioDuplicate;
    }
    class
}

/// How much of what a listener plays is uploads, from records to uploads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    /// Under 5% uploads.
    Studio,
    /// 5% to 40%.
    Mixed,
    /// Over 40%.
    UploadHeavy,
}

/// How many uploads a list of `total` takes, and how they are spaced.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    pub listener: Listener,
    /// The share of the list that may be uploads.
    pub ratio: f32,
    pub uploads: usize,
    /// Uploads in a row, at most.
    pub max_run: usize,
    /// Records between one run of uploads and the next, at least.
    pub min_gap: usize,
}

impl Budget {
    /// Whether a listener this upload-heavy keeps an upload over the record it copies.
    pub fn prefers_uploads(&self) -> bool {
        self.listener == Listener::UploadHeavy
    }
}

/// The share of listening that went to uploads (YouTube's and SoundCloud's); 0 when
/// nothing has been heard yet.
pub fn upload_share(s: &SourceTaste) -> f32 {
    let uploads = s.yt_upload.max(0.0) + s.soundcloud.max(0.0);
    let all = uploads + s.record.max(0.0);
    if all <= f32::EPSILON { 0.0 } else { uploads / all }
}

/// The upload budget for a list of `total` for a listener whose listening is `s`:
/// a studio listener about one in eight, never two in a row, four records apart; a
/// mixed one a fifth to a third, two in a row at most, two records apart; an
/// upload-heavy one a third to a half.
pub fn upload_budget(s: &SourceTaste, total: usize) -> Budget {
    let share = upload_share(s);
    let (listener, ratio, max_run, min_gap) = if share < 0.05 {
        (Listener::Studio, 0.125, 1, 4)
    } else if share <= 0.40 {
        (Listener::Mixed, 0.20 + (share - 0.05) / 0.35 * 0.15, 2, 2)
    } else {
        (Listener::UploadHeavy, 0.35 + ((share - 0.40) / 0.60).min(1.0) * 0.15, 3, 1)
    };
    let uploads = (total as f32 * ratio).round() as usize;
    Budget { listener, ratio, uploads, max_run, min_gap }
}

/// Intent-aware upload budget: studio sessions follow `upload_budget` directly;
/// unreleased/leak sessions treat leak/unreleased uploads as first-class (at least
/// 50% share, Mixed+ tier, `max_run >= 3`, `min_gap <= 1`); live/remix sessions lift
/// the studio floor so matching cuts come through naturally.
pub fn budget_for(s: &SourceTaste, total: usize, intent: Intent) -> Budget {
    let base = upload_budget(s, total);
    match intent {
        Intent::Studio => base,
        Intent::Unreleased => {
            let ratio = base.ratio.max(0.50);
            let listener = if base.listener == Listener::Studio { Listener::Mixed } else { base.listener };
            Budget {
                listener,
                ratio,
                uploads: (total as f32 * ratio).round() as usize,
                max_run: base.max_run.max(3),
                min_gap: base.min_gap.min(1),
            }
        }
        Intent::Live | Intent::Remix => {
            let ratio = base.ratio.max(0.35);
            let listener = if base.listener == Listener::Studio { Listener::Mixed } else { base.listener };
            Budget {
                listener,
                ratio,
                uploads: (total as f32 * ratio).round() as usize,
                max_run: base.max_run.max(2),
                min_gap: base.min_gap.min(2),
            }
        }
    }
}

/// `base` (the list as made) with `extras` (blendable uploads, best first) put in:
/// none before slot `anchor` (2 after a record, so the list starts where the seed
/// is), no more than the budget's uploads in all (uploads already in `base` count),
/// at most `max_run` in a row and `min_gap` records between runs, counting the uploads
/// `base` has further on too, and never by the same artist as the song before or the
/// one after (another extra is tried, or a record goes first). The list stays as long
/// as `base`: each upload takes the place of the last record, which drops off. An
/// empty `base` gives up to the budget's uploads alone.
pub fn place(base: Vec<Track>, extras: Vec<Track>, budget: &Budget, anchor: usize) -> Vec<Track> {
    if base.is_empty() {
        return extras.into_iter().take(budget.uploads).collect();
    }
    let total = base.len();
    let already = base.iter().filter(|t| is_upload(t)).count();
    let mut room = budget.uploads.saturating_sub(already);
    let mut base: std::collections::VecDeque<Track> = base.into();
    let mut extras = extras;
    let mut out: Vec<Track> = Vec::with_capacity(total);
    // Uploads in a row just now, records since the last upload, and whether there was one.
    let (mut run, mut since, mut any) = (0usize, 0usize, false);
    let one = |a: &Track, b: &Track| crate::catalog::one_artist(&crate::catalog::by(a), &crate::catalog::by(b));
    while out.len() < total {
        let at = out.len();
        let spaced = if run > 0 { run < budget.max_run } else { !any || since >= budget.min_gap };
        // What `base` brings next: an upload right after this one would lengthen the
        // run; one a few records on must still be `min_gap` away.
        let ahead = match base.iter().position(is_upload) {
            None => true,
            Some(0) => run + 1 + base.iter().take_while(|t| is_upload(t)).count() <= budget.max_run,
            Some(p) => p >= budget.min_gap,
        };
        let pick = if room > 0 && at >= anchor && spaced && ahead {
            extras.iter().position(|e| !out.last().is_some_and(|l| one(l, e)) && !base.front().is_some_and(|n| one(n, e)))
        } else {
            None
        };
        let next = match pick {
            Some(i) => {
                room -= 1;
                Some(extras.remove(i))
            }
            None => base.pop_front(),
        };
        let Some(t) = next else { break };
        if is_upload(&t) {
            run += 1;
            since = 0;
            any = true;
        } else {
            run = 0;
            since += 1;
        }
        out.push(t);
    }
    out
}

/// Whether `list[i]`, made an upload, keeps the budget's spacing with the uploads
/// around it: no run longer than `max_run`, and `min_gap` records to the runs beside.
fn fits_at(list: &[Track], i: usize, budget: &Budget) -> bool {
    let up = |j: usize| j == i || is_upload(&list[j]);
    let (mut lo, mut hi) = (i, i);
    while lo > 0 && up(lo - 1) {
        lo -= 1;
    }
    while hi + 1 < list.len() && up(hi + 1) {
        hi += 1;
    }
    if hi - lo + 1 > budget.max_run {
        return false;
    }
    let before = (0..lo).rev().take_while(|&j| !up(j)).count();
    let after = (hi + 1..list.len()).take_while(|&j| !up(j)).count();
    (before == lo || before >= budget.min_gap) && (hi + 1 + after == list.len() || after >= budget.min_gap)
}

/// Where the lanes look (see the module's notes): the real services in `Web`, a fake
/// in tests.
pub trait Lanes {
    /// Lane S: SoundCloud's search (12 answers, kept six hours).
    fn sound(&self, query: &str) -> Vec<(Track, u64)>;
    /// Lane L: SoundCloud's answer to that search as kept on disk, without asking.
    fn sound_kept(&self, query: &str) -> Vec<(Track, u64)>;
    /// Lane L: uploads the listener saved or played.
    fn local(&self) -> Vec<Track>;
    /// Lane Y: the YouTube video the seed's audio came from, from the song bank.
    fn matched(&self, seed: &Track) -> Option<String>;
    /// Lane Y: YouTube's mix of a video.
    fn mix(&self, id: &str) -> Vec<Track>;
    /// Whether SoundCloud may be asked now.
    fn sound_open(&self) -> bool;
    /// Whether YouTube is calm enough for a mix (lookups calm, not refusing).
    fn youtube_calm(&self) -> bool;
    /// What YouTube already said of a video (never asked; see `youtube::filed_known`).
    fn filed(&self, id: &str) -> Option<bool>;
}

/// The lanes as the app has them.
pub struct Web;

/// How many answers a SoundCloud search asks for.
const SOUND_COUNT: usize = 12;

impl Lanes for Web {
    fn sound(&self, query: &str) -> Vec<(Track, u64)> {
        crate::youtube::sound_search(query, SOUND_COUNT)
    }
    fn sound_kept(&self, query: &str) -> Vec<(Track, u64)> {
        crate::youtube::sound_search_kept(query, SOUND_COUNT)
    }
    fn local(&self) -> Vec<Track> {
        let mut out = crate::youtube::saved();
        out.extend(crate::dig::history().into_iter().take(400).filter(is_upload));
        out
    }
    fn matched(&self, seed: &Track) -> Option<String> {
        crate::youtube::matched_id(seed).filter(|id| !id.starts_with("soundcloud:"))
    }
    fn mix(&self, id: &str) -> Vec<Track> {
        crate::youtube::mix(id)
    }
    fn sound_open(&self) -> bool {
        // (Tests never reach the network.)
        !cfg!(test) && crate::net::up() && !crate::limits::SOUNDCLOUD.limited()
    }
    fn youtube_calm(&self) -> bool {
        !cfg!(test) && crate::net::up() && !crate::youtube::refused() && crate::youtube::lookup_pace() == crate::youtube::Pace::Calm
    }
    fn filed(&self, id: &str) -> Option<bool> {
        crate::youtube::filed_known(id)
    }
}

/// A song's lead artist as written, for searching.
fn artist_of(t: &Track) -> String {
    let (artist, _, _) = crate::lyrics::wanted(t);
    artist.split([',', '&']).next().unwrap_or_default().trim().to_owned()
}

/// The SoundCloud searches for an artist, one per turn in rotation, tailored to `intent`:
/// - `Studio`: artist, unreleased, live (never queries `"{artist} remix"` by default)
/// - `Unreleased`: artist, unreleased, leak
/// - `Remix`: artist, remix, flip
/// - `Live`: artist, live, acoustic
pub fn sound_queries(artist: &str, intent: Intent) -> [String; 3] {
    match intent {
        Intent::Studio => [artist.to_owned(), format!("{artist} unreleased"), format!("{artist} live")],
        Intent::Unreleased => [artist.to_owned(), format!("{artist} unreleased"), format!("{artist} leak")],
        Intent::Remix => [artist.to_owned(), format!("{artist} remix"), format!("{artist} flip")],
        Intent::Live => [artist.to_owned(), format!("{artist} live"), format!("{artist} acoustic")],
    }
}

/// Uploads around `seed` from every lane, for `surface` and `intent`, at turn `turn`
/// (which of the SoundCloud searches is asked). At most one question to SoundCloud and
/// one mix from YouTube; never a player check, a YouTube search or `music.youtube.com`.
pub fn candidates(src: &impl Lanes, seed: &Track, surface: Surface, turn: usize, intent: Intent) -> Vec<Candidate> {
    let artist = artist_of(seed);
    let mut sound: Vec<Candidate> = Vec::new();
    let mut local: Vec<Candidate> = Vec::new();
    let mut mixed: Vec<Candidate> = Vec::new();
    if !artist.is_empty() {
        let queries = sound_queries(&artist, intent);
        let asked = &queries[turn % queries.len()];
        if src.sound_open() {
            sound.extend(src.sound(asked).into_iter().map(|(track, plays)| Candidate { track, plays: Some(plays), lane: Lane::Sound, by_artist_search: true }));
        }
        // What was found for the artist before, by any of the searches: free.
        for q in queries.iter().filter(|q| !src.sound_open() || *q != asked) {
            local.extend(src.sound_kept(q).into_iter().map(|(track, plays)| Candidate { track, plays: Some(plays), lane: Lane::Local, by_artist_search: true }));
        }
        let name = artist.to_lowercase();
        local.extend(src.local().into_iter().filter(|t| t.uri != seed.uri && crate::youtube::credits(&format!(" {} {} ", t.name, t.artists).to_lowercase(), &name)).map(|track| Candidate { track, plays: None, lane: Lane::Local, by_artist_search: false }));
    }
    // Home keeps to the music filter: no unchecked YouTube uploads from a mix there.
    if surface != Surface::Home && !crate::youtube::is_video(&seed.uri) && src.youtube_calm() {
        if let Some(id) = src.matched(seed) {
            let own = format!("youtube:{id}");
            mixed.extend(src.mix(&id).into_iter().filter(|t| t.uri != own).map(|track| Candidate { track, plays: None, lane: Lane::Mix, by_artist_search: false }));
        }
    }
    // The lanes take turns, so no one of them fills the budget alone; a track two lanes
    // found (a kept answer and a fresh one) comes once.
    let mut out: Vec<Candidate> = Vec::new();
    let (mut a, mut b, mut c) = (sound.into_iter(), mixed.into_iter(), local.into_iter());
    loop {
        let next = [a.next(), b.next(), c.next()];
        if next.iter().all(Option::is_none) {
            break;
        }
        for found in next.into_iter().flatten() {
            if !out.iter().any(|o| o.track.uri == found.track.uri) {
                out.push(found);
            }
        }
    }
    out
}

/// What blending leaves out besides junk: songs the list's own rules keep out (heard,
/// liked, turned down) and songs in a cooldown (see `taste::cooling`).
pub struct Keep<'a> {
    pub excluded: &'a dyn Fn(&Track) -> bool,
    pub cooling: &'a dyn Fn(&Track) -> bool,
}

/// `base` (made around `seed` for `surface` and `intent`) with blendable uploads from
/// `found` put in by `budget` (see `place`), gating `RemixOrFlip` by `intent` and
/// `remix_score`. A plain reupload of a record in `base` is dropped, or, for a listener
/// who prefers uploads, takes that record's place.
pub fn blend_found(
    seed: &Track,
    mut base: Vec<Track>,
    found: Vec<Candidate>,
    surface: Surface,
    intent: Intent,
    remix_score: f32,
    budget: &Budget,
    regional: bool,
    filed: &dyn Fn(&str) -> Option<bool>,
    keep: &Keep,
) -> Vec<Track> {
    // The seed is a record too, though lists hold it apart: a plain upload of it would
    // play the seed again.
    let records: Vec<Track> = base.iter().filter(|t| !is_upload(t)).chain(Some(seed).filter(|s| !is_upload(s))).cloned().collect();
    let cx = Context { artist: artist_of(seed).to_lowercase(), records: &records, surface, allowed_mods: crate::dig::track_modifiers(seed), regional };
    let local_leak = crate::local::is_local(&seed.uri) && title_class(seed) == Some(UploadClass::UnreleasedOrDemo);
    let anchor = if is_upload(seed) || local_leak || intent == Intent::Unreleased { 0 } else { 2 };
    let mut extras: Vec<(Track, UploadClass)> = Vec::new();
    let mut swapped = vec![false; base.len()];
    let mut uploads = base.iter().filter(|t| is_upload(t)).count();
    for c in found {
        let t = &c.track;
        if t.uri.is_empty() || !is_upload(t) || t.uri == seed.uri || (keep.excluded)(t) || crate::dig::unwanted(t) || (keep.cooling)(t) || base.iter().any(|b| b.uri == t.uri) {
            continue;
        }
        let class = classify(&c, &cx, filed(music_id(t)));
        // One of each version: a live take is not the same as the plain upload.
        if extras.iter().any(|(x, xc)| x.uri == t.uri || (*xc == class && crate::search::one_song(x, t))) {
            continue;
        }
        match class {
            UploadClass::Junk => {}
            UploadClass::StudioDuplicate => {
                // Standing in for the record it copies: never before the anchor, never
                // past the budget, and spaced as any upload (else dropped; a copy of the
                // seed, which isn't in `base`, always is).
                if budget.prefers_uploads() && uploads < budget.uploads {
                    let at = base.iter().enumerate().position(|(i, r)| i >= anchor && !swapped[i] && !is_upload(r) && crate::search::one_song(r, t));
                    if let Some(at) = at.filter(|&at| fits_at(&base, at, budget)) {
                        base[at] = c.track;
                        swapped[at] = true;
                        uploads += 1;
                    }
                }
            }
            class if class_allowed(class, intent, remix_score) => extras.push((c.track, class)),
            _ => {}
        }
    }
    let now = crate::now_secs();
    let wanted = match intent {
        Intent::Unreleased => Some(UploadClass::UnreleasedOrDemo),
        Intent::Live => Some(UploadClass::LiveOrSession),
        Intent::Remix => Some(UploadClass::RemixOrFlip),
        Intent::Studio => None,
    };
    let extras: Vec<Track> = if let Some(target) = wanted {
        let (mut primary, mut rest): (Vec<Track>, Vec<Track>) = (Vec::new(), Vec::new());
        for (t, c) in extras {
            if c == target {
                primary.push(t);
            } else {
                rest.push(t);
            }
        }
        crate::taste::rerank(&mut primary, now);
        crate::taste::rerank(&mut rest, now);
        primary.extend(rest);
        primary
    } else {
        let mut list: Vec<Track> = extras.into_iter().map(|(t, _)| t).collect();
        crate::taste::rerank(&mut list, now);
        list
    };
    place(base, extras, budget, anchor)
}

/// `base`, made around `seed` for `surface` and `intent`, with the listener's share of
/// uploads blended in (see `blend_found`). A studio list made around an upload is made
/// of uploads already (left as it is), while explicit `Unreleased`/`Live`/`Remix`
/// sessions still blend matching cuts. `excluded`: what the list keeps out by its own rules.
pub fn blend_with_intent(seed: &Track, base: Vec<Track>, surface: Surface, intent: Intent, excluded: &dyn Fn(&Track) -> bool) -> Vec<Track> {
    if is_upload(seed) && intent == Intent::Studio {
        return base;
    }
    let now = crate::now_secs();
    let budget = budget_for(&crate::taste::source_taste(now), if base.is_empty() { 12 } else { base.len() }, intent);
    if budget.uploads == 0 {
        return base;
    }
    let remix_score = crate::taste::upload_class_score("upload:remix", now);
    let found = candidates(&Web, seed, surface, now as usize / 600, intent);
    let lanes = [Lane::Sound, Lane::Local, Lane::Mix].map(|l| found.iter().filter(|c| c.lane == l).count());
    let cooling = |t: &Track| crate::taste::cooling(t, now);
    let out = blend_found(seed, base, found, surface, intent, remix_score, &budget, crate::dig::regional_ok(), &|id| Web.filed(id), &Keep { excluded, cooling: &cooling });
    crate::trace(&format!("blend: {:?} {:?} {:?} listener ({:.0}%), {} uploads allowed, found {} SoundCloud / {} here / {} mix, {} in", surface, intent, budget.listener, budget.ratio * 100.0, budget.uploads, lanes[0], lanes[1], lanes[2], out.iter().filter(|t| is_upload(t)).count()));
    out
}

/// `base`, made around `seed` for `surface`, with the listener's share of uploads
/// blended in using the seed's derived `Intent` (see `blend_with_intent`).
pub fn blend(seed: &Track, base: Vec<Track>, surface: Surface, excluded: &dyn Fn(&Track) -> bool) -> Vec<Track> {
    let intent = intent_for(seed, None, &[]);
    blend_with_intent(seed, base, surface, intent, excluded)
}

/// How many of Home's 24 "New finds" may be what blending adds there (loved artists'
/// live takes, unreleased cuts and remixes, and SoundCloud's): four at most, fewer for
/// a listener who mostly plays records.
pub fn home_cap() -> usize {
    upload_budget(&crate::taste::source_taste(crate::now_secs()), 24).uploads.min(4)
}

/// Whether a YouTube upload Home's "New finds" would leave out as by an artist just
/// played may come in after all: YouTube already said it is music (`music.json`, never
/// asked here) and it is a live take, an unreleased cut or (when liked) a remix, not junk.
/// Never one of the `seeds` themselves, nor one cooling down (see `taste::cooling`).
pub fn home_relaxed(t: &Track, seeds: &[Track], allowed_mods: &[&'static str], regional: bool) -> bool {
    let now = crate::now_secs();
    home_relaxed_with(t, seeds, allowed_mods, regional, crate::youtube::filed_known(music_id(t)), crate::taste::cooling(t, now), crate::taste::upload_class_score("upload:remix", now))
}

fn home_relaxed_with(t: &Track, seeds: &[Track], allowed_mods: &[&'static str], regional: bool, music: Option<bool>, cooling: bool, remix_score: f32) -> bool {
    if music != Some(true) || !crate::youtube::is_video(&t.uri) || cooling || seeds.iter().any(|s| s.uri == t.uri) || crate::dig::unwanted(t) {
        return false;
    }
    let cx = Context { artist: String::new(), records: &[], surface: Surface::Home, allowed_mods: allowed_mods.to_vec(), regional };
    let c = Candidate { track: t.clone(), plays: None, lane: Lane::Mix, by_artist_search: false };
    let class = classify(&c, &cx, music);
    class.distinct_version() && class_allowed(class, Intent::Studio, remix_score)
}

/// SoundCloud finds for Home around `seed` (an artist played lately): one search at
/// most (kept six hours) and what was kept before, classified as for any list. Not
/// `heard` (songs played or saved), nor junk, nor plain uploads of them.
pub fn home_sound(seed: &Track, heard: &[Track], allowed_mods: &[&'static str], regional: bool) -> Vec<Track> {
    let now = crate::now_secs();
    let intent = intent_for(seed, None, &[]);
    home_sound_with(&Web, seed, heard, allowed_mods, regional, now as usize / 86_400, intent, crate::taste::upload_class_score("upload:remix", now))
}

fn home_sound_with(src: &impl Lanes, seed: &Track, heard: &[Track], allowed_mods: &[&'static str], regional: bool, turn: usize, intent: Intent, remix_score: f32) -> Vec<Track> {
    let cx = Context { artist: artist_of(seed).to_lowercase(), records: heard, surface: Surface::Home, allowed_mods: allowed_mods.to_vec(), regional };
    let now = crate::now_secs();
    let mut out: Vec<Track> = Vec::new();
    for c in candidates(src, seed, Surface::Home, turn, intent) {
        let t = &c.track;
        if !crate::youtube::is_sound(&t.uri) || heard.iter().any(|h| h.uri == t.uri) || out.iter().any(|o| o.uri == t.uri) || crate::dig::unwanted(t) || crate::taste::cooling(t, now) {
            continue;
        }
        let class = classify(&c, &cx, src.filed(music_id(t)));
        if class_allowed(class, intent, remix_score) {
            out.push(c.track);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn t(uri: &str, name: &str, by: &str, ms: u32) -> Track {
        Track { uri: uri.into(), name: name.into(), artists: by.into(), duration_ms: ms, ..Default::default() }
    }

    fn cand(track: Track, plays: Option<u64>, by_artist_search: bool) -> Candidate {
        Candidate { track, plays, lane: Lane::Sound, by_artist_search }
    }

    fn cx<'a>(records: &'a [Track], surface: Surface, mods: Vec<&'static str>) -> Context<'a> {
        Context { artist: "frank ocean".into(), records, surface, allowed_mods: mods, regional: false }
    }

    fn class_of(name: &str, uri: &str, ms: u32, plays: Option<u64>) -> UploadClass {
        classify(&cand(t(uri, name, "Frank Ocean", ms), plays, false), &cx(&[], Surface::Radio, vec![]), None)
    }

    #[test]
    fn classifies_versions_and_originals() {
        assert_eq!(class_of("Pink + White (Live at Tiny Desk)", "youtube:aaaaaaaaaaa", 300_000, Some(50_000)), UploadClass::LiveOrSession);
        assert_eq!(class_of("Nikes - COLORS show", "youtube:aaaaaaaaaab", 240_000, None), UploadClass::LiveOrSession);
        assert_eq!(class_of("Ivy (Unreleased Demo)", "soundcloud:1", 200_000, Some(4_000)), UploadClass::UnreleasedOrDemo);
        assert_eq!(class_of("Thinkin Bout You [leaked v1]", "soundcloud:2", 200_000, Some(4_000)), UploadClass::UnreleasedOrDemo);
        assert_eq!(class_of("Novacane (Kaytranada Remix)", "soundcloud:3", 250_000, Some(9_000)), UploadClass::RemixOrFlip);
        assert_eq!(class_of("Lost (club edit)", "soundcloud:4", 250_000, Some(9_000)), UploadClass::RemixOrFlip);
        // A radio edit is the record as heard on air, not a flip.
        assert_eq!(class_of("Lost (Radio Edit)", "soundcloud:5", 210_000, Some(9_000)), UploadClass::UndergroundOriginal);
        assert_eq!(class_of("Night Drive", "soundcloud:6", 210_000, Some(9_000)), UploadClass::UndergroundOriginal);
        // "Olive" is not "live".
        assert_eq!(class_of("Olive Tree", "soundcloud:7", 210_000, Some(9_000)), UploadClass::UndergroundOriginal);
    }

    #[test]
    fn junk_is_never_blended() {
        for name in [
            "Frank Ocean Interview 2024",
            "Podcast Episode 12",
            "Reacting to Blonde - REACTION",
            "Frank Ocean Type Beat - Ivy [FREE]",
            "Pink Matter (AI Cover)",
            "Nights (Karaoke Version)",
            "Nights 8D AUDIO",
            "Nights Bass Boosted",
            "Blonde Full Album",
            "Nights 1 Hour Loop",
            "Frank vs Kanye",
            "Nights (Piano Tutorial)",
            "Nights lullaby version",
            "Nights cover by someone",
            "Nights suno remix",
        ] {
            assert_eq!(class_of(name, "soundcloud:9", 200_000, Some(90_000)), UploadClass::Junk, "{name}");
        }
        // YouTube said it isn't music: out, whatever it is called.
        assert_eq!(classify(&cand(t("youtube:bbbbbbbbbbb", "Nights (Live)", "Frank Ocean", 300_000), None, false), &cx(&[], Surface::Radio, vec![]), Some(false)), UploadClass::Junk);
        // Regional spam, unless this listener wants it.
        let regional = cand(t("youtube:ccccccccccc", "Nights Punjabi Remix", "Frank Ocean", 200_000), None, false);
        assert_eq!(classify(&regional, &cx(&[], Surface::Radio, vec![]), None), UploadClass::Junk);
        let mut wants = cx(&[], Surface::Radio, vec![]);
        wants.regional = true;
        assert_eq!(classify(&regional, &wants, None), UploadClass::RemixOrFlip);
    }

    #[test]
    fn slowed_and_reverb_only_after_a_seed_that_is() {
        let slowed = cand(t("soundcloud:10", "Nights (Slowed + Reverb)", "Frank Ocean", 300_000), Some(20_000), false);
        assert_eq!(classify(&slowed, &cx(&[], Surface::Autoplay, vec![]), None), UploadClass::Junk);
        assert_eq!(classify(&slowed, &cx(&[], Surface::Autoplay, vec!["slowed", "reverb"]), None), UploadClass::UndergroundOriginal);
        let nightcore = cand(t("soundcloud:11", "Nights nightcore", "Frank Ocean", 200_000), Some(20_000), false);
        assert_eq!(classify(&nightcore, &cx(&[], Surface::Autoplay, vec!["slowed"]), None), UploadClass::Junk);
    }

    #[test]
    fn length_and_plays_floors() {
        // Too short, too long; a live take may run to fifteen minutes.
        assert_eq!(class_of("Interlude", "soundcloud:12", 60_000, Some(9_000)), UploadClass::Junk);
        assert_eq!(class_of("Long One", "soundcloud:13", 700_000, Some(9_000)), UploadClass::Junk);
        assert_eq!(class_of("Long One (Live)", "soundcloud:14", 700_000, Some(9_000)), UploadClass::LiveOrSession);
        assert_eq!(class_of("Long One (Live)", "soundcloud:15", 950_000, Some(9_000)), UploadClass::Junk);
        // Unknown length or plays: nothing said against it.
        assert_eq!(class_of("Quiet One", "soundcloud:16", 0, None), UploadClass::UndergroundOriginal);
        // YouTube needs 3 000 views; SoundCloud 1 000 plays, 500 in Dig.
        assert_eq!(class_of("Quiet One", "youtube:ddddddddddd", 200_000, Some(2_999)), UploadClass::Junk);
        assert_eq!(class_of("Quiet One", "youtube:ddddddddddd", 200_000, Some(3_000)), UploadClass::UndergroundOriginal);
        assert_eq!(class_of("Quiet One", "soundcloud:17", 200_000, Some(999)), UploadClass::Junk);
        let dig = cand(t("soundcloud:17", "Quiet One", "Frank Ocean", 200_000), Some(600), false);
        assert_eq!(classify(&dig, &cx(&[], Surface::Dig, vec![]), None), UploadClass::UndergroundOriginal);
        assert_eq!(classify(&dig, &cx(&[], Surface::Radio, vec![]), None), UploadClass::Junk);
    }

    #[test]
    fn an_artist_search_must_credit_the_artist() {
        let stranger = cand(t("soundcloud:18", "Ocean Waves Sleep Sounds", "relaxbot", 200_000), Some(90_000), true);
        assert_eq!(classify(&stranger, &cx(&[], Surface::Radio, vec![]), None), UploadClass::Junk);
        let theirs = cand(t("soundcloud:19", "Frank Ocean - Lens (Remix)", "dj someone", 200_000), Some(90_000), true);
        assert_eq!(classify(&theirs, &cx(&[], Surface::Radio, vec![]), None), UploadClass::RemixOrFlip);
    }

    #[test]
    fn plain_reuploads_are_duplicates_but_versions_are_not() {
        let records = vec![t("deezer:1", "Nights", "Frank Ocean", 307_000)];
        let reupload = cand(t("youtube:eeeeeeeeeee", "Nights", "Frank Ocean", 307_500), None, false);
        assert_eq!(classify(&reupload, &cx(&records, Surface::Radio, vec![]), None), UploadClass::StudioDuplicate);
        let live = cand(t("youtube:fffffffffff", "Nights (Live)", "Frank Ocean", 307_500), None, false);
        assert_eq!(classify(&live, &cx(&records, Surface::Radio, vec![]), None), UploadClass::LiveOrSession);
    }

    fn src(share: f32) -> SourceTaste {
        SourceTaste { record: 1.0 - share, yt_upload: share / 2.0, soundcloud: share / 2.0, updated_at: 0 }
    }

    #[test]
    fn budgets_follow_the_listeners_share_of_uploads() {
        let studio = upload_budget(&src(0.02), 12);
        assert_eq!((studio.listener, studio.max_run, studio.min_gap), (Listener::Studio, 1, 4));
        assert!((1..=2).contains(&studio.uploads), "{studio:?}");
        assert!((5..=8).contains(&upload_budget(&src(0.02), 50).uploads));
        let mixed = upload_budget(&src(0.20), 12);
        assert_eq!((mixed.listener, mixed.max_run, mixed.min_gap), (Listener::Mixed, 2, 2));
        assert!((0.20..=0.35).contains(&mixed.ratio) && (2..=4).contains(&mixed.uploads), "{mixed:?}");
        let heavy = upload_budget(&src(0.70), 12);
        assert_eq!(heavy.listener, Listener::UploadHeavy);
        assert!((0.35..=0.50).contains(&heavy.ratio) && (4..=6).contains(&heavy.uploads), "{heavy:?}");
        assert!(heavy.prefers_uploads() && !mixed.prefers_uploads());
        // Nothing heard yet: a studio listener.
        assert_eq!(upload_budget(&SourceTaste::default(), 12).listener, Listener::Studio);
    }

    fn records(n: usize) -> Vec<Track> {
        (0..n).map(|i| t(&format!("deezer:{i}"), &format!("Song {i}"), &format!("Artist {i}"), 200_000)).collect()
    }

    fn uploads(n: usize) -> Vec<Track> {
        (0..n).map(|i| t(&format!("soundcloud:{}", 100 + i), &format!("Cut {i}"), &format!("Uploader {i}"), 200_000)).collect()
    }

    /// Slots holding an upload.
    fn slots(list: &[Track]) -> Vec<usize> {
        list.iter().enumerate().filter(|(_, t)| is_upload(t)).map(|(i, _)| i).collect()
    }

    /// The longest run of uploads, and the fewest records between two runs.
    fn spacing(list: &[Track]) -> (usize, usize) {
        let (mut longest, mut run, mut gap, mut fewest, mut seen) = (0, 0, 0, usize::MAX, false);
        for t in list {
            if is_upload(t) {
                if run == 0 && seen {
                    fewest = fewest.min(gap);
                }
                run += 1;
                seen = true;
                gap = 0;
                longest = longest.max(run);
            } else {
                run = 0;
                gap += 1;
            }
        }
        (longest, fewest)
    }

    #[test]
    fn placement_anchors_on_records_and_keeps_the_spacing() {
        for (share, max_run, min_gap) in [(0.02, 1, 4), (0.20, 2, 2), (0.30, 2, 2), (0.70, 3, 1)] {
            let budget = upload_budget(&src(share), 12);
            let out = place(records(12), uploads(10), &budget, 2);
            assert_eq!(out.len(), 12);
            let at = slots(&out);
            assert_eq!(at.len(), budget.uploads, "share {share}: {at:?}");
            assert!(at.iter().all(|&i| i >= 2), "slots 0 and 1 stay records after a record: {at:?}");
            assert!((2..=4).contains(&at[0]), "the first upload comes in around slot 2 to 4: {at:?}");
            let (longest, fewest) = spacing(&out);
            assert!(longest <= max_run && (fewest == usize::MAX || fewest >= min_gap), "share {share}: {at:?}");
        }
        // Fewer uploads found than allowed: as many as there are, the rest records.
        let out = place(records(12), uploads(1), &upload_budget(&src(0.70), 12), 2);
        assert_eq!(slots(&out), vec![2]);
        // Uploads already in the list count toward the budget.
        let mut base = records(12);
        base[5] = uploads(1).remove(0);
        base[5].uri = "youtube:already0000".into();
        let out = place(base, uploads(5), &upload_budget(&src(0.02), 12), 2);
        assert_eq!(slots(&out).len(), 2);
    }

    struct Fake {
        sound: Vec<(Track, u64)>,
        kept: Vec<(Track, u64)>,
        local: Vec<Track>,
        mix: Vec<Track>,
        open: bool,
        calm: bool,
        sound_asks: Cell<usize>,
        mix_asks: Cell<usize>,
    }

    impl Fake {
        fn new() -> Fake {
            Fake { sound: Vec::new(), kept: Vec::new(), local: Vec::new(), mix: Vec::new(), open: true, calm: true, sound_asks: Cell::new(0), mix_asks: Cell::new(0) }
        }
    }

    impl Lanes for Fake {
        fn sound(&self, _: &str) -> Vec<(Track, u64)> {
            self.sound_asks.set(self.sound_asks.get() + 1);
            self.sound.clone()
        }
        fn sound_kept(&self, _: &str) -> Vec<(Track, u64)> {
            self.kept.clone()
        }
        fn local(&self) -> Vec<Track> {
            self.local.clone()
        }
        fn matched(&self, _: &Track) -> Option<String> {
            Some("seedvideo01".into())
        }
        fn mix(&self, _: &str) -> Vec<Track> {
            self.mix_asks.set(self.mix_asks.get() + 1);
            self.mix.clone()
        }
        fn sound_open(&self) -> bool {
            self.open
        }
        fn youtube_calm(&self) -> bool {
            self.calm
        }
        fn filed(&self, _: &str) -> Option<bool> {
            None
        }
    }

    fn seed() -> Track {
        t("deezer:seed", "Nights", "Frank Ocean", 307_000)
    }

    fn no(_: &Track) -> bool {
        false
    }

    #[test]
    fn lanes_blend_soundcloud_local_and_mix_with_no_player_check() {
        let mut src = Fake::new();
        src.sound = vec![
            (t("soundcloud:201", "Frank Ocean - Nights (Live at Coachella)", "fan", 400_000), 40_000),
            (t("soundcloud:202", "Frank Ocean Type Beat", "beats", 180_000), 90_000),
            (t("soundcloud:203", "Frank Ocean - Ivy (Remix)", "dj", 200_000), 12_000),
            (t("soundcloud:205", "Frank Ocean - Chanel (Acoustic)", "fan2", 210_000), 15_000),
        ];
        src.kept = vec![(t("soundcloud:204", "Frank Ocean - Pyramids (Unreleased)", "vault", 300_000), 8_000)];
        src.local = vec![t("youtube:localvid001", "Nights (Live)", "Frank Ocean", 310_000), t("youtube:otherartist", "Other Song", "Somebody Else", 200_000)];
        src.mix = vec![t("youtube:seedvideo01", "Nights", "Frank Ocean", 307_000), t("youtube:mixvideo001", "Self Control", "Frank Ocean", 250_000)];
        let found = candidates(&src, &seed(), Surface::Autoplay, 0, Intent::Studio);
        assert_eq!((src.sound_asks.get(), src.mix_asks.get()), (1, 1), "one SoundCloud search and one mix per seed");
        assert!(!found.iter().any(|c| c.track.uri == "youtube:seedvideo01"), "the seed's own video is not its own pick");
        assert!(!found.iter().any(|c| c.track.uri == "youtube:otherartist"), "the local lane keeps to the seed's artist");
        let lanes: Vec<Lane> = found.iter().map(|c| c.lane).collect();
        assert!(lanes.contains(&Lane::Sound) && lanes.contains(&Lane::Local) && lanes.contains(&Lane::Mix), "{lanes:?}");
        let budget = upload_budget(&src_share(0.30), 12);
        let out = crate::youtube::with_fresh_checks(|| {
            let before = crate::youtube::checks_left_for(crate::youtube::Spend::Listed);
            let out = blend_found(&seed(), records(12), found, Surface::Autoplay, Intent::Studio, 0.0, &budget, false, &|id| src.filed(id), &Keep { excluded: &no, cooling: &no });
            assert_eq!(crate::youtube::checks_left_for(crate::youtube::Spend::Listed), before, "no player check spent");
            out
        });
        assert_eq!(out.len(), 12);
        let came: Vec<&str> = out.iter().filter(|t| is_upload(t)).map(|t| t.uri.as_str()).collect();
        assert_eq!(came.len(), budget.uploads, "{came:?}");
        assert!(!came.contains(&"soundcloud:202"), "a type beat never comes in");
        assert!(!came.contains(&"soundcloud:203"), "a remix stays out on Studio without remix taste");
        assert!(came.iter().any(|u| u.starts_with("soundcloud:")), "SoundCloud reaches a record's autoplay: {came:?}");
    }

    fn src_share(share: f32) -> SourceTaste {
        src(share)
    }

    #[test]
    fn lanes_ask_nothing_while_services_hold_back() {
        let mut src = Fake::new();
        src.open = false;
        src.calm = false;
        src.kept = vec![(t("soundcloud:204", "Frank Ocean - Pyramids (Unreleased)", "vault", 300_000), 8_000)];
        let found = candidates(&src, &seed(), Surface::Radio, 0, Intent::Studio);
        assert_eq!((src.sound_asks.get(), src.mix_asks.get()), (0, 0));
        assert_eq!(found.len(), 1, "what was kept still comes, at no cost");
        // Home never takes a YouTube mix, calm or not.
        let src = Fake::new();
        candidates(&src, &seed(), Surface::Home, 0, Intent::Studio);
        assert_eq!(src.mix_asks.get(), 0);
        // An upload seed's list is its own platform's already: no mix of a mix.
        let src = Fake::new();
        candidates(&src, &t("youtube:somevideo01", "Nights", "Frank Ocean", 307_000), Surface::Autoplay, 0, Intent::Studio);
        assert_eq!(src.mix_asks.get(), 0);
    }

    #[test]
    fn duplicates_drop_or_stand_in_and_versions_stay() {
        let mut base = records(11);
        base.insert(3, t("deezer:nights", "Nights", "Frank Ocean", 307_000));
        let found = vec![
            cand(t("youtube:reupload001", "Nights", "Frank Ocean", 307_400), None, false),
            cand(t("youtube:liveversion", "Nights (Live)", "Frank Ocean", 320_000), None, false),
        ];
        let mixed = upload_budget(&src(0.20), 12);
        let out = blend_found(&seed(), base.clone(), found.clone(), Surface::Radio, Intent::Studio, 0.0, &mixed, false, &|_| None, &Keep { excluded: &no, cooling: &no });
        let uris: Vec<&str> = out.iter().map(|t| t.uri.as_str()).collect();
        assert!(!uris.contains(&"youtube:reupload001") && uris.contains(&"deezer:nights"), "{uris:?}");
        assert!(uris.contains(&"youtube:liveversion"), "a live take is its own version: {uris:?}");
        // A listener who prefers uploads hears the upload in the record's place.
        let heavy = upload_budget(&src(0.70), 12);
        let out = blend_found(&seed(), base, found, Surface::Radio, Intent::Studio, 0.0, &heavy, false, &|_| None, &Keep { excluded: &no, cooling: &no });
        let uris: Vec<&str> = out.iter().map(|t| t.uri.as_str()).collect();
        assert!(uris.contains(&"youtube:reupload001") && !uris.contains(&"deezer:nights"), "{uris:?}");
    }

    #[test]
    fn returning_listener_blends_without_checks_and_keeps_cooldowns_and_passes() {
        // A returning listener: history of records with some uploads, a song turned
        // down, an artist cooling down after skips.
        let mut model = crate::taste::TasteModel::new();
        let now = 1_900_000_000;
        for i in 0..40 {
            model.sources.add(&format!("deezer:{i}"), 1.0, now - 86_400);
        }
        for i in 0..10 {
            model.sources.add(&format!("soundcloud:{i}"), 1.0, now - 86_400);
        }
        let cooled = t("soundcloud:301", "Lens (Live)", "Cooled Uploader", 260_000);
        model.artists.insert(crate::taste::artist_key(&cooled), crate::taste::Affinity { score: -0.4, updated_at: now, cooldown_until: now + 3_600, ..Default::default() });
        let budget = upload_budget(&model.source_taste(now), 12);
        assert_eq!(budget.listener, Listener::Mixed);
        let passed = t("soundcloud:302", "Frank Ocean - Ivy (Remix)", "dj", 220_000);
        let fine = t("soundcloud:303", "Frank Ocean - Pyramids (Unreleased)", "vault", 300_000);
        let heard = t("youtube:heardbefore", "Frank Ocean - Solo (Live)", "Frank Ocean", 260_000);
        let found: Vec<Candidate> = [cooled.clone(), passed.clone(), fine.clone(), heard.clone()].into_iter().map(|t| cand(t, Some(50_000), false)).collect();
        let cooling = |t: &Track| model.cooling(t, now, true);
        let excluded = |t: &Track| t.uri == passed.uri || t.uri == heard.uri;
        let out = crate::youtube::with_fresh_checks(|| {
            let before = crate::youtube::checks_left_for(crate::youtube::Spend::Listed);
            let out = blend_found(&seed(), records(12), found, Surface::Radio, Intent::Studio, 0.0, &budget, false, &|_| None, &Keep { excluded: &excluded, cooling: &cooling });
            assert_eq!(crate::youtube::checks_left_for(crate::youtube::Spend::Listed), before);
            out
        });
        let came: Vec<&str> = out.iter().filter(|t| is_upload(t)).map(|t| t.uri.as_str()).collect();
        assert_eq!(came, vec![fine.uri.as_str()], "cooling, turned-down and heard uploads stay out");
        // Once the cooldown is over (and its ramp), the cooled one may come again.
        assert!(!model.cooling(&cooled, now + 3_600 + 86_400, true));
        // With skip memory off, cooldowns don't hold it back.
        assert!(!model.cooling(&cooled, now, false));
    }

    #[test]
    fn home_relaxes_only_checked_versions_of_loved_artists() {
        let live = t("youtube:homelive001", "Frank Ocean - Nights (Live at Tiny Desk)", "NPR Music", 400_000);
        assert!(home_relaxed_with(&live, &[], &[], false, Some(true), false, 0.0));
        // Unchecked or not music: Home keeps to the music filter's word.
        assert!(!home_relaxed_with(&live, &[], &[], false, None, false, 0.0));
        assert!(!home_relaxed_with(&live, &[], &[], false, Some(false), false, 0.0));
        // A plain upload of a song just played stays out as before.
        let plain = t("youtube:homeplain01", "Frank Ocean - Nights", "someone", 307_000);
        assert!(!home_relaxed_with(&plain, &[], &[], false, Some(true), false, 0.0));
        let junk = t("youtube:homejunk001", "Frank Ocean - Nights (Live) REACTION", "someone", 400_000);
        assert!(!home_relaxed_with(&junk, &[], &[], false, Some(true), false, 0.0));
    }

    #[test]
    fn home_soundcloud_finds_keep_out_junk_heard_and_youtube() {
        let mut src = Fake::new();
        src.sound = vec![
            (t("soundcloud:401", "Frank Ocean - Nights (Live)", "fan", 400_000), 40_000),
            (t("soundcloud:402", "Frank Ocean podcast", "talk", 3_000_000), 40_000),
            (t("soundcloud:403", "Frank Ocean - Ivy (Flip)", "dj", 200_000), 500),
        ];
        src.local = vec![t("youtube:localvid002", "Frank Ocean - Nights (Live)", "Frank Ocean", 310_000)];
        let heard = vec![t("soundcloud:404", "Frank Ocean - Solo (Remix)", "dj", 200_000)];
        src.kept = vec![(heard[0].clone(), 9_000)];
        let out = home_sound_with(&src, &seed(), &heard, &[], false, 0, Intent::Studio, 0.0);
        let uris: Vec<&str> = out.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(uris, vec!["soundcloud:401"]);
        assert_eq!(src.mix_asks.get(), 0);
    }

    fn keep_all() -> Keep<'static> {
        Keep { excluded: &no, cooling: &no }
    }

    fn uris(list: &[Track]) -> Vec<&str> {
        list.iter().map(|t| t.uri.as_str()).collect()
    }

    #[test]
    fn a_plain_upload_of_the_seed_never_plays_it_again_but_its_live_take_may() {
        // Lists hold the seed apart from `base` (Radio, autoplay, For You).
        let found = || vec![cand(t("youtube:seedreup001", "Nights", "Frank Ocean", 307_300), None, false), cand(t("youtube:seedlive001", "Nights (Live)", "Frank Ocean", 330_000), None, false)];
        for share in [0.20, 0.70] {
            let out = blend_found(&seed(), records(12), found(), Surface::Radio, Intent::Studio, 0.0, &upload_budget(&src(share), 12), false, &|_| None, &keep_all());
            let u = uris(&out);
            assert!(!u.contains(&"youtube:seedreup001") && u.contains(&"youtube:seedlive001"), "share {share}: {u:?}");
        }
    }

    #[test]
    fn an_upload_standing_in_for_a_record_keeps_the_anchor_and_the_budget() {
        let base = records(12);
        let budget = Budget { listener: Listener::UploadHeavy, ratio: 0.1, uploads: 1, max_run: 3, min_gap: 1 };
        let found: Vec<Candidate> = [0, 4, 7, 10].into_iter().map(|i| cand(t(&format!("youtube:dupof{i:06}"), &format!("Song {i}"), &format!("Artist {i}"), 200_000), None, false)).collect();
        let out = blend_found(&seed(), base, found, Surface::Radio, Intent::Studio, 0.0, &budget, false, &|_| None, &keep_all());
        assert_eq!(out[0].uri, "deezer:0", "slot 0 stays the record after a record seed");
        let at = slots(&out);
        assert_eq!(at.len(), 1, "no more uploads than the budget: {:?}", uris(&out));
        assert!(at[0] >= 2);
    }

    #[test]
    fn an_empty_list_gives_the_budgets_uploads_whatever_the_anchor() {
        let budget = upload_budget(&src(0.20), 12);
        let out = place(Vec::new(), uploads(10), &budget, 2);
        assert_eq!(out.len(), budget.uploads);
        assert!(budget.uploads > 0);
    }

    #[test]
    fn uploads_put_in_keep_their_spacing_from_uploads_the_list_already_has() {
        for (share, at) in [(0.02, &[3usize][..]), (0.20, &[3, 4]), (0.20, &[5]), (0.70, &[2, 3, 4])] {
            let budget = upload_budget(&src(share), 12);
            let mut base = records(12);
            for &i in at {
                base[i] = t(&format!("youtube:already{i:04}"), &format!("Had {i}"), &format!("Had Artist {i}"), 200_000);
            }
            let out = place(base, uploads(10), &budget, 2);
            let (longest, fewest) = spacing(&out);
            assert!(longest <= budget.max_run && (fewest == usize::MAX || fewest >= budget.min_gap), "share {share}, had {at:?}: {:?}", slots(&out));
            assert!(slots(&out).len() <= budget.uploads.max(at.len()));
        }
    }

    #[test]
    fn songs_named_cover_or_colors_are_songs() {
        for name in ["Cover Me Up", "Under Cover of Darkness", "Cover Girl", "Cover Me", "True Colors", "Colors"] {
            assert_eq!(class_of(name, "soundcloud:501", 230_000, Some(9_000)), UploadClass::UndergroundOriginal, "{name}");
        }
        assert_eq!(class_of("Nights | A COLORS SHOW", "youtube:colorsshow1", 230_000, Some(90_000)), UploadClass::LiveOrSession);
        assert_eq!(class_of("Nights (COLORS)", "youtube:colorsshow2", 230_000, Some(90_000)), UploadClass::LiveOrSession);
        for name in ["Nights (Cover)", "Nights [cover]", "Nights piano cover", "Nights - Cover", "Nights cover", "Nights cover version", "Nights female cover"] {
            assert_eq!(class_of(name, "soundcloud:502", 230_000, Some(9_000)), UploadClass::Junk, "{name}");
        }
    }

    #[test]
    fn one_of_each_version_comes_in() {
        let found = vec![
            cand(t("youtube:ivyplain001", "Ivy", "Frank Ocean", 249_000), None, false),
            cand(t("youtube:ivylive0001", "Ivy (Live)", "Frank Ocean", 249_800), None, false),
            cand(t("soundcloud:ivyplain2", "Ivy", "Frank Ocean", 249_500), Some(9_000), false),
        ];
        let out = blend_found(&seed(), records(12), found, Surface::Radio, Intent::Studio, 0.0, &upload_budget(&src(0.70), 12), false, &|_| None, &keep_all());
        let u = uris(&out);
        assert!(u.contains(&"youtube:ivyplain001") && u.contains(&"youtube:ivylive0001"), "the live take stays beside the plain upload: {u:?}");
        assert!(!u.contains(&"soundcloud:ivyplain2"), "the same plain upload twice comes once: {u:?}");
    }

    #[test]
    fn blended_uploads_never_sit_beside_the_same_artist() {
        let mut base = records(12);
        base[3] = t("deezer:frank3", "Thinkin Bout You", "Frank Ocean", 200_000);
        let extras: Vec<Track> = (0..6).map(|i| t(&format!("soundcloud:{}", 600 + i), &format!("Frank Cut {i}"), "Frank Ocean", 200_000)).collect();
        let out = place(base, extras, &upload_budget(&src(0.70), 12), 2);
        assert!(slots(&out).len() >= 2, "{:?}", uris(&out));
        let one = |a: &Track, b: &Track| crate::catalog::one_artist(&crate::catalog::by(a), &crate::catalog::by(b));
        for w in out.windows(2) {
            assert!(!(one(&w[0], &w[1]) && (is_upload(&w[0]) || is_upload(&w[1]))), "{} beside {}: {:?}", w[0].uri, w[1].uri, uris(&out));
        }
    }

    #[test]
    fn home_never_relaxes_a_seed_itself_or_one_cooling_down() {
        let live = t("youtube:homelive002", "Frank Ocean - Nights (Live at Tiny Desk)", "NPR Music", 400_000);
        assert!(home_relaxed_with(&live, &[], &[], false, Some(true), false, 0.0));
        assert!(!home_relaxed_with(&live, &[live.clone()], &[], false, Some(true), false, 0.0));
        assert!(!home_relaxed_with(&live, &[], &[], false, Some(true), true, 0.0));
        let remix = t("youtube:homeremix01", "Frank Ocean - Nights (DJ Remix)", "dj", 240_000);
        assert!(!home_relaxed_with(&remix, &[], &[], false, Some(true), false, 0.0));
        assert!(home_relaxed_with(&remix, &[], &[], false, Some(true), false, 0.30));
    }

    #[test]
    fn intent_detection_handles_studio_unreleased_local_leaks_remix_and_live() {
        let studio = t("spotify:track:s1", "Runaway", "Kanye West", 300_000);
        assert_eq!(intent_for(&studio, None, &[]), Intent::Studio);
        assert_eq!(intent_for(&studio, Some("Late Night Drives"), &[studio.clone()]), Intent::Studio);

        // Local Ye leak tracks and leak playlist titles trigger Intent::Unreleased.
        let local_plain = t("local:ye-1", "Can U Be", "Ye", 210_000);
        let local_v1 = t("local:ye-2", "New Body (v1)", "Ye", 200_000);
        let local_og = t("local:ye-3", "Hurricane (OG Demo)", "Ye", 220_000);
        assert_eq!(intent_for(&local_plain, Some("Ye Leaks"), &[local_plain.clone()]), Intent::Unreleased);
        assert_eq!(intent_for(&local_v1, None, &[]), Intent::Unreleased);
        assert_eq!(intent_for(&local_plain, Some("My Playlist"), &[local_plain.clone(), local_v1.clone(), local_og.clone()]), Intent::Unreleased);

        // Local leak with vault album tag.
        let mut vault_cut = t("local:ye-4", "Chakras", "Ye", 200_000);
        vault_cut.album = "Yandhi Vault".into();
        assert_eq!(intent_for(&vault_cut, None, &[]), Intent::Unreleased);

        // Remix and Live detection (seed or playlist title or track majority).
        let remix = t("soundcloud:r1", "Nights (Kaytranada Flip)", "Frank Ocean", 240_000);
        let live = t("youtube:live0000001", "Nights (Tiny Desk)", "Frank Ocean", 320_000);
        assert_eq!(intent_for(&remix, None, &[]), Intent::Remix);
        assert_eq!(intent_for(&studio, Some("Club Remixes"), &[studio.clone()]), Intent::Remix);
        assert_eq!(intent_for(&live, None, &[]), Intent::Live);
        assert_eq!(intent_for(&studio, Some("Acoustic Sessions"), &[studio.clone()]), Intent::Live);

        // One outlier remix in a large Studio playlist does NOT flip the playlist to Remix.
        let mut mostly_studio: Vec<Track> = (0..8).map(|i| t(&format!("spotify:track:m{i}"), &format!("Track {i}"), "Ye", 200_000)).collect();
        mostly_studio.push(remix.clone());
        assert_eq!(intent_for(&remix, Some("Favorites"), &mostly_studio), Intent::Studio);

        // Regression: generic playlist titles and studio catalog seeds must NEVER false-positive.
        for generic in ["Study Session", "Songs to Live By", "OG Hits", "Workout Edit", "BBC Top 40", "Freestyle Friday", "VIP Lounge", "Dubstep Classics"] {
            assert_eq!(intent_for(&studio, Some(generic), &[studio.clone()]), Intent::Studio, "generic title '{generic}' must stay Studio");
        }
        let live_forever = t("spotify:track:oasis1", "Live Forever", "Oasis", 276_000);
        assert_eq!(intent_for(&live_forever, None, &[]), Intent::Studio, "studio seed 'Live Forever' must stay Studio");
        let studio_remix_seed = t("spotify:track:rmx1", "Flashing Lights (Remix)", "Kanye West", 240_000);
        assert_eq!(intent_for(&studio_remix_seed, None, &[]), Intent::Studio, "single studio catalog record must stay Studio");
        let studio_demo_seed = t("deezer:demo1", "Song (Demo)", "Band", 200_000);
        assert_eq!(intent_for(&studio_demo_seed, None, &[]), Intent::Studio, "single studio catalog demo must stay Studio");
    }

    #[test]
    fn upload_class_tag_avoids_polluting_underground_on_plain_youtube_plays() {
        let plain_yt = t("youtube:plainvid001", "Kanye West - Flashing Lights", "Kanye West", 237_000);
        assert_eq!(upload_class_tag(&plain_yt), None, "plain YouTube play must not pollute upload:underground");
        let sc_plain = t("soundcloud:sc99", "Night Drive", "IndieArtist", 210_000);
        assert_eq!(upload_class_tag(&sc_plain), Some("upload:underground"));
        let yt_throwaway = t("youtube:throwaway01", "Ye - Throwaway Cut", "vault", 190_000);
        assert_eq!(upload_class_tag(&yt_throwaway), Some("upload:underground"));
        let yt_leak = t("youtube:leakvid0001", "Ye - Can U Be (Unreleased)", "vault", 210_000);
        assert_eq!(upload_class_tag(&yt_leak), Some("upload:unreleased"));
    }

    #[test]
    fn sound_queries_follow_session_intent_and_studio_never_queries_remix() {
        let studio = sound_queries("Ye", Intent::Studio);
        assert_eq!(studio, ["Ye", "Ye unreleased", "Ye live"]);
        assert!(studio.iter().all(|q| !q.contains("remix")), "Studio must never query remix: {studio:?}");

        assert_eq!(sound_queries("Ye", Intent::Unreleased), ["Ye", "Ye unreleased", "Ye leak"]);
        assert_eq!(sound_queries("Ye", Intent::Remix), ["Ye", "Ye remix", "Ye flip"]);
        assert_eq!(sound_queries("Ye", Intent::Live), ["Ye", "Ye live", "Ye acoustic"]);
    }

    #[test]
    fn blend_found_gates_remixes_by_intent_and_taste_and_elevates_unreleased() {
        let remix = cand(t("soundcloud:r10", "Ye - Flashing Lights (Club Remix)", "dj", 220_000), Some(30_000), false);
        let leak = cand(t("soundcloud:u10", "Ye - Can U Be (Unreleased Leak)", "vault", 210_000), Some(30_000), false);
        let orig = cand(t("soundcloud:o10", "Ye - Deep Cut", "vault", 210_000), Some(30_000), false);

        // Studio with remix_score <= 0.20 drops RemixOrFlip.
        let studio_budget = budget_for(&src(0.20), 12, Intent::Studio);
        let out_no_remix = blend_found(&seed(), records(12), vec![remix.clone(), leak.clone()], Surface::Autoplay, Intent::Studio, 0.20, &studio_budget, false, &|_| None, &keep_all());
        assert!(!uris(&out_no_remix).contains(&"soundcloud:r10"), "Studio must drop RemixOrFlip when remix_score <= 0.20");
        assert!(uris(&out_no_remix).contains(&"soundcloud:u10"));

        // Studio with remix_score > 0.20 allows RemixOrFlip.
        let out_with_remix = blend_found(&seed(), records(12), vec![remix.clone()], Surface::Autoplay, Intent::Studio, 0.21, &studio_budget, false, &|_| None, &keep_all());
        assert!(uris(&out_with_remix).contains(&"soundcloud:r10"), "Studio allows RemixOrFlip when remix_score > 0.20");

        // Unreleased with local leak seed: budget lifted to >= 50%, anchor = 0, keeps leaks and drops remixes.
        let local_leak = t("local:ye-leak", "New Body (v1)", "Ye", 200_000);
        let unrel_budget = budget_for(&src(0.0), 12, Intent::Unreleased);
        assert!(unrel_budget.ratio >= 0.50 && unrel_budget.uploads >= 6, "unreleased budget not throttled to Studio floor: {unrel_budget:?}");
        let out_unrel = blend_found(&local_leak, records(12), vec![remix.clone(), orig.clone(), leak.clone()], Surface::Autoplay, Intent::Unreleased, 0.25, &unrel_budget, false, &|_| None, &keep_all());
        let u = uris(&out_unrel);
        assert!(!u.contains(&"soundcloud:r10"), "Unreleased drops RemixOrFlip when remix_score <= 0.25: {u:?}");
        assert_eq!(u[0], "soundcloud:u10", "Unreleased local leak anchors at 0 and puts UnreleasedOrDemo first: {u:?}");
        assert!(u.contains(&"soundcloud:o10"), "Unreleased keeps UndergroundOriginal: {u:?}");

        // Unreleased allows RemixOrFlip only when upload:remix > 0.25.
        let out_unrel_remix = blend_found(&local_leak, records(12), vec![remix], Surface::Autoplay, Intent::Unreleased, 0.30, &unrel_budget, false, &|_| None, &keep_all());
        assert!(uris(&out_unrel_remix).contains(&"soundcloud:r10"));
    }

    /// Nothing in this file may spend a YouTube player check or ask `music.youtube.com`:
    /// the music filter's checks and the player's are for the filter and the song playing.
    #[test]
    fn this_file_never_asks_for_a_player_check_or_youtube_music() {
        let me = include_str!("blend.rs");
        // (The code only: these notes may name what it must not do.)
        let code: String = me[..me.find("#[cfg(test)]").unwrap()].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("
");
        for banned in ["music_only", "music_among", "filed_as_music", "player_check", "music_videos", "music.youtube", "search_counted", "direct_search", "video_of"] {
            assert!(!code.contains(banned), "blend.rs must not use {banned}");
        }
    }
}
