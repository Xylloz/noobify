//! Music videos. The picture of a song's official music video (what YouTube itself
//! marks as one) is fetched to a temporary file (deleted when the song is left),
//! decoded by ffmpeg and shown in step with the sound.
//!
//! Whose sound. A song that is the video's own upload plays that upload's audio, and
//! the two are in step by nature. Any other song plays the record: the label's audio,
//! as it was made. Its official video is looked for (`picture_for`), and lined up with
//! the record. When the video is the record's own edit and its place is surely known
//! (`clean`), the picture is shown under the record's sound. When it is not (it opens
//! with a scene, stops for a skit, cuts a verse, or its place is only roughly known),
//! the video is its own telling of the song, and while it is being shown the song
//! plays the video's own sound instead (`voice`), in step by nature. The listener can
//! choose either for a song, and nudge the picture against the record's sound
//! (`Choice`); that is kept in the profile and applied every time.
//!
//! Lining up, and why so. Lengths say too little. Of the videos tried while this was
//! written, the ones a few seconds longer than their records were the record whole
//! behind an intro (7 to 25 s), but one 65 s longer was the record in three pieces
//! around two scenes, and a 13-minute film had the song in no order at all. So the
//! sounds themselves are compared. The video's sound is fetched once (its smallest
//! audio fetched as the picture is, a second or two of work) and both are reduced to
//! an outline: how much the loudness rises in every 20 ms. A cleaned-up edit keeps
//! that outline (a blanked word is a few missing rises among thousands), and it does
//! not depend on how loud either was mastered. Each ten seconds of the record is then
//! looked for in the video (`line_up`), which gives the pieces the record lies in
//! there: one, when the video is the record's own edit, behind an intro or not; one
//! more for every scene the video stops the song for, which the picture then steps
//! over as the song goes on, and one more for every part of the record the video
//! leaves out (a cut), which the song steps over under the video's own sound. Each piece is then settled to the ms on a 2 ms outline,
//! in several stretches of it at once, whose agreement says how sure the place is
//! (`settle`). A video is taken for the song's when three in ten of the record's
//! ten-second parts are the same sound in it (`Fit::holds`); another song, or another
//! take whose parts hardly ever agree, is not, and neither is one whose picture is
//! only a still cover (`moving`). What was found, "none" included, is noted beside the
//! song's audio in the bank and asked once.

use std::collections::{HashMap, HashSet, VecDeque};
use crate::youtube::Spend;
use std::io::Read;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::api::Track;

/// What YouTube says an upload is.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// An official music video.
    Video,
    /// The record itself: the label's audio under a still cover (an "art track").
    Record,
    /// Somebody's upload, or anything else.
    Other,
}

impl Kind {
    /// From YouTube's own name for it ("MUSIC_VIDEO_TYPE_OMV").
    pub fn named(said: &str) -> Self {
        match said {
            "MUSIC_VIDEO_TYPE_OMV" => Kind::Video,
            "MUSIC_VIDEO_TYPE_ATV" => Kind::Record,
            _ => Kind::Other,
        }
    }
}

/// What each upload is, as far as YouTube has said: it never changes, so it is kept
/// on disk and each upload is asked about once, ever.
static KINDS: Mutex<Option<HashMap<String, Kind>>> = Mutex::new(None);

fn kinds_file() -> std::path::PathBuf {
    crate::config::dir().join("kinds.json")
}

fn kinds<R>(f: impl FnOnce(&mut HashMap<String, Kind>) -> R) -> R {
    let mut all = KINDS.lock().unwrap();
    f(all.get_or_insert_with(|| std::fs::read(kinds_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

/// Remembers what YouTube said these uploads are. Search answers carry it for every
/// row, which saves asking about each one.
pub fn note_kinds(found: impl IntoIterator<Item = (String, Kind)>) {
    let json = kinds(|all| {
        let before = all.len();
        all.extend(found);
        (all.len() > before).then(|| serde_json::to_vec(all).ok()).flatten()
    });
    if let Some(json) = json {
        let _ = crate::config::save(kinds_file(), json);
    }
}

/// What this upload is, if YouTube has already said. Never asks.
pub fn known_kind(id: &str) -> Option<Kind> {
    kinds(|all| all.get(id).copied())
}

/// What this upload is, asking YouTube when it is not known yet, from `spend`'s share
/// of the hour's checks (see `youtube::Spend`). `None` when it could not be asked.
pub fn kind(id: &str, spend: Spend) -> Option<Kind> {
    if let Some(known) = known_kind(id) {
        return Some(known);
    }
    let pass = crate::youtube::player_check_for(spend)?;
    crate::youtube::asked("kind");
    let body = serde_json::json!({ "videoId": id, "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en" } } });
    let v = crate::youtube::ask_youtube(&pass, &format!("{}?prettyPrint=false", crate::youtube::CHECKS_URL), Some(&body), 8)?;
    // (An answer without the video's details is a refusal, not a "no": YouTube now
    // and then answers every such question with "sign in to confirm you're not a bot".)
    let details = v["videoDetails"].as_object()?;
    let kind = details.get("musicVideoType").and_then(|said| said.as_str()).map_or(Kind::Other, Kind::named);
    note_kinds([(id.to_owned(), kind)]);
    // (The same answer says what the music check would of the upload: see
    // `youtube::player_answered`.)
    crate::youtube::player_answered(id, &v);
    Some(kind)
}

/// Whether a song has a music video, as far as it has been looked up (see
/// `find_picture`): `None` for one never looked up. Never asks YouTube.
pub fn known_video(track: &Track) -> Option<bool> {
    if let Some(id) = track.uri.strip_prefix("youtube:").filter(|_| crate::youtube::is_track(&track.uri) && !crate::youtube::is_record(&track.uri)) {
        if known_kind(id) == Some(Kind::Video) {
            return Some(true);
        }
    }
    let from = crate::youtube::matched_id(track)?;
    let note = std::fs::read_to_string(crate::youtube::video_note(track)?).ok()?;
    noted(&note, &from).map(|picture| picture.is_some())
}

/// Whether YouTube lists this video as an official music video, as opposed to a
/// still cover ("art track") or someone's upload. `None` when it could not be asked.
pub fn is_music_video(id: &str, spend: Spend) -> Option<bool> {
    kind(id, spend).map(|kind| kind == Kind::Video)
}

/// Why the record's lyrics cannot be placed at the current video timestamp under the
/// music video's own sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UnplacedKind {
    /// Before the first matched piece of the song begins (intro skit / titles).
    Intro,
    /// Inside a mid-song scene inserted by the video between two pieces.
    Scene,
    /// Inside a stretch of the song cut out or played over by the video (`off`).
    Cut,
    /// Past the end of the record (outro credits / post-song skit).
    Outro,
}

/// Where the video's sound lies on the record's clock, or why it cannot be placed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SongPlace {
    At(u32),
    Unplaced(UnplacedKind),
}

/// Which clock the displayed lyrics run on, and where they are on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LyricClock {
    /// Lyrics are timed to the record's clock (directly under song audio, or mapped
    /// from MV audio via `Picture::song_at_checked` with zero `nudge_ms`).
    Record { pos_ms: u32, unplaced: bool, reason: Option<UnplacedKind> },
    /// Lyrics are natively timed to the video's own clock (own-upload MVs, or untimed
    /// record lyrics rescued by MV captions).
    Video { pos_ms: u32 },
}

impl LyricClock {
    pub fn pos_ms(self) -> u32 {
        match self {
            Self::Record { pos_ms, .. } | Self::Video { pos_ms } => pos_ms,
        }
    }

    pub fn is_video(self) -> bool {
        matches!(self, Self::Video { .. })
    }

    pub fn unplaced(self) -> bool {
        matches!(self, Self::Record { unplaced: true, .. })
    }

    pub fn reason(self) -> Option<UnplacedKind> {
        match self {
            Self::Record { reason, .. } => reason,
            Self::Video { .. } => None,
        }
    }

    /// The `voiced` argument to pass to `lyrics::audio_heard` when reading or writing
    /// the user's manual lyric offset: `None` (the record's audio key) whenever record
    /// lyrics are displayed so a calibrated offset carries across Song <-> MV swaps;
    /// `voiced` only when lyrics are natively timed to the video's own clock.
    pub fn offset_voiced<'a>(self, voiced: Option<&'a str>) -> Option<&'a str> {
        match self {
            Self::Record { .. } => None,
            Self::Video { .. } => voiced,
        }
    }
}

/// Unified clock snapshot derived from a single `player.state` lock: video frame
/// position, record/song position, and lyric clock.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SyncClock {
    pub video_pos_ms: u32,
    pub song_pos_ms: u32,
    pub lyrics: LyricClock,
}

impl SyncClock {
    /// Derives consistent video, song, and lyric clocks from a single frame snapshot.
    ///
    /// - `choice.nudge_ms` ONLY shifts `video_pos_ms` under record audio (`voiced` is
    ///   `None` and `!picture.own`). Under MV audio (`voiced.is_some()`), audio and
    ///   video are natively locked, so `raw_pos_ms` is used directly with zero nudge.
    /// - When `voiced.is_some()` and timed record lyrics are displayed (`!lyrics_on_video`),
    ///   `Picture::song_at_checked(raw_pos_ms, song_len_ms)` maps onto the record clock
    ///   and classifies Intro / Scene / Cut / Outro as unplaced.
    pub fn derive(raw_pos_ms: u32, song_len_ms: u32, picture: Option<&Picture>, choice: Choice, voiced: Option<&str>, lyrics_on_video: bool) -> Self {
        let own = picture.is_some_and(|p| p.own);
        match (picture, voiced) {
            (Some(p), Some(_)) if !p.own => {
                let place = p.song_at_checked(raw_pos_ms, song_len_ms);
                let song_pos_ms = match place {
                    SongPlace::At(pos_ms) => pos_ms,
                    SongPlace::Unplaced(_) => p.song_at(raw_pos_ms),
                };
                let lyrics = if lyrics_on_video {
                    LyricClock::Video { pos_ms: raw_pos_ms }
                } else {
                    match place {
                        SongPlace::At(pos_ms) => LyricClock::Record { pos_ms, unplaced: false, reason: None },
                        SongPlace::Unplaced(kind) => LyricClock::Record { pos_ms: song_pos_ms, unplaced: true, reason: Some(kind) },
                    }
                };
                Self { video_pos_ms: raw_pos_ms, song_pos_ms, lyrics }
            }
            (Some(p), None) if !p.own => Self {
                video_pos_ms: video_clock(p, choice, raw_pos_ms),
                song_pos_ms: raw_pos_ms,
                lyrics: LyricClock::Record { pos_ms: raw_pos_ms, unplaced: false, reason: None },
            },
            _ if own => Self {
                video_pos_ms: raw_pos_ms,
                song_pos_ms: raw_pos_ms,
                lyrics: LyricClock::Video { pos_ms: raw_pos_ms },
            },
            _ => Self {
                video_pos_ms: raw_pos_ms,
                song_pos_ms: raw_pos_ms,
                lyrics: if voiced.is_some() && lyrics_on_video {
                    LyricClock::Video { pos_ms: raw_pos_ms }
                } else {
                    LyricClock::Record { pos_ms: raw_pos_ms, unplaced: false, reason: None }
                },
            },
        }
    }
}

/// The picture for a song: which video, and where the song lies in it. Each piece is
/// (from where in the song, in ms; how much later in the video that is, in ms), the
/// first from the song's start. A video that is the record's own edit has one piece;
/// one that stops for a scene has a piece on either side of it.
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    pub id: String,
    pub pieces: Vec<(u32, i32)>,
    /// Stretches of the song (ms, from and to) that the video doesn't have: a verse
    /// it cuts, a part it plays over. The cover shows there instead of a picture out
    /// of step.
    pub off: Vec<(u32, u32)>,
    /// Stretches of the song (ms) the video plays, at its place, but not as the record
    /// has them: the beat there, another vocal or talk over it (see `HELD`). The picture
    /// and the words carry on there; only the record's sound isn't played under it.
    pub unsure: Vec<(u32, u32)>,
    /// How sure the pieces' places are, in percent (see `Fit::sure`).
    pub sure: u8,
    /// How long the video is, in ms (0 when not known).
    pub len_ms: u32,
    /// The song is this video's own upload: its picture is under its own sound.
    pub own: bool,
}

impl Picture {
    /// The picture of an upload under its own sound: in step by nature.
    pub(crate) fn own(id: &str) -> Self {
        Self { id: id.to_owned(), pieces: vec![(0, 0)], off: Vec::new(), unsure: Vec::new(), sure: 100, len_ms: 0, own: true }
    }

    /// Whether the record's sound lines up with the picture well enough to be played
    /// under it (see `clean`). Otherwise the video plays with its own sound.
    pub fn clean(&self) -> bool {
        self.own || clean(&self.pieces, &self.off, &self.unsure, self.sure as f32 / 100.0)
    }

    /// Where in the song the video's sound at `video_ms` is: the other way from
    /// `at`. Inside a scene the song stands where the scene began, and before the song
    /// (the video's intro) at its start.
    pub fn song_at(&self, video_ms: u32) -> u32 {
        let v = video_ms as i64;
        let mut song = 0i64;
        for (k, (from, later)) in self.pieces.iter().enumerate() {
            if k == 0 || *from as i64 + *later as i64 <= v {
                let end = self.pieces.get(k + 1).map_or(i64::MAX, |next| next.0 as i64).max(*from as i64);
                song = (v - *later as i64).clamp(*from as i64, end);
            }
        }
        song.max(0) as u32
    }

    /// Checked mapping from `video_ms` onto the record's clock, distinguishing when
    /// the video is in an intro, mid-song scene, cut/off stretch, or outro past
    /// `song_len_ms + 1500` so lyrics do not light early or re-light during non-song
    /// sections.
    pub fn song_at_checked(&self, video_ms: u32, song_len_ms: u32) -> SongPlace {
        if self.own || self.pieces.is_empty() {
            return SongPlace::At(video_ms);
        }
        let v = video_ms as i64;
        let (first_from, first_later) = self.pieces[0];
        if v < first_from as i64 + first_later as i64 {
            return SongPlace::Unplaced(UnplacedKind::Intro);
        }
        let mut active = 0usize;
        for (k, &(from, later)) in self.pieces.iter().enumerate().skip(1) {
            if from as i64 + later as i64 <= v {
                active = k;
            }
        }
        let (from, later) = self.pieces[active];
        // (A rise under `MIN_CUT` is the place settling a step or two, not a scene: the
        // song holds where the next piece starts for that long, and carries on.)
        if let Some(&(next_from, next_later)) = self.pieces.get(active + 1)
            && next_later as i64 - later as i64 >= MIN_CUT * HOP_MS as i64
        {
            let scene_start = next_from as i64 + later as i64;
            let scene_end = next_from as i64 + next_later as i64;
            if v >= scene_start && v < scene_end {
                return SongPlace::Unplaced(UnplacedKind::Scene);
            }
        }
        let end = self.pieces.get(active + 1).map_or(i64::MAX, |next| next.0 as i64).max(from as i64);
        let song = (v - later as i64).clamp(from as i64, end).max(0) as u32;
        if !self.shows(song) {
            return SongPlace::Unplaced(UnplacedKind::Cut);
        }
        if song_len_ms > 0 && song > song_len_ms.saturating_add(1500) {
            return SongPlace::Unplaced(UnplacedKind::Outro);
        }
        SongPlace::At(song)
    }

    /// Whether the video has the song at `pos_ms`, so its picture is shown there.
    pub fn shows(&self, pos_ms: u32) -> bool {
        !self.off.iter().any(|(from, to)| (*from..*to).contains(&pos_ms))
    }

    /// Where in the video the picture for the sound at `pos_ms` is. Over a part of
    /// the song the video leaves out (the next piece lies less far into the video),
    /// the video waits where it carries on, so it never has to go back.
    pub fn at(&self, pos_ms: u32) -> u32 {
        let k = self.pieces.iter().rposition(|(from, _)| *from <= pos_ms).unwrap_or(0);
        let Some(&(_, later)) = self.pieces.get(k) else { return pos_ms };
        let mut at = pos_ms as i64 + later as i64;
        if let Some(&(from, next)) = self.pieces.get(k + 1).filter(|next| next.1 < later) {
            at = at.min(from as i64 + next as i64);
        }
        at.max(0) as u32
    }

    /// Whether the video is the song in more than one piece (a scene, a cut).
    #[cfg(test)]
    pub fn pieced(&self) -> bool {
        !self.own && self.pieces.len() > 1
    }

    /// The video whose captions the lyrics are timed to (`lyrics::fetch_on_video`),
    /// for a song playing the sound of the video `voiced`, whose picture is `picture`
    /// as far as it is known: waveform-first! When timed record lyrics exist and the
    /// picture is waveform-aligned (`!p.own` and `p.sure >= 50 || !p.pieces.is_empty()`),
    /// always return `None` so lyrics stay on the ±2 ms record clock mapped via
    /// `song_at_checked`. Reserve `fetch_on_video` strictly for own-upload MVs
    /// (`p.own`) or untimed/missing record lyrics (`untimed`).
    pub fn captioned<'a>(picture: Option<&Picture>, voiced: Option<&'a str>, untimed: bool) -> Option<&'a str> {
        voiced.filter(|_| picture.is_some_and(|p| p.own || untimed || (p.pieces.is_empty() && p.sure < 50)))
    }
}

/// How often the sound is sampled for comparing: speech and drums are well below
/// half of this, and a whole song is a few megabytes.
const RATE: usize = 8000;
/// One step of a sound's outline, in ms. Half a picture at 25 frames a second: fine
/// enough that the picture is never visibly early or late.
const HOP_MS: usize = 20;
/// The part of a song that is checked on its own, in steps: ten seconds.
const PART: usize = 10_000 / HOP_MS;
/// How alike a part of the song and the video have to be to be the same sound. Parts
/// of the same recording measured 0.57 and up (mostly over 0.8) and parts of
/// different songs 0.28 and under, in the songs tried while this was written.
const SAME: f32 = 0.5;
/// How alike a part that isn't the same sound has to be, at its piece's place (±1
/// step) and wholly inside the video, to be taken as still there under something
/// else (`Fit::unsure`): the beat with another vocal, talk over the song. At one
/// place, a part the video doesn't have came to 0.24 and under (a scene's film, the
/// tail past the video), and such parts to 0.31 and over, in the three videos traced
/// for it (Cowboys, God's Plan, Runaway); different songs, at their best place of
/// all, to 0.28.
const HELD: f32 = 0.28;
/// What a change of place has to gain over staying put (see `line_up`).
const MOVE: f32 = 0.3;
/// What a cut (the video leaving out part of the record, down to `MIN_CUT`) has to
/// gain over staying put, and how many of the song's parts in a row have to be the same
/// sound at the new place right after it (see `line_up`). Dearer than a scene: a
/// chorus heard again is also found earlier in the video, and must not pass for one.
const CUT: f32 = 2.0 * MOVE;
const CUT_PARTS: usize = 3;
/// Shortest cut `line_up` detects, in steps (2 seconds): below this, lag differences
/// are alignment jitter rather than an editorial cut.
const MIN_CUT: i64 = 2_000 / HOP_MS as i64;

/// One step of the fine outline, in ms. The pieces are found on the 20 ms outline,
/// which can only say where the picture belongs to within a step or two, and then
/// settled on this one (`settle`): a picture 40 ms off is already felt on a drum hit.
const FINE_MS: usize = 2;
/// How many stretches of each piece are compared finely, how long each is, and how
/// far either side of where the coarse outline put it the exact place is looked for.
const WINDOWS: usize = 6;
const WINDOW_MS: usize = 4000;
const REACH_MS: i64 = 60;
/// How alike a stretch has to be at its best place, on the fine outline, to count.
/// The same recording measured 0.5 and up; music against something else, under 0.2.
const FINE_SAME: f32 = 0.3;
/// How many of a piece's stretches have to agree on its place (to 6 ms) for the
/// record's sound to be played under the picture (see `clean`).
const SURE: f32 = 0.66;
/// The longest opening a video may have before the song and still be shown under the
/// record's sound: a breath of silence, a label's card, or an intro of its own (a
/// logo, a few lines spoken before the beat), which the picture then starts after (see
/// `start_in`), lined up to the ms. Longer is a short film of its own, told with its
/// own sound. Apart from how far a nudge goes (`NUDGE_MAX_MS`): an intro the record
/// may sit behind says nothing of how far off a lined-up picture may be.
const LEAD_MS: i32 = 30_000;

/// The outline of a sound: for every `hop_ms`, how much louder it got than the step
/// before (never less than nothing), with the average taken off. Drum hits and
/// syllables stand out as spikes whose pattern is the same in every copy of a
/// recording, however loud it was mastered and however it was compressed.
fn outline(samples: &[f32], hop_ms: usize) -> Vec<f32> {
    // (In log terms, so loud and quiet passages count alike; nothing under -50 dB,
    // or the edge of a blanked word would outweigh everything.)
    let loud: Vec<f32> = samples.chunks(RATE * hop_ms / 1000).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32 + 1e-5).ln()).collect();
    let mut rise: Vec<f32> = std::iter::once(0.0).chain(loud.windows(2).map(|w| (w[1] - w[0]).clamp(0.0, 3.0))).collect();
    let mean = rise.iter().sum::<f32>() / rise.len().max(1) as f32;
    rise.iter_mut().for_each(|r| *r -= mean);
    rise
}

/// How alike `song[from..to]` and the video `lag` steps later are, from -1 to 1
/// (1: the same outline). 0 when the video does not cover all of the stretch, or one
/// of them is silent there.
fn alike(song: &[f32], video: &[f32], lag: i64, from: usize, to: usize) -> f32 {
    if from as i64 + lag < 0 || to as i64 + lag > video.len() as i64 || to > song.len() || from >= to {
        return 0.0;
    }
    let there = &video[(from as i64 + lag) as usize..(to as i64 + lag) as usize];
    let (mut both, mut a, mut b) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in song[from..to].iter().zip(there) {
        both += x * y;
        a += x * x;
        b += y * y;
    }
    if a <= 0.0 || b <= 0.0 { 0.0 } else { both / (a * b).sqrt() }
}

/// How a video's sound lies against a song's.
#[derive(Clone, PartialEq, Debug)]
pub struct Fit {
    /// The song in the video, as `Picture::pieces`.
    pub pieces: Vec<(u32, i32)>,
    /// How many ten-second parts of the song there are to check (silent ones are
    /// not), and how many of them are the same sound as the video where they lie.
    pub parts: usize,
    pub agreeing: usize,
    /// The song's stretches (ms) the video doesn't have: its cuts, and the parts that
    /// are not the same sound in the video and not `unsure` either.
    pub off: Vec<(u32, u32)>,
    /// The song's stretches (ms) whose parts are not the same sound in the video, but
    /// partly there, at their place (see `HELD`).
    pub unsure: Vec<(u32, u32)>,
    /// How sure the exact place of the pieces is, from 0 to 1: the share of the
    /// stretches compared finely that agree on it (see `settle`; the least sure
    /// piece's).
    pub sure: f32,
    /// Every part's score as counted (see `PartScore`), for the trace only.
    pub scored: Vec<PartScore>,
}

impl Fit {
    /// Whether the video is the song's: three in ten of its parts are the same sound
    /// in the video, in no more than five pieces. That lets in a video that cuts a
    /// verse, plays a scene over the song or ends differently, which then plays with
    /// its own sound (see `clean`), while another song, or another take of it whose
    /// parts hardly ever agree, is not taken for its video.
    pub fn holds(&self) -> bool {
        self.parts >= 3 && self.agreeing * 10 >= self.parts * 3 && self.pieces.len() <= 5
    }

    /// Whether the record's sound can be played under the picture (see `clean`).
    pub fn clean(&self) -> bool {
        clean(&self.pieces, &self.off, &self.unsure, self.sure)
    }
}

/// Whether a video is the record's own edit, lined up surely enough to be shown under
/// the record's sound: the song in one piece, all of it there, opening no more than
/// `LEAD_MS` before the song (or a second into it), and its place agreed on by most of
/// the stretches compared. Anything else (a short film before it, a scene, a cut verse, a place
/// only roughly known) is the video's own telling of the song, and is shown with its
/// own sound, which is in step with it by nature.
/// (A stretch only `unsure` counts as missing here: the record's sound is never
/// played over a part the video doesn't have as it.)
fn clean(pieces: &[(u32, i32)], off: &[(u32, u32)], unsure: &[(u32, u32)], sure: f32) -> bool {
    pieces.len() == 1 && off.is_empty() && unsure.is_empty() && sure >= SURE && (-1000..=LEAD_MS).contains(&pieces[0].1)
}

/// The exact place of one piece of the song in the video, and how sure it is, from
/// the fine outlines of both. The coarse outline put it at `lag_ms`, to within a step
/// or two. Up to `WINDOWS` stretches of `WINDOW_MS`, spread over `spans` (the piece's
/// sounding stretches, in fine steps), are each looked for within `REACH_MS` of that,
/// and their best places taken to the nearest ms (from the shape of the peak). Where
/// most of them agree is the place; how many do, the sureness. A recording laid over
/// a different one (noise, a remix) peaks somewhere else in every stretch, and comes
/// out unsure. `(lag_ms, 0.0)` when nothing could be compared.
fn settle(song: &[f32], video: &[f32], spans: &[(usize, usize)], lag_ms: i64) -> (i64, f32) {
    let w = WINDOW_MS / FINE_MS;
    let mean = song.iter().map(|x| x * x).sum::<f32>() / song.len().max(1) as f32;
    let starts: Vec<usize> = spans.iter().flat_map(|&(from, to)| (from..to.saturating_sub(w)).step_by(w)).filter(|&from| song.get(from..from + w).is_some_and(|part| part.iter().map(|x| x * x).sum::<f32>() / w as f32 >= mean * 0.05)).collect();
    if starts.is_empty() {
        return (lag_ms, 0.0);
    }
    // Evenly over the piece, at most `WINDOWS` of them.
    let picked: Vec<usize> = (0..WINDOWS.min(starts.len())).map(|k| starts[k * starts.len() / WINDOWS.min(starts.len())]).collect();
    let (centre, reach) = (lag_ms / FINE_MS as i64, REACH_MS / FINE_MS as i64);
    let found: Vec<f32> = picked
        .iter()
        .filter_map(|&from| {
            let curve: Vec<f32> = (centre - reach..=centre + reach).map(|lag| alike(song, video, lag, from, from + w)).collect();
            let (k, peak) = curve.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1))?;
            if peak < FINE_SAME {
                return None;
            }
            // (Between steps: the top of the parabola through the peak and its sides.)
            let (l, r) = (curve.get(k.wrapping_sub(1)).copied().unwrap_or(peak), curve.get(k + 1).copied().unwrap_or(peak));
            let bend = l - 2.0 * peak + r;
            let between = if bend < 0.0 { (0.5 * (l - r) / bend).clamp(-0.5, 0.5) } else { 0.0 };
            Some(((centre - reach + k as i64) as f32 + between) * FINE_MS as f32)
        })
        .collect();
    if found.is_empty() {
        return (lag_ms, 0.0);
    }
    let mut sorted = found.clone();
    sorted.sort_by(f32::total_cmp);
    let middle = sorted[sorted.len() / 2];
    let agreeing: Vec<f32> = found.iter().copied().filter(|ms| (ms - middle).abs() <= 6.0).collect();
    let place = agreeing.iter().sum::<f32>() / agreeing.len() as f32;
    (place.round() as i64, agreeing.len() as f32 / picked.len() as f32)
}

/// Reconciles cut boundaries and `off` stretches after `settle` refines each piece's
/// lag by up to ±60 ms, so adjacent pieces around a cut still meet seamlessly at the
/// exact same video timestamp `v_cut` with zero phantom `Unplaced` gap.
fn reconcile_cuts(pieces: &mut [(u32, i32)], old_pieces: &[(u32, i32)], off: &mut Vec<(u32, u32)>) {
    if pieces.len() < 2 || pieces.len() != old_pieces.len() {
        return;
    }
    let mut changed = false;
    for k in 0..pieces.len() - 1 {
        if old_pieces[k + 1].1 >= old_pieces[k].1 || pieces[k + 1].1 >= pieces[k].1 {
            continue;
        }
        let old_gone = (old_pieces[k].1 as i64 - old_pieces[k + 1].1 as i64) as u32;
        let old_end = old_pieces[k + 1].0;
        let old_start = old_end.saturating_sub(old_gone);
        let new_gone = (pieces[k].1 as i64 - pieces[k + 1].1 as i64) as u32;
        let new_end = if old_end >= pieces[k].0.saturating_add(new_gone) {
            old_end
        } else {
            pieces[k].0.saturating_add(new_gone)
        };
        let new_start = new_end.saturating_sub(new_gone);
        pieces[k + 1].0 = new_end;
        if new_start != old_start || new_end != old_end {
            for stretch in off.iter_mut() {
                if stretch.0 == old_start && stretch.1 == old_end {
                    *stretch = (new_start, new_end);
                    changed = true;
                } else if stretch.0 == old_start && stretch.1 > old_end {
                    stretch.0 = new_start;
                    stretch.1 = stretch.1.max(new_end);
                    changed = true;
                } else if stretch.0 < old_start && stretch.1 == old_end {
                    stretch.1 = new_end;
                    changed = true;
                }
            }
        }
    }
    if changed {
        off.sort_unstable();
        let mut merged: Vec<(u32, u32)> = Vec::with_capacity(off.len());
        for (from, to) in off.drain(..) {
            if from >= to {
                continue;
            }
            match merged.last_mut() {
                Some(last) if last.1 >= from => last.1 = last.1.max(to),
                _ => merged.push((from, to)),
            }
        }
        *off = merged;
    }
}

/// Where a song lies in a video, from their sounds (mono, at `RATE`): the pieces
/// found on the coarse outline (`line_up`), each settled to the ms on the fine one
/// (`settle`), over the parts of it that agree.
fn align(song: &[f32], video: &[f32]) -> Option<Fit> {
    let mut fit = line_up(&outline(song, HOP_MS), &outline(video, HOP_MS))?;
    if fit.agreeing == 0 {
        return Some(fit);
    }
    let (s, v) = (outline(song, FINE_MS), outline(video, FINE_MS));
    let fine = |ms: u32| ms as usize / FINE_MS;
    let old_pieces = fit.pieces.clone();
    let mut sure = 1.0f32;
    for k in 0..fit.pieces.len() {
        let (from, lag) = fit.pieces[k];
        let to = fit.pieces.get(k + 1).map_or(s.len(), |next| fine(next.0)).min(s.len());
        // The piece less the stretches that don't agree.
        let mut spans = Vec::new();
        let mut at = fine(from);
        for &(a, b) in &joined(&fit.off, &fit.unsure) {
            let (a, b) = (fine(a).max(at), fine(b).min(to));
            if a < b {
                spans.push((at, a));
                at = b;
            }
        }
        spans.push((at, to));
        let (exact, how_sure) = settle(&s, &v, &spans, lag as i64);
        fit.pieces[k].1 = exact as i32;
        sure = sure.min(how_sure);
    }
    reconcile_cuts(&mut fit.pieces, &old_pieces, &mut fit.off);
    fit.unsure = less(&fit.unsure, &fit.off);
    fit.sure = sure;
    Some(fit)
}

/// Finds where a song lies in a video, both given by their outlines.
///
/// Each ten-second part of the song is looked for everywhere in the video, and where
/// the parts are found says how the video is put together: all at the same distance
/// when it is the record's own edit (behind an intro or not), and at a greater one
/// after every scene the video stops the song for. A song repeats itself, though, and
/// a chorus is found at every chorus, so the parts are not simply believed one by
/// one: of all the ways through them, the one is taken where they are most alike in
/// sum, the video only ever goes forward, and every change of place has to gain more
/// than staying would (`MOVE`), which the same chorus elsewhere does not. Where one
/// piece ends and the next begins is then found to a fifth of a second, and the
/// song's parts are counted against the video as so lined up.
///
/// A video can also leave out part of the record (a verse, an outro's start): what
/// comes after then lies less far into the video, by as much as was left out. That
/// is a cut, and it is taken for one only on strong grounds, since a chorus heard
/// again is found earlier in the video too:
/// - the video still only goes forward: as many of the song's parts as the cut is
///   long are passed over, and they count for nothing where they are the same sound
///   (a part the video does have, there, cannot have been left out) and against the
///   way where they are not, as staying would;
/// - the `CUT_PARTS` parts right after it are all the same sound at the new place;
/// - and it has to gain `CUT` over staying.
/// So a chorus heard again never pays: passing over the parts before it gives up
/// more than the chorus brings. The song's stretch a cut leaves out is told to a
/// fifth of a second, and only that is `off`, not the whole parts around it.
/// `None` when either is too short to tell.
fn line_up(song: &[f32], video: &[f32]) -> Option<Fit> {
    let m = video.len() as i64;
    if song.len() < 3 * PART || video.len() < 3 * PART {
        return None;
    }
    let starts: Vec<usize> = (0..song.len() - PART + 1).step_by(PART).collect();
    let mean = song.iter().map(|x| x * x).sum::<f32>() / song.len() as f32;
    // (A silent part has no outline to compare.)
    let sounding: Vec<bool> = starts.iter().map(|&from| song[from..from + PART].iter().map(|x| x * x).sum::<f32>() / PART as f32 >= mean * 0.05).collect();
    // Where each part is found best: a coarse pass over every place, on outlines
    // thinned to a fifth (0.1 s steps), then the exact place among its neighbours.
    let thin = |v: &[f32]| v.chunks(5).map(|c| c.iter().sum::<f32>()).collect::<Vec<f32>>();
    let (s, v) = (thin(song), thin(video));
    let mut places: Vec<i64> = Vec::new();
    for (&from, _) in starts.iter().zip(&sounding).filter(|(_, sounding)| **sounding) {
        let (a, b) = (from / 5, (from + PART) / 5);
        let Some((_, near)) = (-(a as i64)..=v.len() as i64 - b as i64).map(|lag| (alike(&s, &v, lag, a, b), lag * 5)).max_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
        let Some((found, lag)) = (near - 8..=near + 8).map(|lag| (alike(song, video, lag, from, from + PART), lag)).max_by(|x, y| x.0.total_cmp(&y.0)) else { continue };
        if found >= SAME && !places.iter().any(|p| (p - lag).abs() <= 2) {
            places.push(lag);
        }
    }
    if places.is_empty() {
        return Some(Fit { pieces: vec![(0, 0)], parts: sounding.iter().filter(|s| **s).count(), agreeing: 0, off: Vec::new(), unsure: Vec::new(), sure: 0.0, scored: Vec::new() });
    }
    // How alike every part is at every such place, and the best way through them.
    let at = |k: usize, lag: i64| (lag - 1..=lag + 1).map(|lag| alike(song, video, lag, starts[k], starts[k] + PART)).fold(0.0f32, f32::max);
    let gain: Vec<Vec<f32>> = (0..starts.len()).map(|k| places.iter().map(|&lag| if sounding[k] { at(k, lag) - SAME } else { 0.0 }).collect()).collect();
    // (For every part and place: the best sum of a way that has the part there, and
    // the part before it on that way with its place. That is the part just before,
    // but for a cut, which passes over the parts the video leaves out.)
    let parts = starts.len();
    let mut best: Vec<Vec<(f32, usize, usize)>> = vec![gain[0].iter().enumerate().map(|(c, g)| (*g, 0, c)).collect()];
    for k in 1..parts {
        let row = (0..places.len())
            .map(|c| {
                // (Forward only: staying put or stepping over a scene; a decrease in lag
                // is always a cut and must go through `cuts` so it is never emitted as a
                // scene piece without an `off` cut stretch. A scene has to land as a cut
                // does: the `CUT_PARTS` parts from here, or as many as are left, all the
                // same sound at the new place. One part alike there, as a loop is two
                // bars on, buys no scene.)
                let settles = (k..k + CUT_PARTS.min(parts - k)).all(|i| sounding[i] && gain[i][c] >= 0.0);
                let before = (0..places.len()).filter(|&p| p == c || (settles && places[c] >= places[p])).map(|p| (best[k - 1][p].0 - if p == c { 0.0 } else { MOVE }, k - 1, p));
                // A cut to here, from every place at least `MIN_CUT` further into the video.
                let lands = k + CUT_PARTS <= parts && (k..k + CUT_PARTS).all(|i| sounding[i] && gain[i][c] >= 0.0);
                let cuts = (0..places.len()).filter(|_| lands).filter_map(|p| {
                    let drop = places[p] - places[c];
                    if drop < MIN_CUT {
                        return None;
                    }
                    let over = (drop / PART as i64) as usize;
                    let j = k.checked_sub(over + 1)?;
                    let lost: f32 = (j + 1..k).map(|i| gain[i][p].min(0.0)).sum();
                    Some((best[j][p].0 + lost - CUT, j, p))
                });
                let (sum, j, p) = cuts.chain(before).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((best[k - 1][c].0, k - 1, c));
                (sum + gain[k][c], j, p)
            })
            .collect();
        best.push(row);
    }
    // The way back from its end: each part's place, none for a part passed over.
    let mut way: Vec<Option<usize>> = vec![None; parts];
    let (mut k, mut c) = (parts - 1, (0..places.len()).max_by(|&x, &y| best[parts - 1][x].0.total_cmp(&best[parts - 1][y].0))?);
    loop {
        way[k] = Some(c);
        if k == 0 {
            break;
        }
        (_, k, c) = best[k][c];
    }
    let on: Vec<(usize, i64)> = way.iter().enumerate().filter_map(|(k, c)| Some((k, places[(*c)?]))).collect();
    // The pieces, each from where its sound takes over from the one before: the point
    // in the two parts around the change that leaves most of both sides alike.
    let mut pieces: Vec<(usize, i64)> = vec![(0, on[0].1)];
    // The song's stretches the video cuts out, in steps.
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let side = |lag: i64, i: usize| video.get((i as i64 + lag).max(0) as usize).map_or(0.0, |v| song[i] * v);
    for pair in on.windows(2) {
        let ((j, was), (k, now)) = (pair[0], pair[1]);
        if was == now {
            continue;
        }
        let (from, to) = (starts[j], (starts[k] + PART).min(song.len()));
        if now < was {
            // A cut: the video carries on where it left, so the song goes on as much
            // further as the place drops by. Where it begins is what leaves most of the
            // song before it, and after it, alike.
            let gone = (was - now) as usize;
            // (Looked for from a part earlier than the last one on the old place: the
            // parts passed over are counted in whole parts, and a cut that is most of a
            // part longer than that began up to a part before it. Never before the
            // piece before began.)
            let from = starts[j.saturating_sub(1)].max(pieces.last().map_or(0, |piece| piece.0));
            let sum = |t: usize| (from..t).map(|i| side(was, i)).sum::<f32>() + (t + gone..to).map(|i| side(now, i)).sum::<f32>();
            let begins = (from..=to.saturating_sub(gone).max(from)).step_by(10).max_by(|&x, &y| sum(x).total_cmp(&sum(y))).unwrap_or(from);
            let end = (begins + gone).min(song.len());
            cuts.push((begins, end));
            pieces.push((end, now));
            continue;
        }
        let turn = (from..to).step_by(10).max_by(|&x, &y| {
            let sum = |t: usize| (from..t).map(|i| side(was, i)).sum::<f32>() + (t..to).map(|i| side(now, i)).sum::<f32>();
            sum(x).total_cmp(&sum(y))
        });
        pieces.push((turn.unwrap_or(starts[k]), now));
    }
    // The video as the song would see it, and the parts counted against that.
    let lag_at = |i: usize| pieces.iter().rev().find(|(from, _)| *from <= i).map_or(0, |piece| piece.1);
    let there = |i: usize| usize::try_from(i as i64 + lag_at(i)).ok().filter(|&j| (j as i64) < m);
    let seen: Vec<f32> = (0..song.len()).map(|i| there(i).map_or(0.0, |j| video[j])).collect();
    // What of a part lies outside the cuts (the longest such stretch), when that is
    // half of it or more: a part mostly cut out has nothing to be counted by.
    let outside = |k: usize| -> Option<(usize, usize)> {
        let (mut at, to) = (starts[k], starts[k] + PART);
        let mut left: Vec<(usize, usize)> = Vec::new();
        for &(a, b) in cuts.iter().filter(|(a, b)| *a < to && *b > starts[k]) {
            if a > at {
                left.push((at, a));
            }
            at = at.max(b);
        }
        if at < to {
            left.push((at, to));
        }
        left.into_iter().max_by_key(|(a, b)| b - a).filter(|(a, b)| b - a >= PART / 2)
    };
    // Each part's best likeness at its piece's place (±1 step), over what of it lies
    // outside the cuts (the whole part when that is too little to count it by).
    let best = |a: usize, b: usize| (-1..=1).map(|lag| alike(song, &seen, lag, a, b)).fold(0.0f32, f32::max);
    let scored: Vec<PartScore> = (0..parts)
        .map(|k| {
            let kept = outside(k);
            let (a, b) = kept.unwrap_or((starts[k], (starts[k] + PART).min(song.len())));
            let score = best(a, b);
            let cut = cuts.iter().any(|&(c, d)| c < starts[k] + PART && d > starts[k]);
            let agrees = sounding[k] && kept.is_some() && score >= SAME;
            let inside = kept.is_some() && (a..b).all(|i| there(i).is_some());
            PartScore { score, sounding: sounding[k], agrees, cut, held: held(score, sounding[k], agrees, inside) }
        })
        .collect();
    let agrees: Vec<bool> = scored.iter().map(|p| p.agrees).collect();
    let agreeing = agrees.iter().filter(|a| **a).count();
    // What the video doesn't have: the cuts, and the sounding parts that don't agree
    // (what of each lies outside a cut), joined where they meet. (The last part
    // reaches to the song's end.)
    // (Those partly there, `held`, are `unsure` instead.)
    let (mut gone, mut held_back) = (cuts.clone(), Vec::new());
    for k in (0..parts).filter(|&k| sounding[k] && !agrees[k]) {
        if let Some((a, b)) = outside(k) {
            let end = if k + 1 == parts && b == starts[k] + PART { song.len() } else { b };
            // (What of the song's end lies past the last part was never counted: off.)
            if scored[k].held {
                held_back.push((a, b));
                gone.push((b, end));
            } else {
                gone.push((a, end));
            }
        }
    }
    let in_ms = |stretches: Vec<(usize, usize)>| joined(&stretches.into_iter().map(|(a, b)| ((a * HOP_MS) as u32, (b * HOP_MS) as u32)).collect::<Vec<_>>(), &[]);
    let (off, unsure) = (in_ms(gone), in_ms(held_back));
    Some(Fit { pieces: pieces.into_iter().map(|(from, lag)| ((from * HOP_MS) as u32, (lag * HOP_MS as i64) as i32)).collect(), parts: sounding.iter().filter(|s| **s).count(), agreeing, off, unsure, sure: 0.0, scored })
}

/// Whether a part that sounds and doesn't agree is still there under something else
/// (see `HELD`): only where all of it lies inside the video, at its piece's place.
fn held(score: f32, sounding: bool, agrees: bool, inside: bool) -> bool {
    sounding && !agrees && inside && score >= HELD
}

/// Two sets of stretches as one: sorted, joined where they meet.
fn joined(a: &[(u32, u32)], b: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut all: Vec<(u32, u32)> = a.iter().chain(b).copied().filter(|(from, to)| from < to).collect();
    all.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (from, to) in all {
        match out.last_mut() {
            Some(last) if last.1 >= from => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

/// `stretches` less what of them lies in `taken` (both sorted).
fn less(stretches: &[(u32, u32)], taken: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    for &(from, to) in stretches {
        let mut at = from;
        for &(a, b) in taken.iter().filter(|(a, b)| *a < to && *b > from) {
            if a > at {
                out.push((at, a));
            }
            at = at.max(b);
        }
        if at < to {
            out.push((at, to));
        }
    }
    out
}

/// How one ten-second part of the song came out in `line_up`, for the trace only.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PartScore {
    /// Its best likeness to the video at its piece's place, ±1 step.
    pub score: f32,
    pub sounding: bool,
    pub agrees: bool,
    /// Whether a cut overlaps it.
    pub cut: bool,
    /// Whether it doesn't agree but is still there under something else (see `held`).
    pub held: bool,
}

/// The parts' scores and the pieces' places in one line, for the trace: `k:score`
/// for each part, `-` for a silent one, then `c` where a cut overlaps it and `!` where
/// it sounds and doesn't agree (`?` where it is `held` instead); then each piece as `from ms@lag ms`. Only numbers.
fn part_scores(scored: &[PartScore], pieces: &[(u32, i32)]) -> String {
    let parts: Vec<String> = scored
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let score = if p.sounding { format!("{:.2}", p.score) } else { "-".to_owned() };
            format!("{k}:{score}{}{}", if p.cut { "c" } else { "" }, if p.held { "?" } else if p.sounding && !p.agrees { "!" } else { "" })
        })
        .collect();
    let lags: Vec<String> = pieces.iter().map(|(from, lag)| format!("{from}@{lag}")).collect();
    format!("parts: {} (lag ms per piece: {})", parts.join(" "), lags.join(" "))
}

/// Whether a video's picture moves, told from what yt-dlp lists of its streams (each
/// with its height, its coding and its bitrate in kbit/s). Labels put many records up
/// as a still or barely stirring cover that YouTube files as a music video all the
/// same. Such a picture costs next to nothing to encode: 70 to 110 kbit/s for the
/// H.264 at 720 lines in the ones looked at, where real videos took 1000 and more.
/// So the stream that would be shown (the biggest H.264 up to 720 lines; the lightest
/// where YouTube lists it twice) has to take 250 at least. Taken to move when the
/// list does not say.
fn moving(streams: &serde_json::Value) -> bool {
    let shown: Vec<(u64, f64)> = streams
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["vcodec"].as_str().is_some_and(|c| c.starts_with("avc1")))
        .filter_map(|s| Some((s["height"].as_u64().filter(|h| *h <= 720)?, s["vbr"].as_f64().filter(|rate| *rate > 0.0)?)))
        .collect();
    let Some(height) = shown.iter().map(|s| s.0).max() else { return true };
    shown.iter().filter(|s| s.0 == height).map(|s| s.1).fold(f64::MAX, f64::min) >= 250.0
}

/// The sound of a video as mono samples, for comparing: its smallest audio, fetched
/// to a file that is deleted again. Empty for a video whose picture is a still: there
/// is nothing to show. `None` when it could not be fetched.
///
/// Only a stream fetched whole by its address (YouTube's DASH audio) is taken when
/// there is one, as the picture is: the smallest audio YouTube lists is often its HLS
/// copy, whose AAC has no note of the encoder's lead-in and starts about a tenth of a
/// second later than the picture. Lined up against that, every picture showed that
/// much early (Tailor Swif's: 120 ms). Nor is the HE-AAC YouTube keeps as its
/// smallest DASH copy, whose own lead-in ffmpeg doesn't take off either: the
/// smallest Opus is (or AAC-LC), whose lead-in is noted in the file and taken off.
fn sound_of(id: &str) -> Fetched {
    match fetch_sound(id) {
        Ok(Some(sound)) => Fetched::Sound(sound),
        Ok(None) => Fetched::Failed,
        Err(()) => Fetched::Gone,
    }
}

/// What fetching a candidate video's sound came to.
enum Fetched {
    /// Its sound (empty: its picture is a still).
    Sound(Vec<f32>),
    /// Gone for good: private, taken down, blocked here, behind an age check or for
    /// members (see `youtube::gone_for_good`). As good as tried.
    Gone,
    /// Not now: YouTube refused or was slow, the PC is offline, the gate is shut.
    Failed,
}

/// `sound_of`: `Err` for a video gone for good, `Ok(None)` for one not fetched now.
fn fetch_sound(id: &str) -> Result<Option<Vec<f32>>, ()> {
    let Ok(pass) = crate::limits::YOUTUBE.gate() else { return Ok(None) };
    crate::youtube::asked("video");
    let folder = crate::config::dir().join("lineup");
    if std::fs::create_dir_all(&folder).is_err() {
        return Ok(None);
    }
    let file = Temp(folder.join(format!("{id}.sound")));
    // (Let go of at once should YouTube start refusing this computer meanwhile: nothing
    // more is asked of it then, see `limits`.)
    let Ok(fetched) = crate::procs::output_unless(crate::youtube::yt_dlp(&pass)
        .args(["--no-js-runtimes", "--no-warnings", "--quiet", "--no-playlist", "--no-part", "--force-overwrites", "--no-simulate"])
        .args(["--print", "%(formats.:.{height,vcodec,vbr})j", "-f", "worstaudio[acodec=opus][protocol^=http]/worstaudio[acodec^=mp4a.40.2][protocol^=http]/bestaudio[protocol^=http]/worstaudio/bestaudio/worst", "-o"])
        .arg(&file.0)
        .arg("--")
        .arg(format!("https://www.youtube.com/watch?v={id}"))
        .stderr(Stdio::piped()), std::time::Duration::from_secs(90), &crate::youtube::refused)
    else {
        return Ok(None);
    };
    if !fetched.status.success() {
        // A refusal of the whole computer holds everything from YouTube off.
        if let Some(error) = String::from_utf8_lossy(&fetched.stderr).lines().rev().find(|l| l.contains("ERROR")) {
            crate::youtube::saw_error(&pass, id, error);
            if crate::youtube::gone_for_good(error) {
                return Err(());
            }
        }
        return Ok(None);
    }
    let Ok(streams) = serde_json::from_slice(&fetched.stdout) else { return Ok(None) };
    if !moving(&streams) {
        return Ok(Some(Vec::new()));
    }
    Ok(Some(crate::youtube::decode_mono(&file.0, 0, 1200, RATE)).filter(|samples| !samples.is_empty()))
}

/// What is noted about a song's video, read back: `Some(None)` for "it has none".
/// Nothing when the note is about audio from another upload (`from`) than the song
/// has now. A note reads "<audio's id> <video's id> <from>:<later> ... [!<from>-<to>
/// ...] sure=<percent> len=<ms>" (the stretches the video doesn't have, how sure the
/// places are, how long the video is), or "<audio's id> none".
/// (Notes from before the places were settled to the ms, without "sure=", and the
/// older "-" and "--" for none, were lined up against YouTube's HLS sound, a tenth of
/// a second late, and only by the 20 ms outline: they are asked again.)
/// "cuts=1" marks a note made since `line_up` tells a cut, "cuts=2" one made since
/// a scene has to land and a small rise is no scene (see `due_again`).
fn noted(note: &str, from: &str) -> Option<Option<Picture>> {
    let mut words = note.split_whitespace();
    if words.next()? != from {
        return None;
    }
    let id = words.next()?;
    if id == "none" {
        return Some(None);
    }
    if id.starts_with('-') && id.len() < 3 {
        return None;
    }
    let (mut pieces, mut off, mut unsure, mut sure, mut len_ms) = (Vec::new(), Vec::new(), Vec::new(), None, 0);
    for word in words {
        if let Some(pct) = word.strip_prefix("sure=") {
            sure = Some(pct.parse::<u8>().ok()?.min(100));
        } else if let Some(ms) = word.strip_prefix("len=") {
            len_ms = ms.parse().ok()?;
        } else if word.starts_with("cuts=") {
        } else if let Some(stretch) = word.strip_prefix('!') {
            off.push(stretch.split_once('-').and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)))?);
        } else if let Some(stretch) = word.strip_prefix('?') {
            unsure.push(stretch.split_once('-').and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)))?);
        } else {
            pieces.push(word.split_once(':').and_then(|(from, later)| Some((from.parse().ok()?, later.parse().ok()?)))?);
        }
    }
    let sure = sure?;
    (!pieces.is_empty()).then(|| Some(Picture { id: id.to_owned(), pieces, off, unsure, sure, len_ms, own: false }))
}

/// The note `noted` reads back.
fn note_of(from: &str, picture: Option<&Picture>) -> String {
    match picture {
        Some(p) => {
            let words = p.pieces.iter().map(|(from, later)| format!("{from}:{later}")).chain(p.off.iter().map(|(from, to)| format!("!{from}-{to}"))).chain(p.unsure.iter().map(|(from, to)| format!("?{from}-{to}")));
            format!("{from} {} {} sure={} len={} cuts=2", p.id, words.collect::<Vec<_>>().join(" "), p.sure, p.len_ms)
        }
        None => format!("{from} none"),
    }
}

/// The picture of a note whose video is compared with its song once more:
/// - one made before `line_up` could tell a cut (no "cuts=" in it) that has ten
///   seconds or more of the song the video was found not to have. A video that cuts
///   a verse was noted so, in one piece, with everything after the cut taken for
///   missing;
/// - one made before a scene had to land ("cuts=1") with a stretch missing that
///   starts on a part's edge (whole ten-second parts that didn't agree, not a cut
///   told to a fifth of a second) where the video still plays: a scene on one part
///   alike two bars on may have put the parts around it out of place. Not the tail
///   past the video's end.
///
/// Every other note stays as it is: "none", a video with nothing missing, and any
/// note marked "cuts=2" or later, whatever it says.
fn due_again(note: &str, from: &str) -> Option<Picture> {
    let marked = note.split_whitespace().find_map(|word| word.strip_prefix("cuts="));
    let picture = noted(note, from)??;
    let due = match marked {
        None => picture.off.iter().any(|(from, to)| to.saturating_sub(*from) >= 10_000),
        // (The first ten seconds of it lie inside the video, as far as its length is
        // known.)
        Some("1") => picture.off.iter().any(|&(from, _)| from % 10_000 == 0 && picture.len_ms > 0 && picture.at(from).saturating_add(10_000) <= picture.len_ms),
        Some(_) => false,
    };
    due.then_some(picture)
}

/// Whether a note that is `due_again` is looked at again now: only for the song
/// playing, while its video is being shown, and never from the checks kept for the
/// songs played (`spare`: how many of the hour's are left past those; none also
/// while YouTube refuses this computer).
fn looks_again(spend: Spend, showing: bool, spare: usize) -> bool {
    matches!(spend, Spend::Playing(_)) && showing && spare > 0
}

/// The songs whose note was looked at again this session, by the upload their audio
/// came from: one that couldn't be fetched waits for another session.
static AGAIN: Memo<()> = Memo::new();

/// Compares a song (`song`, its sound) once more with the video noted for it
/// (`old`), now that a cut can be told: what to note in its place, marked as
/// compared. The same video's sound is fetched (`fetch`), nothing else is asked, and
/// the answer "this is its video" stays whatever comes of it: the picture as it was
/// when the video is gone, or doesn't line up this time. `None` when the sound
/// couldn't be fetched now: the note is left as it is, unmarked, for another day.
fn compared_again(old: &Picture, song: &[f32], fetch: &mut dyn FnMut(&str) -> Fetched, say: &mut dyn FnMut(String)) -> Option<Picture> {
    let sound = match fetch(&old.id) {
        Fetched::Sound(sound) => sound,
        Fetched::Gone => {
            say(format!("{}: gone for good, its place stays as noted", old.id));
            return Some(old.clone());
        }
        Fetched::Failed => {
            say(format!("{}: its sound could not be fetched to compare again", old.id));
            return None;
        }
    };
    let Some(fit) = align(song, &sound).filter(Fit::holds) else {
        say(format!("{}: compared again, its place stays as noted", old.id));
        return Some(old.clone());
    };
    say(format!("{}: compared again, {} of {} parts agree in {} piece(s), {:.0}% sure; {}", old.id, fit.agreeing, fit.parts, fit.pieces.len(), fit.sure * 100.0, part_scores(&fit.scored, &fit.pieces)));
    Some(Picture { id: old.id.clone(), pieces: fit.pieces, off: fit.off, unsure: fit.unsure, sure: (fit.sure * 100.0).round() as u8, len_ms: (sound.len() * 1000 / RATE) as u32, own: false })
}

/// Whose sound music videos play with where a song has no choice of its own (Sync's
/// for that song): Settings' "Music video audio". `Auto` leaves it to each song (see
/// `plays_own_sound`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum MvAudio {
    #[default]
    Auto,
    /// The record's, always: "Always studio".
    Studio,
    /// The video's own, always: "Always video".
    Video,
}

/// The listener's "Music video audio" (see `MvAudio`), as Settings last set it.
static MV_AUDIO: AtomicU8 = AtomicU8::new(0);

/// Sets "Music video audio" for every song with no choice of its own.
pub fn set_mv_audio(audio: MvAudio) {
    MV_AUDIO.store(audio as u8, Ordering::Relaxed);
}

/// "Music video audio", as last set.
pub fn mv_audio() -> MvAudio {
    match MV_AUDIO.load(Ordering::Relaxed) {
        1 => MvAudio::Studio,
        2 => MvAudio::Video,
        _ => MvAudio::Auto,
    }
}

/// Whose sound a song plays with its video: its own choice (Sync's), or where it has
/// none (`Auto`, which is also what a song never set has), "Music video audio" for
/// every song, itself `Auto` unless set.
pub fn sound_chosen(choice: Choice, global: MvAudio) -> Sound {
    match (choice.sound, global) {
        (Sound::Auto, MvAudio::Studio) => Sound::Song,
        (Sound::Auto, MvAudio::Video) => Sound::Video,
        (sound, _) => sound,
    }
}

/// Whose sound a song plays while its music video shows, as the listener chose it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Sound {
    /// The record's where it lines up cleanly with the picture, the video's own where
    /// it doesn't (see `clean`).
    #[default]
    Auto,
    /// Always the video's own: its intro, its scenes, its edit of the song.
    Video,
    /// Always the record's, with the cover over what the video doesn't have.
    Song,
}

/// What the listener set for a song's video: how much later than lined up its
/// picture shows (ms; earlier when less than nothing), and whose sound plays with it.
/// Kept in the profile (`choices_file`), not beside the song's audio, so it outlives
/// the bank letting the audio go, and applied every time.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Choice {
    pub nudge_ms: i32,
    pub sound: Sound,
}

/// The furthest a nudge goes either way, in ms. The record's sound is played under the
/// picture by itself only when its place is settled to the ms (`clean`: a 60 ms reach
/// either side of the 20 ms outline's place); what a nudge is for beyond that is the
/// listener's own sense of it, a decoder's delay, or a place chosen by hand where the
/// match was rough. A picture further out than three seconds isn't a little off but
/// lined up with the wrong part of the video, which no nudge mends: another version is
/// ("Wrong version?"). Its own, not `LEAD_MS`: a longer intro allowed under the record
/// doesn't make a lined-up picture any further off.
pub const NUDGE_MAX_MS: i32 = 3000;

impl Choice {
    /// This choice with the nudge moved by `by` ms, kept within `NUDGE_MAX_MS`.
    pub fn nudged(self, by: i32) -> Self {
        Self { nudge_ms: (self.nudge_ms.saturating_add(by)).clamp(-NUDGE_MAX_MS, NUDGE_MAX_MS), ..self }
    }
}

/// How many songs' choices are kept: the latest made. An older one goes first.
const KEPT_CHOICES: usize = 2000;

/// The choices read so far, by song. (Asked for every frame the video shows.)
static CHOICES: Mutex<Option<HashMap<String, Choice>>> = Mutex::new(None);

/// The choices as kept on disk, oldest first: (song's uri, `choice_note`).
static NOTES: Mutex<Option<Vec<(String, String)>>> = Mutex::new(None);

fn choices_file() -> std::path::PathBuf {
    // (The tests' own, never the profile's.)
    #[cfg(test)]
    let file = crate::store::test_run().join("video-choices.json");
    #[cfg(not(test))]
    let file = crate::config::dir().join("video-choices.json");
    file
}

/// Where an older noobify kept a song's choice: a ".sync" beside its audio in the bank.
/// The bank's tidy never knew it (see `bank::BESIDES`), so it stayed behind, unbounded,
/// as songs came and went; it is taken into `choices_file` the first time it is read.
fn old_choice_file(track: &Track) -> Option<std::path::PathBuf> {
    Some(crate::youtube::video_note(track)?.with_extension("sync"))
}

fn read_notes(file: &std::path::Path) -> Vec<(String, String)> {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_notes(file: &std::path::Path, notes: &[(String, String)]) -> std::io::Result<()> {
    crate::config::save(file, serde_json::to_vec(notes)?)
}

/// Puts a song's note last, as the latest, or takes it out (`None`), and keeps only
/// the latest `KEPT_CHOICES`.
fn note_down(notes: &mut Vec<(String, String)>, uri: &str, note: Option<String>) {
    notes.retain(|(u, _)| u != uri);
    notes.extend(note.map(|n| (uri.to_owned(), n)));
    let over = notes.len().saturating_sub(KEPT_CHOICES);
    notes.drain(..over);
}

/// A song's note in `notes` (kept in `file`), taking in its older ".sync" (`old`) when
/// it has none yet: the ".sync" goes once its note is safely in `file`.
fn note_of_song(file: &std::path::Path, notes: &mut Vec<(String, String)>, uri: &str, old: Option<&std::path::Path>) -> Option<String> {
    if let Some((_, note)) = notes.iter().find(|(u, _)| u == uri) {
        return Some(note.clone());
    }
    let old = old?;
    let note = std::fs::read_to_string(old).ok()?.trim().to_owned();
    note_down(notes, uri, Some(note.clone()));
    if save_notes(file, notes).is_ok() {
        let _ = std::fs::remove_file(old);
    }
    Some(note)
}

/// A note read back: "<audio's id> <nudge> <auto|video|song>". The nudge was made
/// against the audio it names, and counts for nothing once the song plays another
/// upload ("Wrong version?"); whose sound to play stays chosen. A nudge beyond
/// `NUDGE_MAX_MS` (one an older noobify let grow) is taken as far as it goes.
fn read_choice(note: &str, from: Option<&str>) -> Choice {
    let mut words = note.split_whitespace();
    let (audio, nudge, sound) = (words.next(), words.next().and_then(|n| n.parse::<i64>().ok()), words.next());
    let sound = match sound {
        Some("video") => Sound::Video,
        Some("song") => Sound::Song,
        _ => Sound::Auto,
    };
    let nudge = nudge.unwrap_or(0).clamp(-NUDGE_MAX_MS as i64, NUDGE_MAX_MS as i64) as i32;
    Choice { nudge_ms: if audio.is_some() && audio == from { nudge } else { 0 }, sound }
}

/// The note of a choice made against the audio `from` ("-" when the song has none
/// matched, which no audio's id is: a nudge then counts for nothing).
fn choice_note(from: &str, c: Choice) -> String {
    let sound = match c.sound {
        Sound::Auto => "auto",
        Sound::Video => "video",
        Sound::Song => "song",
    };
    format!("{from} {} {sound}", c.nudge_ms.clamp(-NUDGE_MAX_MS, NUDGE_MAX_MS))
}

/// What the listener set for this song's video (nothing set: the defaults).
pub fn choice(track: &Track) -> Choice {
    if let Some(known) = CHOICES.lock().unwrap().get_or_insert_with(HashMap::new).get(&track.uri) {
        return *known;
    }
    let file = choices_file();
    let note = {
        let mut notes = NOTES.lock().unwrap();
        let notes = notes.get_or_insert_with(|| read_notes(&file));
        note_of_song(&file, notes, &track.uri, old_choice_file(track).as_deref())
    };
    let read = note.map(|note| read_choice(&note, crate::youtube::matched_id(track).as_deref())).unwrap_or_default();
    CHOICES.lock().unwrap().get_or_insert_with(HashMap::new).insert(track.uri.clone(), read);
    read
}

/// Keeps what the listener set for this song's video, for every time it plays.
pub fn choose(track: &Track, c: Choice) {
    let c = c.nudged(0);
    CHOICES.lock().unwrap().get_or_insert_with(HashMap::new).insert(track.uri.clone(), c);
    let note = (c != Choice::default()).then(|| choice_note(crate::youtube::matched_id(track).as_deref().unwrap_or("-"), c));
    let file = choices_file();
    let mut notes = NOTES.lock().unwrap();
    let notes = notes.get_or_insert_with(|| read_notes(&file));
    note_down(notes, &track.uri, note);
    if save_notes(&file, notes).is_ok() {
        // (An older ".sync" would otherwise be taken in again once this one is let go.)
        if let Some(old) = old_choice_file(track) {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Forgets what was read of a song's choice: its audio has changed ("Wrong
/// version?"), and a nudge made against the old one no longer counts.
pub fn forget_choice(uri: &str) {
    CHOICES.lock().unwrap().get_or_insert_with(HashMap::new).remove(uri);
}

/// Whether the music video is being shown: the Now Playing page is open (in the
/// full window) with its Video switch on. A note due again is looked at only then
/// (`looks_again`).
static SHOWING: AtomicBool = AtomicBool::new(false);

pub fn set_showing(on: bool) {
    SHOWING.store(on, Ordering::Relaxed);
}

/// Whether the video's own sound may come in: the video is shown, and the window can
/// be seen and has the focus (see `gate`). A song started then plays its video's own
/// sound where that is what goes with the picture (`voice`); one started otherwise
/// plays the record's, and a switch to the video's sound is never made meanwhile
/// (see `Engine::take_over`).
static VOICING: AtomicBool = AtomicBool::new(false);

pub fn set_voicing(on: bool) {
    VOICING.store(on, Ordering::Relaxed);
}

pub fn is_voicing() -> bool {
    VOICING.load(Ordering::Relaxed)
}

/// How long the window has to have been on the video, focused, before the song
/// playing switches to the video's own sound (see `gate`).
pub const DWELL: Duration = Duration::from_millis(1200);

/// When the window came to be on the video, focused (`since`), now that it is
/// (`showing`) or isn't; and whether that has been for `DWELL`.
pub fn dwell(since: Option<Instant>, showing: bool, now: Instant) -> (Option<Instant>, bool) {
    let since = if showing { Some(since.unwrap_or(now)) } else { None };
    (since, since.is_some_and(|t| now.saturating_duration_since(t) >= DWELL))
}

/// What `gate` decides from, each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GateInput {
    /// Now Playing is open in the full window (not the mini player).
    pub on_now_playing: bool,
    pub video_on: bool,
    /// The window isn't minimized or hidden (`in_view`).
    pub window_visible: bool,
    pub window_focused: bool,
    /// Settings: music videos "When focused".
    pub video_focus_only: bool,
    /// Focused on the video for `DWELL` (see `dwell`).
    pub dwell_met: bool,
    /// The video has shown a picture, and hasn't failed.
    pub video_rendered: bool,
    /// The song's sound would be the video's own (see `plays_own_sound`).
    pub want_mv_audio: bool,
    /// It is the video's own now.
    pub currently_voiced: bool,
    /// The listener asked for the record's: the Video switch off, or Sync's "Song audio".
    pub explicit_song_intent: bool,
}

/// What the song's sound does about its video.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevoiceAction {
    None,
    SwapToVideo,
    SwapToSong,
    /// A switch to the video's sound asked and not made yet is let go.
    CancelInFlightVideoSwap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    /// The video is decoded and drawn (`set_watching`, Now Playing's wide picture).
    pub visual_ok: bool,
    /// Songs starting now play their video's own sound (`set_voicing`).
    pub showing: bool,
    pub revoice: RevoiceAction,
}

/// Whether the video is watched, and whether its own sound may come in: the one only
/// where it can be seen (and, set to "When focused", has the focus); the other only
/// with the window focused on Now Playing, whatever that setting. The song playing
/// switches to the video's sound only once the window has stayed so for `DWELL` and
/// the video has shown a picture; and back to the record's only when the listener
/// asks, never as the window loses the focus or Now Playing is left (the song plays
/// on as it is, and the next one starts on the record's).
pub fn gate(i: GateInput) -> Gate {
    let seen = i.on_now_playing && i.video_on && i.window_visible;
    let visual_ok = seen && (!i.video_focus_only || i.window_focused);
    let showing = seen && i.window_focused;
    let revoice = match (i.want_mv_audio, i.currently_voiced) {
        (true, false) if showing && i.dwell_met && i.video_rendered => RevoiceAction::SwapToVideo,
        (true, false) => RevoiceAction::CancelInFlightVideoSwap,
        (false, true) if i.explicit_song_intent => RevoiceAction::SwapToSong,
        _ => RevoiceAction::None,
    };
    Gate { visual_ok, showing, revoice }
}

/// Whether the song plays its video's own sound while the video shows, rather than
/// the record's: as the listener chose for it, or for every song ("Music video audio",
/// see `sound_chosen`), or, left to itself, when the record does not line up cleanly with
/// the picture (a short film first, a scene, a place not surely known). Never for a
/// song that is the video's own upload: that is its sound.
pub fn plays_own_sound(_track: &Track, picture: &Picture, choice: Choice) -> bool {
    own_sound(picture, sound_chosen(choice, mv_audio()))
}

/// `plays_own_sound`, for the sound chosen (`sound_chosen`).
fn own_sound(picture: &Picture, sound: Sound) -> bool {
    !picture.own
        && match sound {
            Sound::Video => true,
            Sound::Song => false,
            Sound::Auto => !picture.clean(),
        }
}

/// Whether the listener has the song play the record's sound under its video: the
/// Video switch off, or the sound they chose (Sync's "Song audio", or "Auto" where the
/// record lines up cleanly) not the video's own. Never from where the window is: a
/// blur, a minimize or another page leaves it as it was.
pub fn asks_for_song(video_on: bool, track: &Track, picture: &Picture, choice: Choice) -> bool {
    !video_on || !plays_own_sound(track, picture, choice)
}

/// The video whose own sound a song starting now plays, and how long it is (ms, 0 if
/// not known), when that is what goes with its picture (`plays_own_sound`) and the
/// video is being watched (`is_voicing`). Read from what is noted: never asks YouTube.
pub fn voice(track: &Track) -> Option<(String, u32)> {
    if !is_voicing() || crate::youtube::refused() {
        return None;
    }
    let from = crate::youtube::matched_id(track)?;
    let picture = noted(&std::fs::read_to_string(crate::youtube::video_note(track)?).ok()?, &from)??;
    (plays_own_sound(track, &picture, choice(track)) && !gone(&picture.id)).then(|| (picture.id.clone(), picture.len_ms))
}

/// The music video a song shows, from what is on this PC alone: the song's own
/// upload, when YouTube has said it is a music video, or what is noted beside its
/// audio. Never asks YouTube, and never waits for the song's audio to arrive (as
/// `find_picture` does, to line a video up): so `None` also when it isn't known yet.
pub fn known_picture(track: &Track) -> Option<Picture> {
    if let crate::youtube::Source::Video(id, _) = crate::youtube::source_for(track, true)? {
        match known_kind(&id)? {
            Kind::Video => return Some(Picture::own(&id)),
            Kind::Record => {}
            Kind::Other => return None,
        }
    }
    let from = crate::youtube::matched_id(track)?;
    let note = std::fs::read_to_string(crate::youtube::video_note(track)?).ok();
    match note.and_then(|note| noted(&note, &from)) {
        Some(known) => known,
        None if from.len() == 11 && known_kind(&from) == Some(Kind::Video) => Some(Picture::own(&from)),
        None => None,
    }
}

/// Whether the song's known picture on disk is an old note due to be compared again
/// (see `due_again`). Pure disk check: never asks YouTube or waits on the bank.
pub fn known_picture_due(track: &Track) -> bool {
    let (Some(from), Some(path)) = (crate::youtube::matched_id(track), crate::youtube::video_note(track)) else {
        return false;
    };
    std::fs::read_to_string(path).ok().is_some_and(|note| due_again(&note, &from).is_some())
}

/// Whether the music video is on screen as songs start: Now Playing is open with its
/// Video switch on, and the window is as the setting asks ("When focused": focused).
/// Only then are videos fetched ahead and waited for (see `starting`): with videos
/// off, or out of sight, nothing is fetched, and a song starts as soon as its sound.
static WATCHING: AtomicBool = AtomicBool::new(false);

/// Whether the music video is on screen as songs start (see `WATCHING`).
pub fn watching() -> bool {
    WATCHING.load(Ordering::Relaxed)
}

pub fn set_watching(on: bool) {
    if WATCHING.swap(on, Ordering::Relaxed) && !on {
        READY.lock().unwrap().take();
    }
}

/// How long a song's start waits for its video's first pictures once its sound is
/// ready (at once, for a song in the bank): past this the song starts, and the picture
/// comes in over the cover when it is here.
pub const WAIT: Duration = Duration::from_millis(1500);

/// Where a song's video stands as the song is about to start.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Coming {
    /// No video to wait for: the song has none known, or videos aren't being shown.
    Nothing,
    /// On its way.
    Arriving,
    /// Its first pictures are here.
    Here,
    /// It couldn't be had (or was let go of).
    Failed,
}

/// Whether a song whose sound has been ready for `ready_for` may start: at once,
/// unless its video is still on its way, and then once `WAIT` has passed.
pub fn may_start(coming: Coming, ready_for: Duration) -> bool {
    coming != Coming::Arriving || ready_for >= WAIT
}

/// A video opened before it is shown: for the song starting, its fetch and first
/// pictures part of the song's start, or for the song after the one playing, near its
/// end. The page takes it when it shows that video (`Video::take_or_open`). One at a
/// time: another wanted lets this one go.
struct Ready {
    uri: String,
    id: String,
    video: Video,
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);

/// Every video open (on the page or ready), by id: a song starting holds for the one
/// already fetching for it rather than fetching it twice.
static OPEN: Mutex<Vec<(String, std::sync::Weak<Shared>)>> = Mutex::new(Vec::new());

fn coming_of(s: &Shared) -> Coming {
    if s.failed.load(Ordering::Relaxed) || s.stop.load(Ordering::Relaxed) {
        Coming::Failed
    } else if s.seen.load(Ordering::Relaxed) || !s.frames.lock().unwrap().is_empty() {
        Coming::Here
    } else {
        Coming::Arriving
    }
}

/// Where in the video the picture for the record's sound at `song_ms` shows, as the
/// listener nudged it (`Choice::nudge_ms`: later than lined up when more than
/// nothing). The video's clock under the record, and where its own sound carries on
/// from when the song switches to it.
pub fn video_clock(picture: &Picture, choice: Choice, song_ms: u32) -> u32 {
    (picture.at(song_ms) as i64 - choice.nudge_ms as i64).max(0) as u32
}

/// The other way: where in the record the video's sound at `video_ms` is, by the same
/// nudge. What the record's lyrics follow under the video's own sound, and where the
/// record carries on from when the song switches back to it.
pub fn song_clock(picture: &Picture, choice: Choice, video_ms: u32) -> u32 {
    picture.song_at((video_ms as i64 + choice.nudge_ms as i64).max(0) as u32)
}

/// Whether `song_ms` falls in a stretch the video does not have (`off`) under the
/// video's own sound (superseded in production by `Picture::song_at_checked` /
/// `SyncClock`, kept for unit tests).
#[cfg(test)]
pub fn unplaced(picture: &Picture, voiced: bool, song_ms: u32) -> bool {
    voiced && !picture.own && !picture.shows(song_ms)
}

/// Where in the video a song starting from its beginning is: the record's place in it
/// (as nudged), or the video's own start under its own sound.
fn start_in(track: &Track, picture: &Picture, voiced: bool) -> u32 {
    if picture.own || voiced { 0 } else { video_clock(picture, choice(track), 0) }
}

/// Puts the video of `track`, which is starting now, on its way with its sound, when
/// videos are being shown and the video is known (`known_picture`): the one fetched
/// ahead for it, one already open, or a new one. `voiced`: the song plays the video's
/// own sound. Says where the video stands, for the sound to wait on (`may_start`).
pub fn starting(track: &Track, voiced: bool, wake: impl Fn() + Send + Sync + 'static) -> impl Fn() -> Coming + Send + 'static {
    let mut ready = READY.lock().unwrap();
    // (One fetched ahead for another song: not coming now.)
    let stale = ready.take_if(|r| r.uri != track.uri);
    let picture = Some(()).filter(|_| WATCHING.load(Ordering::Relaxed) && !crate::youtube::holding_extras()).and_then(|_| known_picture(track));
    let shared = picture.map(|picture| {
        if let Some(r) = ready.as_ref().filter(|r| r.id == picture.id) {
            return r.video.shared.clone();
        }
        let open = OPEN.lock().unwrap().iter().filter(|(id, _)| *id == picture.id).find_map(|(_, s)| s.upgrade()).filter(|s| !s.stop.load(Ordering::Relaxed));
        open.unwrap_or_else(|| {
            let video = Video::open(&picture.id, start_in(track, &picture, voiced), watched() as f32, wake);
            let shared = video.shared.clone();
            *ready = Some(Ready { uri: track.uri.clone(), id: picture.id.clone(), video });
            shared
        })
    });
    drop((ready, stale));
    move || shared.as_deref().map_or(Coming::Nothing, coming_of)
}

/// How near its end (ms) the song playing is when the next one's video is fetched.
const AHEAD_MS: u32 = 20_000;

/// Whether, `pos_ms` into a song `len_ms` long, the next song's video is fetched now:
/// in the song's last `AHEAD_MS`, once it has played a while (a song skipped through
/// isn't worth the request), and only for a song whose length is known.
pub fn fetch_ahead(pos_ms: u32, len_ms: u32) -> bool {
    len_ms > 0 && pos_ms >= 10_000 && len_ms.saturating_sub(pos_ms) <= AHEAD_MS
}

/// Fetches the video of `next`, the song after the one playing, so it starts with its
/// picture (see `starting`): once a song, when videos are being shown, while noobify
/// asks YouTube at its usual pace (never while it is near its limit, nor refused),
/// and only for a video already known. The request goes through the YouTube gate as
/// any video's does.
pub fn ahead(next: &Track, wake: impl Fn() + Send + Sync + 'static) {
    static ASKED: Mutex<String> = Mutex::new(String::new());
    {
        let mut asked = ASKED.lock().unwrap();
        if *asked == next.uri || !WATCHING.load(Ordering::Relaxed) || crate::youtube::pace() != crate::youtube::Pace::Calm || crate::youtube::holding_extras() {
            return;
        }
        asked.clone_from(&next.uri);
    }
    let next = next.clone();
    crate::pool::spawn(move || {
        let Some(picture) = known_picture(&next) else { return };
        let at = start_in(&next, &picture, voice(&next).is_some());
        let mut ready = READY.lock().unwrap();
        if ready.as_ref().is_some_and(|r| r.uri == next.uri) {
            return;
        }
        crate::trace(&format!("video: fetching {} ahead, for the next song", picture.id));
        *ready = Some(Ready { uri: next.uri.clone(), id: picture.id.clone(), video: Video::open(&picture.id, at, watched() as f32, wake) });
    });
}

/// What looking for a song's music video came to.
#[derive(Clone, PartialEq, Debug)]
pub enum Found {
    /// This video, and where the song lies in it.
    Video(Picture),
    /// The song has no music video: YouTube said what its upload is, or the videos
    /// it lists were tried and none is the song's (also a local file, which has no
    /// YouTube audio to line one up with). Not asked again.
    NoVideo,
    /// Not known now: YouTube wouldn't say (a refusal, a bot check), the song's audio
    /// didn't come, or a video couldn't be tried. Asked again later (see `Retries`).
    Unsure,
    /// Not known now, because no check of what a video is was left for the song (the
    /// hour's spent or held, or its own `CHECKS_A_SONG` taken): asked again once there
    /// is one, using up none of its tries (see `Retries`), and never settled as none.
    Checks,
}

/// What a YouTube song's own upload being `said` (by YouTube, or `None` when it
/// wouldn't say) settles about its video, or `None` when a video is still to be looked
/// for (the label's audio, whose video is another upload).
fn by_kind(id: &str, said: Option<Kind>) -> Option<Found> {
    match said {
        None => Some(Found::Unsure),
        Some(Kind::Video) => Some(Found::Video(Picture::own(id))),
        Some(Kind::Record) => None,
        Some(Kind::Other) => Some(Found::NoVideo),
    }
}

/// What trying a song's official videos came to: the one that is the song's, or none
/// of them when every one could be tried (`sure`), or else not known.
fn tried(picture: Option<Picture>, sure: bool) -> Found {
    match picture {
        Some(picture) => Found::Video(picture),
        None if sure => Found::NoVideo,
        None => Found::Unsure,
    }
}

/// How long after each answer that couldn't tell (`Found::Unsure`) a song's video is
/// asked about again: after the last, not again this session (a song played again
/// in another session is asked afresh).
const RETRY_AFTER: [Duration; 3] = [Duration::from_secs(30), Duration::from_secs(120), Duration::from_secs(600)];

/// How many answers that couldn't tell (`Found::Unsure`) a song's video may have in a
/// session, those under a hold included: past them it is let be for the session. A
/// hold that comes and goes (YouTube's "slow down" flapping) used none of the tries,
/// so it was asked again after each, without end. Four are the tries themselves (the
/// first and `RETRY_AFTER`'s); two more are for holds that begin while it is asked.
const MAX_ASKS: usize = 6;

/// The music videos of the songs played this session, as far as they are known: what
/// was found, and for a song whose answer couldn't tell, when to ask again.
#[derive(Default)]
pub struct Retries {
    songs: HashMap<String, Asked>,
    /// Each song's answers that couldn't tell this session (see `MAX_ASKS`).
    unsure: HashMap<String, usize>,
    /// Previously known `Picture` kept visible while a background `due_again` re-check
    /// runs, so the UI never drops to `None` while waiting.
    fallback: HashMap<String, Picture>,
    /// URIs whose synchronous disk-note hydration check has already been attempted this
    /// session (reset on `forget`), preventing per-frame disk reads while `holding`
    /// keeps `look` at `Look::Wait(None)` with no entry in `songs`.
    hydrated: HashSet<String>,
}

#[derive(Clone, Debug)]
enum Asked {
    /// Being looked for, after this many answers that couldn't tell.
    Asking(usize),
    /// Settled for the session.
    Known(Option<Picture>),
    /// Couldn't tell this many times; asked again from `Instant` on.
    Waiting(usize, Instant),
    /// Couldn't tell this many times, and waits for a check to be left for it (see
    /// `Found::Checks`).
    ForChecks(usize),
}

/// What to do about a song's video now (see `Retries::look`).
#[derive(Debug, PartialEq)]
pub enum Look {
    /// Known: this picture, or none.
    Known(Option<Picture>),
    /// Look for it now (and tell `answered` what was found).
    Ask,
    /// Not known yet: being looked for, or held back; asked again in this long if
    /// that is known.
    Wait(Option<Duration>),
}

impl Retries {
    /// What to do about `uri`'s video at `now`. Nothing is asked while `holding` (YouTube
    /// refuses this computer, or noobify is near its limit): it is asked once that is
    /// over; nor, for a song that found no check left, until `checks` (one is left for
    /// it now). `Look::Ask` is given once per try; the song is then being looked for.
    pub fn look(&mut self, uri: &str, now: Instant, holding: bool, checks: impl FnOnce() -> bool) -> Look {
        let unsure = match self.songs.get(uri) {
            Some(Asked::Known(picture)) => return Look::Known(picture.clone()),
            Some(Asked::Asking(_)) => return Look::Wait(None),
            Some(Asked::Waiting(_, at)) if now < *at => return Look::Wait(Some(*at - now)),
            Some(Asked::Waiting(unsure, _)) => *unsure,
            Some(Asked::ForChecks(unsure)) => {
                let unsure = *unsure;
                if holding || !checks() {
                    return Look::Wait(None);
                }
                unsure
            }
            None => 0,
        };
        if holding {
            return Look::Wait(None);
        }
        self.songs.insert(uri.to_owned(), Asked::Asking(unsure));
        Look::Ask
    }

    /// What looking for `uri`'s video found, at `now`. One that couldn't tell while
    /// `holding` (YouTube began refusing this computer, or noobify neared its limit,
    /// while it was being looked for) is no try: it is asked once that is over, however
    /// long it lasts, and is never given up on for it.
    ///
    /// One that found no check left for it (`Found::Checks`) is no try either: it is
    /// asked once one is. An answer that couldn't tell past `MAX_ASKS` lets it be.
    pub fn answered(&mut self, uri: &str, found: Found, now: Instant, holding: bool) {
        let tries = match self.songs.get(uri) {
            Some(Asked::Asking(n) | Asked::Waiting(n, _) | Asked::ForChecks(n)) => *n,
            _ => 0,
        };
        if found == Found::Unsure {
            let unsure = self.unsure.entry(uri.to_owned()).or_default();
            *unsure += 1;
            if *unsure >= MAX_ASKS {
                let kept = self.fallback.remove(uri);
                self.songs.insert(uri.to_owned(), Asked::Known(kept));
                return;
            }
        }
        let asked = match found {
            Found::Video(picture) => {
                self.fallback.remove(uri);
                Asked::Known(Some(picture))
            }
            Found::NoVideo => {
                self.fallback.remove(uri);
                Asked::Known(None)
            }
            Found::Checks => Asked::ForChecks(tries),
            Found::Unsure if holding => {
                Asked::Waiting(tries, now)
            }
            Found::Unsure => match RETRY_AFTER.get(tries) {
                Some(after) => Asked::Waiting(tries + 1, now + *after),
                None => Asked::Known(self.fallback.remove(uri)),
            },
        };
        self.songs.insert(uri.to_owned(), asked);
    }

    /// Settles `uri`'s video as `picture` for now, whatever was known.
    pub fn set(&mut self, uri: &str, picture: Option<Picture>) {
        self.fallback.remove(uri);
        self.hydrated.insert(uri.to_owned());
        self.songs.insert(uri.to_owned(), Asked::Known(picture));
    }

    /// Marks synchronous disk-note hydration as attempted for `uri`, returning `true`
    /// only on the first attempt (until `forget(uri)` resets it, e.g. on rematch), and
    /// `false` if `uri` already has a session entry. Prevents per-frame disk reads when
    /// `holding` keeps `look` at `Look::Wait(None)` with no disk note present.
    pub fn try_hydrate(&mut self, uri: &str) -> bool {
        if self.songs.contains_key(uri) || self.fallback.contains_key(uri) {
            return false;
        }
        self.hydrated.insert(uri.to_owned())
    }

    /// Keeps `picture` visible while a background `due_again` lookup runs for `uri`.
    pub fn keep_while_asking(&mut self, uri: &str, picture: Picture) {
        self.hydrated.insert(uri.to_owned());
        self.fallback.insert(uri.to_owned(), picture);
    }

    /// Forgets what was known of `uri`'s video: it is looked for afresh.
    pub fn forget(&mut self, uri: &str) {
        self.songs.remove(uri);
        self.unsure.remove(uri);
        self.fallback.remove(uri);
        self.hydrated.remove(uri);
    }

    /// `look`, for a window drawn again and again: the picture known for `uri` now, and
    /// how soon to look again when that is known. When the song is due to be looked
    /// for, `start` begins that (its answer comes to `answered`).
    pub fn want(&mut self, uri: &str, now: Instant, holding: bool, checks: impl FnOnce() -> bool, start: impl FnOnce()) -> (Option<Picture>, Option<Duration>) {
        match self.look(uri, now, holding, checks) {
            Look::Known(picture) => (picture, None),
            Look::Wait(after) => (self.fallback.get(uri).cloned(), after),
            Look::Ask => {
                start();
                (self.fallback.get(uri).cloned(), None)
            }
        }
    }
}

/// Answers kept for the session, so a song's video looked for again (see `Retries`)
/// asks only what is still unknown: the same question asked again gets the same
/// answer, and asking costs YouTube's patience.
pub(crate) struct Memo<V>(Mutex<Option<HashMap<String, V>>>);

impl<V: Clone> Memo<V> {
    pub(crate) const fn new() -> Self {
        Memo(Mutex::new(None))
    }

    pub(crate) fn get(&self, key: &str) -> Option<V> {
        self.0.lock().unwrap().as_ref()?.get(key).cloned()
    }

    pub(crate) fn keep(&self, key: &str, value: V) {
        self.0.lock().unwrap().get_or_insert_with(HashMap::new).insert(key.to_owned(), value);
    }

    /// The answer kept for `key`, or `ask`'s, kept when `keeps` says it is one (not
    /// "couldn't be asked"). (Not held while asking: songs are looked for at once.)
    pub(crate) fn or_ask(&self, key: &str, ask: impl FnOnce() -> V, keeps: impl FnOnce(&V) -> bool) -> V {
        if let Some(known) = self.get(key) {
            return known;
        }
        let said = ask();
        if keeps(&said) {
            self.keep(key, said.clone());
        }
        said
    }
}

/// Why a candidate for a song's video isn't it, known this session (by the upload the
/// song's audio came from, then the candidate's id): not the song's (it didn't line
/// up, its picture is a still, it is too short to tell), or gone for good.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ruled {
    NotIt,
    Gone,
}

static RULED: Memo<Ruled> = Memo::new();

/// Tries a song's official videos (`found`; its audio from upload `from`), the
/// likeliest first, three at most (each is a request of YouTube): the one that is the
/// song's, and whether every one could be tried (`sure`). Those ruled out this
/// session are not fetched again, and a video gone for good counts as tried: before,
/// a private one made every later look fetch all three again, and never settle.
fn pick_among(found: &[(String, u32)], from: &str, refused: &dyn Fn() -> bool, fetch: &mut dyn FnMut(&str) -> Fetched, fit: &mut dyn FnMut(&str, u32, &[f32], &mut dyn FnMut(String)) -> Option<Picture>, say: &mut dyn FnMut(String)) -> (Option<Picture>, bool) {
    let (mut picture, mut sure) = (None, true);
    for (id, secs) in found.iter().filter(|(id, secs)| *id != from && *secs <= 1200).take(3) {
        let key = format!("{from} {id}");
        if let Some(ruled) = RULED.get(&key) {
            say(format!("{id}: {ruled:?}, as found earlier"));
            continue;
        }
        if refused() {
            sure = false;
            break;
        }
        let sound = match fetch(id) {
            Fetched::Sound(sound) => sound,
            Fetched::Gone => {
                say(format!("{id}: gone for good (private, taken down, or not for this PC)"));
                RULED.keep(&key, Ruled::Gone);
                continue;
            }
            Fetched::Failed => {
                say(format!("{id}: its sound could not be fetched"));
                sure = false;
                continue;
            }
        };
        if sound.is_empty() {
            say(format!("{id} ({secs} s): its picture is a still, nothing to show"));
            RULED.keep(&key, Ruled::NotIt);
            continue;
        }
        match fit(id, *secs, &sound, say) {
            Some(found) => {
                picture = Some(found);
                break;
            }
            None => RULED.keep(&key, Ruled::NotIt),
        }
    }
    (picture, sure)
}

/// The official music video to show for a song and where the song lies in it (see the
/// top of this file). A song that is itself the video's upload has it by nature. Takes
/// a few seconds the first time a song is asked about, and is read from a note after
/// that.
/// What is asked takes `spend`'s share of the hour's checks: the song playing's, for
/// the song playing (see `youtube::Spend`).
pub fn picture_for(track: &Track, spend: Spend) -> Found {
    find_picture(track, spend, &mut |line| crate::trace(&format!("video: {line}")))
}

/// `picture_for`, telling `say` how it went.
pub fn find_picture(track: &Track, spend: Spend, say: &mut dyn FnMut(String)) -> Found {
    // Every step below asks YouTube something; while it refuses this computer, asking
    // only keeps that going.
    if crate::youtube::holding_extras() {
        say("YouTube is refusing this computer, or noobify is near its limit: not looked for".into());
        return Found::Unsure;
    }
    let Some(source) = crate::youtube::source_for(track, true) else {
        // A file on this PC that isn't there any more, or a song not described yet
        // (which may be by the next time it is asked about).
        return if crate::local::is_local(&track.uri) { Found::NoVideo } else { Found::Unsure };
    };
    let (artist, title) = match &source {
        crate::youtube::Source::Video(id, _) => {
            let said = if id.starts_with("soundcloud:") { Some(Kind::Other) } else { crate::youtube::kind_of(track, spend) };
            if said.is_none() {
                if crate::youtube::checks_left_for(spend) == 0 {
                    say(format!("what {id} is is not known, and no check is left for it now"));
                } else {
                    say(format!("YouTube would not say what {id} is"));
                }
            }
            // (No check left for this song: asked once there is one.)
            if said.is_none() && crate::youtube::checks_left_for(spend) == 0 {
                return Found::Checks;
            }
            if let Some(settled) = by_kind(id, said) {
                return settled;
            }
            // The label's audio: its video is another upload, looked for below.
            (track.artists.clone(), track.name.clone())
        }
        crate::youtube::Source::Match(query, ..) => match query.split_once(" - ") {
            Some((artist, title)) => (artist.to_owned(), title.to_owned()),
            // (Nothing to search for its video by, and there never will be.)
            None => return Found::NoVideo,
        },
        // (A music video is lined up against YouTube's copy of the audio, which a
        // local file doesn't have.)
        crate::youtube::Source::File(_) => {
            say("a local file: no video".into());
            return Found::NoVideo;
        }
    };
    // Check the local disk note BEFORE waiting on `banked_within(track, 90)`: a song
    // whose video (or "none") is already noted returns immediately without blocking on
    // audio download; `banked_within` is only called when no note exists or `due_again`
    // actually needs audio to re-compare.
    if let (Some(from), Some(note)) = (crate::youtube::matched_id(track), crate::youtube::video_note(track)) {
        let read = std::fs::read_to_string(&note).unwrap_or_default();
        if let Some(known) = noted(&read, &from) {
            let old = due_again(&read, &from).filter(|_| looks_again(spend, SHOWING.load(Ordering::Relaxed), crate::youtube::checks_left_for(Spend::Listed)) && AGAIN.get(&from).is_none());
            if let Some(old) = old {
                let Some(audio) = crate::youtube::banked_within(track, 90) else {
                    say(format!("the audio of {title} did not come: waiting to compare {} again", old.id));
                    return Found::Unsure;
                };
                AGAIN.keep(&from, ());
                say(format!("{}: noted by an older line-up, compared again", old.id));
                let song = crate::youtube::decode_mono(&audio, 0, 1200, RATE);
                if let Some(found) = compared_again(&old, &song, &mut sound_of, say) {
                    let _ = crate::config::save(&note, note_of(&from, Some(&found)));
                    return Found::Video(found);
                }
            }
            return tried(known, true);
        }
    }
    let Some(audio) = crate::youtube::banked_within(track, 90) else {
        say(format!("the audio of {title} did not come: nothing to line a picture up with"));
        return Found::Unsure;
    };
    let (Some(from), Some(note)) = (crate::youtube::matched_id(track), crate::youtube::video_note(track)) else {
        say(format!("which upload the audio of {title} came from is not known"));
        return Found::Unsure;
    };
    let read = std::fs::read_to_string(&note).unwrap_or_default();
    if let Some(known) = noted(&read, &from) {
        // A video noted with a long stretch missing, before a cut could be told: its
        // one video is compared once more, the next time the song plays with it.
        let old = due_again(&read, &from).filter(|_| looks_again(spend, SHOWING.load(Ordering::Relaxed), crate::youtube::checks_left_for(Spend::Listed)) && AGAIN.get(&from).is_none());
        if let Some(old) = old {
            AGAIN.keep(&from, ());
            say(format!("{}: noted by an older line-up, compared again", old.id));
            let song = crate::youtube::decode_mono(&audio, 0, 1200, RATE);
            if let Some(found) = compared_again(&old, &song, &mut sound_of, say) {
                let _ = crate::config::save(&note, note_of(&from, Some(&found)));
                return Found::Video(found);
            }
        }
        return tried(known, true);
    }
    // No label's audio was found and the song plays from the video itself.
    if from.len() == 11 && kind(&from, spend) == Some(Kind::Video) {
        return Found::Video(Picture::own(&from));
    }
    let song_ms = Some(track.duration_ms).filter(|ms| *ms > 0).or_else(|| crate::youtube::length_of(track)).unwrap_or(0);
    let Some((found, complete)) = crate::youtube::official_videos(&artist, &title, song_ms / 1000, spend) else {
        say(format!("YouTube could not be asked for the video of {title}"));
        return if crate::youtube::checks_left_for(spend) == 0 { Found::Checks } else { Found::Unsure };
    };
    say(format!("{} official video(s) for {artist} - {title}: {found:?}", found.len()));
    let song = crate::youtube::decode_mono(&audio, 0, 1200, RATE);
    let mut fit = |id: &str, secs: u32, sound: &[f32], say: &mut dyn FnMut(String)| -> Option<Picture> {
        let Some(fit) = align(&song, sound) else {
            say(format!("{id} ({secs} s): too short to compare"));
            return None;
        };
        let pieces: Vec<String> = fit.pieces.iter().map(|(from, later)| format!("from {:.1} s of the song {:+.3} s", *from as f32 / 1000.0, *later as f32 / 1000.0)).collect();
        let off: Vec<String> = fit.off.iter().map(|(from, to)| format!("{:.0}-{:.0} s", *from as f32 / 1000.0, *to as f32 / 1000.0)).collect();
        let verdict = if !fit.holds() { "not this song's video" } else if fit.clean() { "lines up: the record plays under it" } else { "its own telling: plays with its own sound" };
        say(format!("{id} ({secs} s): {} of {} parts agree, {}{}, {:.0}% sure: {verdict}; {}", fit.agreeing, fit.parts, pieces.join("; "), if off.is_empty() { String::new() } else { format!(", cover over {}", off.join(", ")) }, fit.sure * 100.0, part_scores(&fit.scored, &fit.pieces)));
        let len_ms = (sound.len() * 1000 / RATE) as u32;
        fit.holds().then(|| Picture { id: id.to_owned(), pieces: fit.pieces, off: fit.off, unsure: fit.unsure, sure: (fit.sure * 100.0).round() as u8, len_ms, own: false })
    };
    let (picture, tried_all) = pick_among(&found, &from, &crate::youtube::refused, &mut sound_of, &mut fit, say);
    // (With a candidate unanswered for, none of these lining up is no "none": asked
    // again once a check is left for it, when that is what's missing.)
    if picture.is_none() && tried_all && !complete && crate::youtube::checks_left_for(spend) == 0 {
        return Found::Checks;
    }
    let sure = tried_all && complete;
    // (Not noted when a video could not be tried: it may line up another day.)
    if picture.is_some() || sure {
        let _ = crate::config::save(&note, note_of(&from, picture.as_ref()));
    }
    tried(picture, sure)
}

/// One decoded picture: when it belongs in the song (ms), its size and RGBA pixels.
type Frame = (u32, [usize; 2], Vec<u8>);

/// The heights a video is fetched at: the first at least as tall as it is shown.
/// (Above 1440 lines the pictures are more than a PC moves comfortably 30 times a
/// second, and no window needs them.)
const TIERS: [u32; 5] = [360, 480, 720, 1080, 1440];

/// The height to fetch for a picture shown `px` pixels tall (a tenth smaller than
/// shown still looks sharp).
fn tier_for(px: u32) -> u32 {
    TIERS.into_iter().find(|t| *t as f32 >= px as f32 * 0.9).unwrap_or(TIERS[TIERS.len() - 1])
}

/// How tall the last video was drawn as it ended, in pixels (kept in
/// `config::video_px`): the next is fetched that sharp, so someone who watches full
/// screen gets it with one request a song instead of a second once the picture grows.
/// It follows the size both ways: back from full screen, the next is fetched smaller
/// (a full-size copy costs ffmpeg memory and time to unpack, even drawn small).
static WATCHED: AtomicU32 = AtomicU32::new(u32::MAX);

fn watched() -> u32 {
    match WATCHED.load(Ordering::Relaxed) {
        u32::MAX => {
            let px = crate::config::load().video_px;
            WATCHED.store(px, Ordering::Relaxed);
            px
        }
        px => px,
    }
}

/// How long the drawn size must hold before a sharper copy is asked for: a resize or
/// the move to full screen passes through sizes on the way, each not worth a request.
const SETTLE: Duration = Duration::from_millis(1500);

/// How long a decoder is taken to need for its first picture until one has said (ms):
/// ffmpeg starting, finding its place, and unpacking from the picture before it.
const STARTUP_MS: u32 = 600;

/// How far behind the sound (ms) the first picture after a start may be: a frame or so.
const IN_STEP_MS: u32 = 120;

/// Whether a picture due `late_ms` behind the sound is shown as the first after a
/// decoder's start, pictures having been due for `waited`: only one in step, unless the
/// decoder hasn't caught up in two seconds (a PC too slow for this video), which then
/// shows what it has rather than nothing.
fn in_step(late_ms: u32, waited: Duration) -> bool {
    late_ms <= IN_STEP_MS || waited >= Duration::from_secs(2)
}

/// Where a decoder starting now starts, in ms into the video: where the picture is
/// wanted (`wanted_ms`), or with the sound playing (`heard_ms`, where it is now), as
/// far ahead of the sound as decoders take to give their first picture, so its first
/// picture comes as the sound gets there.
fn start_at(wanted_ms: u32, heard_ms: Option<u32>, startup_ms: u32) -> u32 {
    match heard_ms {
        Some(heard) => wanted_ms.max(heard) + startup_ms.clamp(100, 1500) + 60,
        None => wanted_ms,
    }
}

struct Shared {
    /// Pictures decoded ahead of the sound, oldest first.
    frames: Mutex<VecDeque<Frame>>,
    /// Where the decoder should (re)start from, when `restart` is set.
    from_ms: AtomicU32,
    restart: AtomicBool,
    /// Where the sound is, as last told by the screen, and when; whether it was moving
    /// (playing) then.
    now_ms: AtomicU32,
    told: Mutex<Instant>,
    moving: AtomicBool,
    /// How long decoders take from their start to their first picture (ms), lately: a
    /// decoder started while the sound plays starts that far ahead of it (`start_at`).
    startup_ms: AtomicU32,
    /// The first picture after a (re)start is shown only once one is in step with the
    /// sound (`in_step`): whether one has been, and since when pictures have been due.
    synced: AtomicBool,
    due_since: Mutex<Option<Instant>>,
    /// When the first picture was put on screen (it fades in over the still).
    first_seen: Mutex<Option<Instant>>,
    /// How far the decoder has got.
    decoded_ms: AtomicU32,
    /// When the picture last put on screen belongs (or where the listener jumped to).
    shown_ms: AtomicU32,
    /// How tall the picture is drawn, in pixels: the most it has been, since a
    /// picture fetched sharper stays sharper.
    want_px: AtomicU32,
    /// How tall the picture was last drawn (unlike `want_px`, it can shrink).
    drawn_px: AtomicU32,
    /// When `want_px` last grew.
    grew: Mutex<Instant>,
    /// A sharper copy was fetched for this song: one is the most a song asks for.
    upgraded: AtomicBool,
    /// A picture was put on screen (so how big it was drawn says how it's watched).
    seen: AtomicBool,
    /// A sharper copy being fetched, once the picture is drawn larger than the one
    /// playing was fetched for; and the tallest the video comes in, once known.
    better: Mutex<Option<Fetch>>,
    upgrading: AtomicBool,
    ceiling: AtomicU32,
    stop: AtomicBool,
    failed: AtomicBool,
    /// Where it stopped, once it has `failed` (see `Stage`): the first reason.
    why: Mutex<Option<Stage>>,
}

impl Shared {
    fn new(pos_ms: u32, px: f32) -> Arc<Self> {
        Arc::new(Shared {
            frames: Mutex::new(VecDeque::new()),
            from_ms: AtomicU32::new(pos_ms),
            restart: AtomicBool::new(false),
            now_ms: AtomicU32::new(pos_ms),
            told: Mutex::new(Instant::now()),
            moving: AtomicBool::new(false),
            startup_ms: AtomicU32::new(STARTUP_MS),
            synced: AtomicBool::new(false),
            due_since: Mutex::new(None),
            first_seen: Mutex::new(None),
            decoded_ms: AtomicU32::new(pos_ms),
            shown_ms: AtomicU32::new(pos_ms),
            want_px: AtomicU32::new(px as u32),
            drawn_px: AtomicU32::new(px as u32),
            grew: Mutex::new(Instant::now()),
            upgraded: AtomicBool::new(false),
            seen: AtomicBool::new(false),
            better: Mutex::new(None),
            upgrading: AtomicBool::new(false),
            ceiling: AtomicU32::new(u32::MAX),
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            why: Mutex::new(None),
        })
    }
}

/// A music video being decoded. Dropping it stops everything.
pub struct Video {
    shared: Arc<Shared>,
}

impl Drop for Video {
    fn drop(&mut self) {
        let s = &self.shared;
        s.stop.store(true, Ordering::Relaxed);
        // How big this one was watched is how the next is fetched; kept for next time
        // too when that changes the copy asked for.
        if s.seen.load(Ordering::Relaxed) && !s.failed.load(Ordering::Relaxed) {
            let px = s.drawn_px.load(Ordering::Relaxed);
            if tier_for(px) != tier_for(watched()) {
                crate::config::update(|c| c.video_px = px);
            }
            WATCHED.store(px, Ordering::Relaxed);
        }
    }
}

impl Video {
    /// Starts fetching and decoding the video `id` from `pos_ms` into the song, for a
    /// picture drawn `px` pixels tall.
    pub fn open(id: &str, pos_ms: u32, px: f32, wake: impl Fn() + Send + 'static) -> Self {
        let shared = Shared::new(pos_ms, px);
        let mut open = OPEN.lock().unwrap();
        open.retain(|(_, s)| s.strong_count() > 0);
        open.push((id.to_owned(), Arc::downgrade(&shared)));
        drop(open);
        let (job, id) = (shared.clone(), id.to_owned());
        crate::pool::spawn(move || {
            if work(&job, &id, &wake).is_none() && !job.stop.load(Ordering::Relaxed) {
                job.failed.store(true, Ordering::Relaxed);
                crate::trace("video: could not be shown");
                wake();
            }
        });
        Self { shared }
    }

    /// The video `id` of the song `uri`, from `pos_ms`: the one opened ahead for it
    /// (see `starting`), its first pictures likely here already, or else a new one.
    pub fn take_or_open(uri: &str, id: &str, pos_ms: u32, px: f32, wake: impl Fn() + Send + 'static) -> Self {
        let ready = READY.lock().unwrap().take_if(|r| r.uri == uri && r.id == id);
        match ready {
            Some(r) => {
                crate::trace(&format!("video: {id} was on its way already"));
                r.video
            }
            None => Self::open(id, pos_ms, px, wake),
        }
    }

    /// For a test (`playvideo` in e2e-in.txt, see src/e2e.rs): a video file of this
    /// PC's, `w`×`h` at `fps`, shown as a music video fetched whole is, by the same
    /// decoder (`play`), from its start. A copy is played (the file a video plays from
    /// goes with it); nothing is fetched, a sharper copy neither.
    #[cfg(feature = "e2e")]
    pub fn e2e_file(file: &std::path::Path, w: f32, h: f32, fps: f32, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        static COPIES: AtomicU32 = AtomicU32::new(0);
        std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
        let copy = folder().join(format!("e2e-{}.video", COPIES.fetch_add(1, Ordering::Relaxed)));
        std::fs::copy(file, &copy).map_err(|e| format!("{}: {e}", file.display()))?;
        let whole = Fetch { file: Temp(copy), tier: h as u32, w, h, fps, done: Arc::new(AtomicBool::new(true)), ok: Arc::new(AtomicBool::new(true)), cancel: Arc::new(AtomicBool::new(false)) };
        let shared = Shared::new(0, h);
        shared.ceiling.store(0, Ordering::Relaxed); // (no sharper copy to fetch)
        let job = shared.clone();
        crate::pool::spawn(move || {
            if play(&job, "e2e", whole, &wake).is_none() && !job.stop.load(Ordering::Relaxed) {
                job.failed.store(true, Ordering::Relaxed);
                wake();
            }
        });
        Ok(Self { shared })
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// Where a video that `failed` stopped, when that is known.
    pub fn stage(&self) -> Option<Stage> {
        (*self.shared.why.lock().unwrap()).filter(|_| self.failed())
    }

    /// How far the picture has faded in over the still (0 to 1): a quarter of a second
    /// from its first picture on.
    pub fn shown(&self) -> f32 {
        self.shared.first_seen.lock().unwrap().map_or(0.0, |at| (at.elapsed().as_secs_f32() / 0.25).min(1.0))
    }

    /// Notes the picture is drawn `px` pixels tall (on the page or full screen): drawn
    /// larger than it was fetched for, a sharper copy is fetched and swapped in.
    pub fn want(&self, px: f32) {
        self.shared.drawn_px.store(px as u32, Ordering::Relaxed);
        if self.shared.want_px.fetch_max(px as u32, Ordering::Relaxed) < px as u32 {
            *self.shared.grew.lock().unwrap() = Instant::now();
        }
    }

    /// Whether the picture has fallen behind the sound (just after a jump, or a jump
    /// ahead of what has arrived): the still stands in, not a picture stuck in place.
    pub fn behind(&self, pos_ms: u32) -> bool {
        let shown = self.shared.shown_ms.load(Ordering::Relaxed);
        pos_ms > shown + 700 || shown > pos_ms + 1500
    }

    /// The picture that belongs on screen now that the sound is at `pos_ms`, if a new
    /// one is due: its size and pixels. Also notices when the listener has jumped
    /// elsewhere in the song and sends the decoder after them.
    pub fn frame(&self, pos_ms: u32) -> Option<([usize; 2], Vec<u8>)> {
        let s = &self.shared;
        let last = s.now_ms.swap(pos_ms, Ordering::Relaxed);
        let jumped = last.abs_diff(pos_ms) > 1000;
        s.moving.store(pos_ms > last && !jumped, Ordering::Relaxed);
        *s.told.lock().unwrap() = Instant::now();
        let mut frames = s.frames.lock().unwrap();
        let ahead = frames.front().is_some_and(|(at, ..)| *at > pos_ms + 1500);
        let behind = s.decoded_ms.load(Ordering::Relaxed) + 3000 < pos_ms;
        // (A jump always sends the decoder there: past the end of the video it has
        // stopped, and only a jump brings it back.)
        if (ahead || behind || jumped) && !s.restart.load(Ordering::Relaxed) {
            frames.clear();
            s.synced.store(false, Ordering::Relaxed);
            *s.due_since.lock().unwrap() = None;
            s.from_ms.store(pos_ms, Ordering::Relaxed);
            s.decoded_ms.store(pos_ms, Ordering::Relaxed);
            // A jump gives the decoder a moment before the still stands in; a decoder
            // sent on because it fell behind (waiting for a part on its way) doesn't.
            if jumped {
                s.shown_ms.store(pos_ms, Ordering::Relaxed);
            }
            s.restart.store(true, Ordering::Relaxed);
            return None;
        }
        let mut due = None;
        while frames.front().is_some_and(|(at, ..)| *at <= pos_ms) {
            due = frames.pop_front();
        }
        // The first picture after a start waits until one is in step with the sound: a
        // decoder started behind it catches up (a dozen times faster than playing), and
        // the pictures it passes on the way were the picture racing to catch up.
        if !s.synced.load(Ordering::Relaxed) {
            let (at, ..) = due.as_ref()?;
            let since = *s.due_since.lock().unwrap().get_or_insert_with(Instant::now);
            if !in_step(pos_ms - at, since.elapsed()) {
                return None;
            }
            s.synced.store(true, Ordering::Relaxed);
        }
        due.map(|(at, size, pixels)| {
            s.shown_ms.store(at, Ordering::Relaxed);
            if !s.seen.swap(true, Ordering::Relaxed) {
                *s.first_seen.lock().unwrap() = Some(Instant::now());
                crate::trace(&format!("video: first picture on screen, {at} ms into the video with the sound at {pos_ms}"));
            }
            (size, pixels)
        })
    }
}

/// Where videos are kept while they are being watched.
fn folder() -> std::path::PathBuf {
    crate::config::dir().join("video")
}

/// Deletes the file when the video is done with, however that happens.
struct Temp(std::path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A video's picture arriving in a file at one height, in the background. Dropped,
/// the fetch stops and the file goes.
struct Fetch {
    file: Temp,
    tier: u32,
    /// Its size and frames a second, as YouTube gave them.
    w: f32,
    h: f32,
    fps: f32,
    done: Arc<AtomicBool>,
    ok: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Fetch {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Fetch {
    fn done(&self) -> bool {
        self.done.load(Ordering::Relaxed)
    }

    fn ok(&self) -> bool {
        self.done() && self.ok.load(Ordering::Relaxed)
    }

    fn bytes(&self) -> u64 {
        std::fs::metadata(&self.file.0).map(|m| m.len()).unwrap_or(0)
    }
}

/// What there is to tell the listener of music videos gone for good (see `note_gone`),
/// by the video: each said once, while the song that shows it plays (see
/// `notices_for`), with when it was noted. The last few at most wait, for an hour at
/// most (see `still_told`): the song may never play.
static NOTICES: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

/// How long a note of a music video gone for good waits for its song to play.
const NOTE_WAITS: Duration = Duration::from_secs(3600);

/// Whether a note made `noted` still waits to be told `now` (see `NOTE_WAITS`).
fn still_told(noted: Instant, now: Instant) -> bool {
    now.saturating_duration_since(noted) < NOTE_WAITS
}

/// Whether to look again which video the song playing (`uri`) would show, for the
/// notes waiting (`waiting` of them): at once when the song or the notes changed since
/// the last look (`last`: the song, the notes, when), else once a second at most.
/// (Looking reads the song's notes from disk.)
pub fn look_for_notices(last: Option<&(String, usize, Instant)>, uri: &str, waiting: usize, now: Instant) -> bool {
    last.is_none_or(|(song, notes, at)| song != uri || *notes != waiting || now.saturating_duration_since(*at) >= Duration::from_secs(1))
}

/// Whether YouTube said the video `id` is gone for this computer (an age check,
/// private, taken down, blocked here: see `youtube::gone_for_good`), this session.
/// One answer for its picture and its sound (see `youtube::gone_now`): neither is
/// shown nor asked for again, and the song plays on as a song with no video does.
pub fn gone(id: &str) -> bool {
    crate::youtube::gone_now(id)
}

/// Notes the video `id` as gone for good (yt-dlp's `error` says why), and what to tell
/// the listener of it, once.
fn note_gone(id: &str, error: &str) {
    crate::youtube::mark_gone(id);
    crate::trace(&gone_line(id, error));
    tell_gone(id, &crate::youtube::reason(error));
}

/// The videos told of as gone for good this session (see `tell_gone`).
static TOLD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Tells the listener, once, that the music video `id` is gone for good (`why`, in
/// words): found so by its picture, or by its own sound the song started with (see
/// `player`), whichever came first.
pub(crate) fn tell_gone(id: &str, why: &str) {
    {
        let mut told = TOLD.lock().unwrap();
        if told.iter().any(|t| t == id) {
            return;
        }
        told.push(id.to_owned());
    }
    let mut notices = NOTICES.lock().unwrap();
    notices.push((id.to_owned(), format!("{}. The song plays on without its music video", why.trim_end_matches('.')), Instant::now()));
    let over = notices.len().saturating_sub(16);
    notices.drain(..over);
}

/// How many notes wait to be told (see `notices_for`); one waiting over an hour is
/// let go of.
pub fn notices_waiting() -> usize {
    let mut notices = NOTICES.lock().unwrap();
    let now = Instant::now();
    notices.retain(|(_, _, noted)| still_told(*noted, now));
    notices.len()
}

/// What there is to tell the listener now, the song playing being the one that would
/// show the video `showing`: of that video alone. A note of another (the next song's,
/// fetched ahead) waits until its song plays.
pub fn notices_for(showing: Option<&str>) -> Vec<String> {
    let Some(showing) = showing else { return Vec::new() };
    let mut notices = NOTICES.lock().unwrap();
    let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut *notices).into_iter().partition(|(id, ..)| id == showing);
    *notices = later;
    now.into_iter().map(|(_, words, _)| words).collect()
}

/// Where a music video that isn't shown stopped: asked of YouTube (`fetch`), arriving,
/// or decoded (`play`). Each is one line in the trace, and what the listener is told
/// once the video won't come by itself (see `Reopen::tells`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// This computer isn't online (see `net`).
    Offline,
    /// Not asked for: noobify holds back what it asks of YouTube (YouTube limits it,
    /// or it is near its own limit).
    Held,
    /// YouTube refused it for now ("Too Many Requests", a bot check).
    Refused,
    /// Gone for this computer for good (see `note_gone`, which tells of it).
    Gone,
    /// YouTube has it in no form noobify shows.
    NoFormats,
    /// yt-dlp ended with something else to say.
    Asking,
    /// Nothing of it came within `FIRST_WORD`.
    NoFirstBytes,
    /// It was arriving, and no more came for `FIRST_WORD`.
    Stalled,
    /// Its download ended badly, and what came gave no picture.
    Download,
    /// All of it is here, and the decoder made no picture of it.
    Decoder,
}

impl Stage {
    /// As the trace names it.
    fn name(self) -> &'static str {
        match self {
            Stage::Offline => "not online",
            Stage::Held => "held by our own limiter",
            Stage::Refused => "refused",
            Stage::Gone => "gone for this computer",
            Stage::NoFormats => "no formats",
            Stage::Asking => "yt-dlp ended with an error",
            Stage::NoFirstBytes => "no first bytes in 45 s",
            Stage::Stalled => "stalled",
            Stage::Download => "download ended badly",
            Stage::Decoder => "decoder broke",
        }
    }

    /// Whether opening it once more may show it (see `reopen`): not what would only
    /// ask YouTube for the same again.
    pub fn again(self) -> bool {
        !matches!(self, Stage::Gone | Stage::NoFormats | Stage::Decoder)
    }

    /// What the listener is told of it; nothing of one gone for good (told of already,
    /// with why) or of a computer not online (said elsewhere).
    pub fn words(self) -> Option<&'static str> {
        Some(match self {
            Stage::Offline | Stage::Gone => return None,
            Stage::Held => "noobify is holding back what it asks of YouTube for now, so music videos wait. The song plays on, and its video shows once that is over.",
            Stage::Refused => "YouTube wouldn't send this song's music video just now. The song plays on without it.",
            Stage::NoFormats => "YouTube has no picture of this song's music video that noobify can show. The song plays on without it.",
            Stage::Asking => "This song's music video couldn't be fetched just now. The song plays on without it.",
            Stage::NoFirstBytes => "This song's music video took too long to start arriving. The song plays on without it.",
            Stage::Stalled => "This song's music video stopped arriving. The song plays on without it.",
            Stage::Download => "This song's music video didn't arrive whole. The song plays on without it.",
            Stage::Decoder => "This song's music video arrived, but couldn't be shown on this computer. The song plays on without it.",
        })
    }
}

/// Notes where the video `id` stopped (the first reason stays), in one line of the
/// trace: the stage, and the last of what yt-dlp or the decoder `said`, with no address
/// beyond its site and nothing of where this PC keeps things (see `youtube::plain`).
/// The last one that isn't noobify's own holding back is kept on this PC too, beside
/// the last song's (`last-video-failure.txt`).
fn stopped_at(s: &Shared, id: &str, stage: Stage, said: &str) {
    {
        let mut why = s.why.lock().unwrap();
        if why.is_some() {
            return;
        }
        *why = Some(stage);
    }
    let line = stage_line(id, stage, said);
    crate::trace(&line);
    if !matches!(stage, Stage::Offline | Stage::Held | Stage::Gone) {
        let _ = crate::config::save(crate::config::dir().join("last-video-failure.txt"), &line);
    }
}

/// The trace's line of a video noted as gone (see `note_gone`): yt-dlp's words as
/// `youtube::plain` keeps them, so no address's signature and no home folder is in it.
fn gone_line(id: &str, error: &str) -> String {
    format!("video: {id} is gone for this computer ({}); the song plays on without it", crate::youtube::plain(error.trim()))
}

/// The trace's line of a video that stopped at `stage` (see `stopped_at`).
fn stage_line(id: &str, stage: Stage, said: &str) -> String {
    let mut last: Vec<String> = said.lines().rev().map(str::trim).filter(|l| !l.is_empty()).take(2).map(crate::youtube::plain).collect();
    last.reverse();
    format!("video: {id} not shown: {}{}{}", stage.name(), if last.is_empty() { "" } else { ": " }, last.join(" | "))
}

/// What the listener is told when a song's music video isn't looked for because no
/// check is left for it (see `Found::Checks`): noobify's own limit, which stays.
pub const CHECKS_WORDS: &str = "noobify has asked YouTube about as many videos as it lets itself for now, so this song's music video waits. The song plays on, and its video is looked for once it may.";

/// Whether the listener is told now (see `CHECKS_WORDS`) that a music video waits for
/// a check: now and then at most (see `STAGE_SAID_EVERY`).
pub fn checks_said_now() -> bool {
    static SAID: Mutex<Vec<(Stage, Instant)>> = Mutex::new(Vec::new());
    stage_said(&mut SAID.lock().unwrap(), Stage::Held, Instant::now())
}

/// How often the listener is told of music videos that stopped at one stage: a reason
/// that holds for every video (a hold, a line too slow) is said now and then, not at
/// every song.
const STAGE_SAID_EVERY: Duration = Duration::from_secs(1800);

/// Whether a video stopped at `stage` is told of at `now`, given when each was last
/// told (`said`, which is brought up to date): see `STAGE_SAID_EVERY`.
fn stage_said(said: &mut Vec<(Stage, Instant)>, stage: Stage, now: Instant) -> bool {
    match said.iter_mut().find(|(of, _)| *of == stage) {
        Some((_, at)) if now.saturating_duration_since(*at) < STAGE_SAID_EVERY => false,
        Some((_, at)) => {
            *at = now;
            true
        }
        None => {
            said.push((stage, now));
            true
        }
    }
}

/// Tells the listener, while its song plays (see `notices_for`), that the music video
/// `id` stopped at `stage`: once a video and stage, and each stage now and then at most
/// (see `stage_said`). Asked every time the page is drawn.
pub fn tell_stage(id: &str, stage: Stage) {
    static TOLD_OF: Mutex<Vec<(String, Stage)>> = Mutex::new(Vec::new());
    static SAID: Mutex<Vec<(Stage, Instant)>> = Mutex::new(Vec::new());
    let Some(words) = stage.words() else { return };
    {
        let mut told = TOLD_OF.lock().unwrap();
        if told.iter().any(|(of, at)| of == id && *at == stage) {
            return;
        }
        told.push((id.to_owned(), stage));
        let over = told.len().saturating_sub(64);
        told.drain(..over);
    }
    if !stage_said(&mut SAID.lock().unwrap(), stage, Instant::now()) {
        return;
    }
    let mut notices = NOTICES.lock().unwrap();
    notices.push((id.to_owned(), words.to_owned(), Instant::now()));
    let over = notices.len().saturating_sub(16);
    notices.drain(..over);
}

/// Where a fetch that gave nothing stopped, from what yt-dlp `said` on its error output
/// and whether it was given up on for saying nothing in time (`silent`). (One gone for
/// good is told from the rest before: see `gone_error`.)
fn fetch_stage(said: &str, silent: bool) -> Stage {
    let lines: Vec<&str> = said.lines().filter(|l| l.contains("ERROR")).collect();
    let low = said.to_lowercase();
    if lines.iter().any(|l| crate::youtube::refusal_of(l).is_some()) {
        Stage::Refused
    } else if low.contains("requested format is not available") || low.contains("no video formats found") {
        Stage::NoFormats
    } else if !crate::net::up() {
        Stage::Offline
    } else if silent {
        Stage::NoFirstBytes
    } else {
        Stage::Asking
    }
}

/// yt-dlp's last error in `said` (what it printed to its error output), when it says
/// the video is gone for good.
fn gone_error(said: &str) -> Option<&str> {
    said.lines().rev().find(|l| l.contains("ERROR")).map(str::trim_end).filter(|error| crate::youtube::gone_for_good(error))
}

/// How much of what yt-dlp says on its error output is kept while a video comes: its
/// last words, where an error is.
const ERRORS_KEPT: usize = 16 * 1024;

/// In tests, the command run in place of yt-dlp to fetch a picture, `{out}` standing
/// for the file it is to write.
#[cfg(test)]
static FAKE_FETCH: Mutex<Option<String>> = Mutex::new(None);

/// How long yt-dlp may take to say what it is sending before the video is given up
/// on: it usually says within two or three seconds, and a slow line takes ten.
const FIRST_WORD: Duration = Duration::from_secs(45);

/// In tests, how long stands in for `FIRST_WORD`.
#[cfg(test)]
static FIRST_WORD_HERE: Mutex<Option<Duration>> = Mutex::new(None);

/// `FIRST_WORD` (a test's own: see `FIRST_WORD_HERE`).
fn first_word() -> Duration {
    #[cfg(test)]
    if let Some(short) = *FIRST_WORD_HERE.lock().unwrap() {
        return short;
    }
    FIRST_WORD
}

/// In tests, the command run in place of ffmpeg to decode a picture (see `play`).
#[cfg(test)]
static FAKE_DECODER: Mutex<Option<String>> = Mutex::new(None);

/// How much of what the decoder says on its error output is kept: its last words.
const DECODER_SAID_KEPT: usize = 4 * 1024;

/// Starts fetching the picture of `id` at up to `tier` lines, H.264 when there is one
/// (every PC decodes it cheaply; above 1080 lines YouTube has VP9). Back once YouTube
/// has said what it is sending, while it arrives. Else where it stopped and what
/// yt-dlp said (see `Stage`); neither for one the listener left meanwhile.
fn fetch(s: &Arc<Shared>, id: &str, tier: u32) -> Result<Fetch, Option<(Stage, String)>> {
    let pass = match crate::limits::YOUTUBE.gate() {
        Ok(pass) => pass,
        Err(held) => return Err(Some((if held.offline { Stage::Offline } else { Stage::Held }, String::new()))),
    };
    crate::youtube::asked("video");
    use std::io::BufRead;
    static FETCHES: AtomicU32 = AtomicU32::new(0);
    let path = folder().join(format!("{id}-{tier}-{}.video", FETCHES.fetch_add(1, Ordering::Relaxed)));
    let vp9 = if tier > 1080 { format!("bv*[height<={tier}][height>1080][vcodec^=vp9]/") } else { String::new() };
    let format = format!("{vp9}bv*[height<={tier}][vcodec^=avc1]/bv*[height<={tier}][vcodec!^=av01]/b[height<={tier}]");
    // In order from the start (yt-dlp fetches it in fast pieces, where reading
    // YouTube's stream directly is held to playing speed and seeks slowly), and left
    // as it comes (no fixing up afterwards, which would rewrite it while it is read).
    let mut cmd = crate::youtube::yt_dlp(&pass);
    cmd.args(["--no-js-runtimes", "--no-warnings", "--no-playlist", "--no-part", "--force-overwrites", "--no-simulate", "--fixup", "never"])
        .args(["-f", &format, "--print", "%(width)s %(height)s %(fps)s", "-o"])
        .arg(&path)
        .arg("--")
        .arg(format!("https://www.youtube.com/watch?v={id}"));
    // (A test's own yt-dlp, `{out}` the file it writes: see `FAKE_FETCH`.)
    #[cfg(test)]
    if let Some(fake) = FAKE_FETCH.lock().unwrap().clone() {
        cmd = crate::procs::quiet_cmd(&fake.replace("{out}", &path.to_string_lossy()));
    }
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| Some((Stage::Asking, format!("yt-dlp couldn't be started: {e}"))))?;
    // What it says of itself is read all along, on a thread of its own, its last
    // `ERRORS_KEPT` bytes kept: unread, a pipe that fills (warnings, or an ffmpeg it
    // starts writing its progress there) holds it up for good. Read once nothing came,
    // to tell a video gone for good.
    let errors = Arc::new(Mutex::new(Vec::new()));
    let (errors_over, errors_read) = std::sync::mpsc::channel::<()>();
    if let Some(mut err) = child.stderr.take() {
        let kept = errors.clone();
        crate::pool::spawn(move || {
            let mut chunk = [0u8; 8192];
            while let Ok(n) = err.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                let mut kept = kept.lock().unwrap();
                kept.extend_from_slice(&chunk[..n]);
                let over = kept.len().saturating_sub(ERRORS_KEPT);
                kept.drain(..over);
            }
            let _ = errors_over.send(());
        });
    }
    // What yt-dlp sends first is read on a thread of its own: a yt-dlp that never
    // answers (a stalled connection, a question YouTube never replies to) would
    // otherwise hold this here for ever, deaf to the song being left. It is given up
    // on after `FIRST_WORD`, or as soon as the video is stopped.
    let (said, heard) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        crate::pool::spawn(move || {
            let mut first = String::new();
            let read = std::io::BufReader::new(out).read_line(&mut first);
            let _ = said.send(read.ok().filter(|n| *n > 0).map(|_| first));
        });
    }
    let begun = Instant::now();
    let mut silent = false;
    let first = loop {
        if s.stop.load(Ordering::Relaxed) {
            break None;
        }
        if begun.elapsed() > first_word() {
            silent = true;
            break None;
        }
        match heard.recv_timeout(Duration::from_millis(50)) {
            Ok(first) => break first,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break None,
        }
    };
    let first = first.unwrap_or_default();
    let mut facts = first.split_whitespace().map(|n| n.parse::<f32>().unwrap_or(0.0));
    let (w, h, fps) = (facts.next().unwrap_or(0.0), facts.next().unwrap_or(0.0), facts.next().unwrap_or(0.0));
    if w < 16.0 || h < 16.0 || s.stop.load(Ordering::Relaxed) {
        // (Killed with what it started: yt-dlp is a launcher whose real process
        // stays behind a plain kill, and so would the reader thread's pipe.)
        crate::procs::kill(&mut child);
        let _ = child.wait();
        let _ = std::fs::remove_file(&path);
        // Gone for good (an age check, say): noted, so it is neither asked for again
        // nor shown. (Its last words waited for a moment only: anything it started may
        // hold the pipe open.)
        if s.stop.load(Ordering::Relaxed) {
            return Err(None);
        }
        let _ = errors_read.recv_timeout(Duration::from_secs(2));
        let said = String::from_utf8_lossy(&errors.lock().unwrap()).into_owned();
        if let Some(error) = gone_error(&said) {
            note_gone(id, error);
            return Err(Some((Stage::Gone, said)));
        }
        return Err(Some((fetch_stage(&said, silent), said)));
    }
    let (done, ok, cancel) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (d, o, c, job, file) = (done.clone(), ok.clone(), cancel.clone(), s.clone(), path.clone());
    crate::pool::spawn(move || {
        let good = loop {
            // (Stopped too once YouTube starts limiting noobify: a picture is an extra,
            // and nothing at all is asked of YouTube then, not even what was under way.)
            if c.load(Ordering::Relaxed) || job.stop.load(Ordering::Relaxed) || crate::youtube::refused() {
                crate::procs::kill(&mut child);
                let _ = child.wait();
                let _ = std::fs::remove_file(&file);
                break false;
            }
            match child.try_wait() {
                Ok(Some(status)) => break status.success(),
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break false,
            }
        };
        o.store(good, Ordering::Relaxed);
        d.store(true, Ordering::Relaxed);
    });
    crate::trace(&format!("video: fetching {w}x{h} ({tier} asked)"));
    Ok(Fetch { file: Temp(path), tier, w, h, fps, done, ok, cancel })
}

/// Fetches a sharper copy in the background when the picture is drawn larger than the
/// one playing was fetched for: once that has arrived whole, once the new size has
/// held, and once a song at most (later growth is scaled up from it). Never twice for
/// what the video doesn't come in, nor while YouTube is refusing.
fn maybe_upgrade(s: &Arc<Shared>, id: &str, now: &Fetch) {
    let tier = tier_for(s.want_px.load(Ordering::Relaxed));
    let has_more = now.h >= now.tier as f32 * 0.9 && s.ceiling.load(Ordering::Relaxed) as f32 > now.h;
    let settled = s.grew.lock().unwrap().elapsed() >= SETTLE;
    if tier <= now.tier || !has_more || !settled || s.upgraded.load(Ordering::Relaxed) || !now.ok() || crate::youtube::refused() || s.better.lock().unwrap().is_some() || s.upgrading.swap(true, Ordering::Relaxed) {
        return;
    }
    s.upgraded.store(true, Ordering::Relaxed);
    let (job, id, (cur_tier, cur_h)) = (s.clone(), id.to_owned(), (now.tier, now.h));
    crate::pool::spawn(move || {
        match fetch(&job, &id, tier) {
            Ok(f) if f.h > cur_h => *job.better.lock().unwrap() = Some(f),
            // The video comes no sharper: not asked again. (Nor is a sharper copy
            // that didn't come why the video isn't shown: the one playing is.)
            Ok(f) => job.ceiling.store(f.h as u32, Ordering::Relaxed),
            Err(_) => job.ceiling.store(cur_tier, Ordering::Relaxed),
        }
        job.upgrading.store(false, Ordering::Relaxed);
    });
}

/// Fetches the video, and from the moment its first part is here keeps a decoder
/// running wherever the listener is: reading the file as it grows, so the picture
/// shows within a second or two rather than once all of it has arrived.
fn work(s: &Arc<Shared>, id: &str, wake: &dyn Fn()) -> Option<()> {
    // Anything left behind by an earlier run goes first. (Each video's own file goes
    // with it: two can be here at once, the one showing and the next song's.)
    static TIDIED: std::sync::Once = std::sync::Once::new();
    TIDIED.call_once(|| drop(std::fs::remove_dir_all(folder())));
    // (Nor for a video YouTube said is gone for this computer: see `note_gone`.)
    if gone(id) {
        stopped_at(s, id, Stage::Gone, "");
        return None;
    }
    if crate::youtube::refused() {
        stopped_at(s, id, Stage::Held, "");
        return None;
    }
    std::fs::create_dir_all(folder()).ok()?;
    // As sharp as it's drawn, or as the last one was drawn when that's sharper (the
    // first frames here are drawn before the page has settled on a size).
    let now = match fetch(s, id, tier_for(s.want_px.load(Ordering::Relaxed).max(watched()))) {
        Ok(now) => now,
        Err(stopped) => {
            if let Some((stage, said)) = stopped {
                stopped_at(s, id, stage, &said);
            }
            return None;
        }
    };
    if now.h < now.tier as f32 * 0.9 {
        s.ceiling.store(now.h as u32, Ordering::Relaxed);
    }
    play(s, id, now, wake)
}

/// How much of a video file arriving is read at a time: the start of it says what is in
/// it, and a decoder that found nothing in what had come waits for this much more.
const FILE_PART: u64 = 64 * 1024;

/// Waits until `need` bytes of a file arriving are here (`bytes`), it has all come
/// (`done`), or the video is `stopped`: true then. False once `most` has gone by with
/// none of these: nothing is coming (a download stalled), and it is given up on rather
/// than waited for all song.
fn part_here(stopped: &dyn Fn() -> bool, done: &dyn Fn() -> bool, bytes: &dyn Fn() -> u64, need: u64, most: Duration) -> bool {
    let begun = Instant::now();
    while !stopped() && !done() && bytes() < need {
        if begun.elapsed() > most {
            return false;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    true
}

/// What a decoder that ended (`frames` pictures read) leaves of the picture, as the
/// failures in a row it makes (`failures` before it); `None`: given up on. A file still
/// arriving that gave nothing yet (a slow line, read up to what had come) is no
/// failure: it is read again as more comes. Nor is one all here and whole (the song
/// opened past the video's end). Only a file whose download ended badly counts, and
/// three in a row and it will not work.
fn after_read(frames: u32, done: bool, ok: bool, failures: u32) -> Option<u32> {
    if frames > 0 {
        return Some(0);
    }
    if !(done && !ok) {
        return Some(failures);
    }
    (failures < 2).then_some(failures + 1)
}

/// Whether a decoder that ended by itself (not cut here) broke on the video: all of it
/// here and whole (`done`, `ok`), no picture read (`frames`), and it ended saying it
/// failed. One that ended well with nothing was asked for past the video's end.
fn decoder_broke(frames: u32, done: bool, ok: bool, ended_well: bool) -> bool {
    frames == 0 && done && ok && !ended_well
}

/// How long after a music video fails it is opened once more (see `reopen`).
pub const REOPEN_AFTER: Duration = Duration::from_secs(5);

/// Whether a music video that failed (seen failed `failed_for` ago) is opened once more
/// for the song playing: a while after, once a song at most (`reopened`: it was), and
/// never while YouTube is refusing this computer (`refused`), when nothing is asked of
/// it at all.
pub fn reopen(failed_for: Duration, reopened: bool, refused: bool) -> bool {
    !reopened && !refused && failed_for >= REOPEN_AFTER
}

/// The page's note of the music video on screen (see `reopen`): which song and video
/// it is for, since when it has been seen failed, and whether it was opened once more.
#[derive(Default)]
pub struct Reopen {
    of: String,
    seen: Option<Instant>,
    done: bool,
}

impl Reopen {
    /// Whether the video `of` ("uri id": a song and its video), seen `failed` or not at
    /// `at`, is opened once more now; else, while it may still be, how long until then.
    pub fn due(&mut self, of: &str, failed: bool, at: Instant, refused: bool) -> (bool, Option<Duration>) {
        if self.of != of {
            *self = Reopen { of: of.to_owned(), ..Default::default() };
        }
        if !failed {
            self.seen = None;
            return (false, None);
        }
        let since = *self.seen.get_or_insert(at);
        let failed_for = at.saturating_duration_since(since);
        if reopen(failed_for, self.done, refused) {
            (self.seen, self.done) = (None, true);
            return (true, None);
        }
        if self.done {
            return (false, None);
        }
        // (While YouTube refuses, looked at again only now and then: the page needn't
        // be drawn for it any sooner.)
        (false, Some(if refused { REFUSED_LOOK } else { REOPEN_AFTER.saturating_sub(failed_for) }))
    }

    /// Whether the listener is told now of the video on screen having failed at
    /// `stage` (see `tell_stage`): at once of one held back or not worth opening again;
    /// of the rest once it was opened once more and failed again, not while that one
    /// more try is still to come.
    pub fn tells(&self, stage: Stage) -> bool {
        stage == Stage::Held || !stage.again() || self.done
    }
}

/// How often a video waiting to be opened once more is looked at while YouTube
/// refuses this computer (see `Reopen::due`).
const REFUSED_LOOK: Duration = Duration::from_secs(30);

/// Keeps a decoder running wherever the listener is, on the picture `now` brings
/// (swapped for a sharper copy when one comes).
fn play(s: &Arc<Shared>, id: &str, mut now: Fetch, wake: &dyn Fn()) -> Option<()> {
    let stopped = || s.stop.load(Ordering::Relaxed);
    let (mut failures, mut shown_any, mut broken) = (0, false, 0);
    // A download that ended badly: stopped by noobify itself when YouTube began
    // limiting it (see `fetch`), or by something else.
    let ended_badly = || if crate::youtube::refused() { Stage::Held } else { Stage::Download };
    // How much of the file is read for: its first part, then more after a read that
    // found nothing in what had come.
    let mut need = FILE_PART;
    while !stopped() {
        // A first part to read: the start of the file says what is in it. (Nothing
        // more coming for as long as yt-dlp may take to answer at all: given up on.)
        if !part_here(&stopped, &|| now.done(), &|| now.bytes(), need, first_word()) {
            stopped_at(s, id, if now.bytes() == 0 { Stage::NoFirstBytes } else { Stage::Stalled }, "");
            return None;
        }
        if stopped() {
            break;
        }
        if now.done() && !now.ok() && !shown_any {
            stopped_at(s, id, ended_badly(), "");
            return None;
        }
        // Shown at the size it is drawn (fetched for that), and at full speed up to
        // 720 lines; above, 50 and 60 frames-a-second videos at half.
        let want = s.want_px.load(Ordering::Relaxed) as f32;
        let out_h = (now.h.min(want.max(360.0)) as usize) & !1;
        let out_w = ((now.w * out_h as f32 / now.h) as usize) & !1;
        let fps = if now.fps > 0.0 { now.fps } else { 25.0 };
        let fps = if fps > 40.0 && out_h > 720 { fps / 2.0 } else { fps };
        let size = [out_w, out_h];
        s.restart.store(false, Ordering::Relaxed);
        // With the sound playing, a little ahead of it (see `start_at`).
        let told = s.told.lock().unwrap().elapsed();
        let heard = (s.moving.load(Ordering::Relaxed) && told < Duration::from_millis(500)).then(|| s.now_ms.load(Ordering::Relaxed) + told.as_millis() as u32);
        let from = start_at(s.from_ms.load(Ordering::Relaxed), heard, s.startup_ms.load(Ordering::Relaxed));
        let begun = Instant::now();
        let growing = !now.done();
        crate::trace(&format!("video: decoding {}x{} at {out_w}x{out_h}, {fps} a second, from {from} ms{}", now.w, now.h, if growing { " as it arrives" } else { "" }));
        let mut ffmpeg = crate::youtube::tool("ffmpeg");
        // Two threads: still a dozen times faster than playing for 1080p, at 75 MB
        // where ffmpeg's one per core took 180 (each holds pictures of its own). The
        // graphics card was tried: less CPU, but never under 150 MB, so not used.
        ffmpeg.args(["-loglevel", "error", "-threads", "2"]);
        // A file still arriving: read on as it grows (given up after 3 seconds without
        // more), and found through by its pieces, as its index points past what's here.
        if growing {
            ffmpeg.args(["-fflags", "+ignidx", "-follow", "1", "-rw_timeout", "3000000"]);
        }
        ffmpeg.args(["-ss", &format!("{:.3}", from as f64 / 1000.0), "-i"]).arg(&now.file.0).args(["-an", "-vf", &format!("fps={fps},scale={out_w}:{out_h}"), "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        // (A test's own decoder: see `FAKE_DECODER`.)
        #[cfg(test)]
        if let Some(fake) = FAKE_DECODER.lock().unwrap().clone() {
            ffmpeg = crate::procs::quiet_cmd(&fake);
        }
        let mut child = match ffmpeg.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(child) => child,
            Err(e) => {
                stopped_at(s, id, Stage::Decoder, &format!("ffmpeg couldn't be started: {e}"));
                return None;
            }
        };
        let Some(mut pipe) = child.stdout.take() else { return None };
        // What it says of itself is read all along, its last words kept (unread, a
        // pipe that fills would hold it up): looked at only when it made no picture
        // of a video all here (see `broke` below).
        let (mut said_pipe, said) = (child.stderr.take(), Mutex::new(Vec::<u8>::new()));
        // What ends this decoder early: the song ending, a jump, a sharper copy here,
        // or the picture drawn larger than it decodes at.
        let swap = || s.better.lock().unwrap().as_ref().is_some_and(|b| b.ok());
        let grow = || s.want_px.load(Ordering::Relaxed) as f32 > out_h as f32 * 1.15 && (out_h as f32) < now.h - 1.0;
        let (child, over, cut, itself) = (Mutex::new(child), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false));
        let mut count = 0u32;
        crate::pool::scope(|scope| {
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    if stopped() || s.restart.load(Ordering::Relaxed) || swap() || grow() {
                        cut.store(true, Ordering::Relaxed);
                        let _ = child.lock().unwrap().kill();
                        break;
                    }
                    maybe_upgrade(s, id, &now);
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            scope.spawn(|| {
                let Some(err) = said_pipe.as_mut() else { return };
                let mut chunk = [0u8; 2048];
                while let Ok(n) = err.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut said = said.lock().unwrap();
                    said.extend_from_slice(&chunk[..n]);
                    let over = said.len().saturating_sub(DECODER_SAID_KEPT);
                    said.drain(..over);
                }
            });
            loop {
                let mut pixels = vec![0u8; out_w * out_h * 4];
                if pipe.read_exact(&mut pixels).is_err() {
                    break; // the video is over, or the stream broke, or it was cut
                }
                let at = from + (count as f32 * 1000.0 / fps) as u32;
                count += 1;
                if count == 1 {
                    // (Taken with the ones before: a start that waited for a part on its way
                    // says little about the next.)
                    let took = begun.elapsed().as_millis() as u32;
                    s.startup_ms.store((s.startup_ms.load(Ordering::Relaxed) + took) / 2, Ordering::Relaxed);
                }
                // A few pictures ahead of the sound is enough; wait for room.
                while !cut.load(Ordering::Relaxed) {
                    let mut frames = s.frames.lock().unwrap();
                    // A jump since (set with the pictures cleared, under this lock): the
                    // picture is from before it and is never shown.
                    if s.restart.load(Ordering::Relaxed) {
                        break;
                    }
                    if frames.len() < 5 {
                        frames.push_back((at, size, std::mem::take(&mut pixels)));
                        s.decoded_ms.store(at, Ordering::Relaxed);
                        break;
                    }
                    drop(frames);
                    std::thread::sleep(Duration::from_millis(4));
                }
                if count == 1 {
                    shown_any = true;
                    wake();
                }
                if cut.load(Ordering::Relaxed) {
                    break;
                }
            }
            // One that ended by itself is given a moment to say how (its pipe closes
            // just before it does); one cut here is stopped, and so are the readers.
            let begun = Instant::now();
            while !cut.load(Ordering::Relaxed) && begun.elapsed() < Duration::from_millis(500) && matches!(child.lock().unwrap().try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(5));
            }
            // (One still running after that was stopped here: how it ends says nothing.)
            itself.store(!cut.load(Ordering::Relaxed) && matches!(child.lock().unwrap().try_wait(), Ok(Some(_))), Ordering::Relaxed);
            over.store(true, Ordering::Relaxed);
            let _ = child.lock().unwrap().kill();
        });
        let mut child = child.into_inner().unwrap();
        let _ = child.kill();
        let ended_well = child.wait().is_ok_and(|status| status.success()) || !itself.load(Ordering::Relaxed);
        // A sharper copy has arrived whole: on from where the sound is, the pictures
        // still to show staying until the new ones come (no gap, no jump).
        let better = s.better.lock().unwrap().take_if(|b| b.done());
        match better {
            Some(b) if b.ok() => {
                crate::trace(&format!("video: sharper copy, {}x{}", b.w, b.h));
                now = b;
                need = FILE_PART;
                s.from_ms.store(s.now_ms.load(Ordering::Relaxed), Ordering::Relaxed);
                continue;
            }
            Some(b) => s.ceiling.store(b.tier.min(now.h as u32), Ordering::Relaxed),
            None => {}
        }
        if stopped() {
            break;
        }
        if cut.load(Ordering::Relaxed) {
            // A jump sets where to start; a larger picture goes on from the sound.
            if !s.restart.load(Ordering::Relaxed) {
                s.from_ms.store(s.now_ms.load(Ordering::Relaxed), Ordering::Relaxed);
            }
            continue;
        }
        // (Nothing from a file all here and whole: from past its end, the song opened or
        // jumped beyond a shorter video. It waits for a jump back, not marked failed.)
        let (done, ok) = (now.done(), now.ok());
        // All of it here and whole, no picture from it, and the decoder ended saying
        // it failed: the decoder broke on it (from past the video's end it ends well).
        // Once may be a hiccup; twice in a row and it is said, not waited on all song
        // with nothing shown. (A file still arriving is read again as more comes, and
        // a followed file's own end is no failure: neither is looked at here.)
        if decoder_broke(count, done, ok, ended_well) {
            broken += 1;
            if broken >= 2 {
                stopped_at(s, id, Stage::Decoder, &String::from_utf8_lossy(&said.lock().unwrap()));
                return None;
            }
            continue;
        }
        broken = 0;
        let Some(left) = after_read(count, done, ok, failures) else {
            stopped_at(s, id, ended_badly(), "");
            return None;
        };
        failures = left;
        if count == 0 && done && !ok {
            // Its download ended badly. Once may be a hiccup: read again.
            continue;
        }
        if !done {
            // Read up to what had arrived and waited 3 seconds for more (a slow line):
            // on from where the sound is now, once more has come if that gave nothing.
            if count == 0 {
                need = now.bytes() + FILE_PART;
            }
            s.from_ms.store(s.now_ms.load(Ordering::Relaxed), Ordering::Relaxed);
            continue;
        }
        // The video is over: wait for the listener to go back in the song (or for the
        // song to change).
        s.decoded_ms.store(u32::MAX - 4000, Ordering::Relaxed);
        while !stopped() && !s.restart.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a fetch that gave nothing stopped, from yt-dlp's own words; and the one
    /// line the trace keeps of it, with no signed address.
    #[test]
    fn a_fetch_that_gave_nothing_says_where_it_stopped() {
        assert_eq!(fetch_stage("WARNING: x\nERROR: [youtube] abc: Requested format is not available. Use --list-formats for a list of available formats\n", false), Stage::NoFormats);
        assert_eq!(fetch_stage("ERROR: [youtube] abc: Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser\n", false), Stage::Refused);
        assert_eq!(fetch_stage("ERROR: unable to download video data: HTTP Error 429: Too Many Requests\n", true), Stage::Refused);
        assert_eq!(fetch_stage("", true), Stage::NoFirstBytes);
        assert_eq!(fetch_stage("ERROR: something else\n", false), Stage::Asking);
        let line = stage_line("abc", Stage::Asking, "noise\n\nERROR: unable to download https://rr1.googlevideo.com/videoplayback?expire=1&sig=SECRET (HTTP Error 403: Forbidden)\n");
        assert_eq!(line, "video: abc not shown: yt-dlp ended with an error: noise | ERROR: unable to download https://rr1.googlevideo.com/\u{2026} (HTTP Error 403: Forbidden)");
        assert_eq!(stage_line("abc", Stage::Held, ""), "video: abc not shown: held by our own limiter");
        // Neither line keeps the home folder, with a space in its name or the other
        // slash: what yt-dlp said goes through `youtube::plain` whole.
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| h.to_string_lossy().into_owned()).filter(|h| h.trim_end_matches(['/', '\\']).chars().count() > 3) {
            let other = if home.contains('\\') { home.replace('\\', "/") } else { home.replace('/', "\\") };
            for said in [format!("ERROR: unable to open {home}/video/a b.video"), format!("ERROR: unable to open {other}/video/a b.video")] {
                for line in [stage_line("abc", Stage::Download, &said), gone_line("abc", &said)] {
                    assert!(!line.contains(&home) && !line.contains(&other), "{line}");
                }
            }
        }
        // Every stage has a name of its own, and words for the listener but for the two
        // told of elsewhere.
        let all = [Stage::Offline, Stage::Held, Stage::Refused, Stage::Gone, Stage::NoFormats, Stage::Asking, Stage::NoFirstBytes, Stage::Stalled, Stage::Download, Stage::Decoder];
        for (i, stage) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|other| other.name() != stage.name()));
            assert_eq!(stage.words().is_none(), matches!(stage, Stage::Offline | Stage::Gone), "{stage:?}");
        }
        assert!(Stage::Held.words().unwrap().contains("holding back") && Stage::Held.again());
        assert!(!Stage::Decoder.again() && !Stage::NoFormats.again() && !Stage::Gone.again() && Stage::Stalled.again());
    }

    /// A reason that holds for every video is said now and then, not at every song;
    /// and of a video the page will open once more, only once that failed too.
    #[test]
    fn why_a_video_isnt_shown_is_said_once_it_wont_come_and_not_at_every_song() {
        let t0 = Instant::now();
        let mut said = Vec::new();
        assert!(stage_said(&mut said, Stage::Stalled, t0));
        assert!(!stage_said(&mut said, Stage::Stalled, t0 + Duration::from_secs(60)), "said at the next song too");
        assert!(stage_said(&mut said, Stage::Held, t0 + Duration::from_secs(60)), "another reason");
        assert!(!stage_said(&mut said, Stage::Stalled, t0 + STAGE_SAID_EVERY - Duration::from_secs(1)));
        assert!(stage_said(&mut said, Stage::Stalled, t0 + STAGE_SAID_EVERY));
        let mut r = Reopen::default();
        assert!(r.tells(Stage::Held) && r.tells(Stage::Decoder) && r.tells(Stage::NoFormats));
        assert!(!r.tells(Stage::Stalled) && !r.tells(Stage::NoFirstBytes), "said before its one more try");
        r.due("song vid", true, t0, false);
        assert!(r.due("song vid", true, t0 + REOPEN_AFTER, false).0);
        assert!(r.tells(Stage::Stalled) && r.tells(Stage::NoFirstBytes));
        // Told through the song's own notes, once a video and stage.
        tell_stage("stagetold01", Stage::Decoder);
        tell_stage("stagetold01", Stage::Decoder);
        assert_eq!(notices_for(Some("stagetold01")), [Stage::Decoder.words().unwrap()]);
        tell_stage("stagetold01", Stage::Gone);
        assert!(notices_for(Some("stagetold01")).is_empty());
    }

    /// Whether a decoder broke on a video: only one that ended badly, with no picture,
    /// on a file all here and whole.
    #[test]
    fn a_decoder_broke_only_on_a_whole_video_it_made_nothing_of() {
        assert!(decoder_broke(0, true, true, false));
        assert!(!decoder_broke(0, true, true, true), "asked for past the video's end");
        assert!(!decoder_broke(12, true, true, false), "pictures came");
        assert!(!decoder_broke(0, false, false, false), "still arriving: read again as more comes");
        assert!(!decoder_broke(0, true, false, false), "its download ended badly: `after_read`'s");
    }

    /// A whole video in a file of its own, as `play` is given it.
    #[cfg(not(windows))]
    fn whole(name: &str, bytes: usize) -> Fetch {
        std::fs::create_dir_all(folder()).unwrap();
        let path = folder().join(format!("{name}.video"));
        std::fs::write(&path, vec![7u8; bytes]).unwrap();
        Fetch { file: Temp(path), tier: 360, w: 640.0, h: 360.0, fps: 25.0, done: Arc::new(AtomicBool::new(true)), ok: Arc::new(AtomicBool::new(true)), cancel: Arc::new(AtomicBool::new(false)) }
    }

    /// A decoder that ends at once, failing, on a video all here: tried once more,
    /// then the video is failed at "decoder broke" with its last words (before, it
    /// waited all song for a jump, the still showing and nothing said). One that
    /// ends well with nothing (the song is past the video's end) still waits; and a
    /// decoder cut here is no failure.
    #[cfg(not(windows))]
    #[test]
    fn a_decoder_that_ends_at_once_fails_the_video_and_says_so() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        let runs = folder().join("decoder-runs.txt");
        std::fs::create_dir_all(folder()).unwrap();
        let _ = std::fs::remove_file(&runs);
        *FAKE_DECODER.lock().unwrap() = Some(format!("echo run >> '{}'; echo 'Error opening input: Invalid data found when processing input' >&2; exit 183", runs.display()));
        let s = Shared::new(0, 360.0);
        s.ceiling.store(0, Ordering::Relaxed);
        let begun = Instant::now();
        let played = play(&s, "decbroke001", whole("decbroke001", 4096), &|| {});
        assert!(played.is_none() && begun.elapsed() < Duration::from_secs(20));
        assert_eq!(*s.why.lock().unwrap(), Some(Stage::Decoder));
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 2, "once, and once more");
        let kept = std::fs::read_to_string(crate::config::dir().join("last-video-failure.txt")).unwrap();
        assert_eq!(kept, "video: decbroke001 not shown: decoder broke: Error opening input: Invalid data found when processing input");
        // Ends well, nothing read: past the video's end. It waits (here, until stopped).
        *FAKE_DECODER.lock().unwrap() = Some("exit 0".into());
        let s = Shared::new(0, 360.0);
        s.ceiling.store(0, Ordering::Relaxed);
        let stop = s.clone();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            stop.stop.store(true, Ordering::Relaxed);
        });
        let played = play(&s, "decpastend1", whole("decpastend1", 4096), &|| {});
        stopper.join().unwrap();
        *FAKE_DECODER.lock().unwrap() = None;
        assert!(played.is_some(), "a video asked for past its end was failed");
        assert_eq!(*s.why.lock().unwrap(), None);
    }

    /// A fetch held by noobify's own limiter, one YouTube refuses, one with no form to
    /// show and one that says nothing in time each say which it was; and a download
    /// that stops arriving is "stalled", not waited on without end.
    #[cfg(not(windows))]
    #[test]
    fn a_video_not_fetched_says_which_stage_stopped_it() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        std::fs::create_dir_all(folder()).unwrap();
        let stage = |fake: &str, id: &str| {
            *FAKE_FETCH.lock().unwrap() = Some(fake.to_owned());
            fetch(&Shared::new(0, 360.0), id, 360).err().flatten().map(|(stage, _)| stage)
        };
        assert_eq!(stage("echo 'ERROR: [youtube] stagefmt001: Requested format is not available. Use --list-formats' >&2; exit 1", "stagefmt001"), Some(Stage::NoFormats));
        assert_eq!(stage("echo 'ERROR: unable to download video data: HTTP Error 429: Too Many Requests' >&2; exit 1", "stageref001"), Some(Stage::Refused));
        *FIRST_WORD_HERE.lock().unwrap() = Some(Duration::from_millis(300));
        assert_eq!(stage("sleep 5", "stagemute01"), Some(Stage::NoFirstBytes));
        // Says what it sends, sends a little, and no more: stalled.
        *FAKE_FETCH.lock().unwrap() = Some("echo 640 360 30; printf 'a little' > '{out}'; sleep 5".into());
        let s = Shared::new(0, 360.0);
        let fetched = fetch(&s, "stagestall1", 360).ok().expect("it said what it sends");
        let played = play(&s, "stagestall1", fetched, &|| {});
        assert!(played.is_none());
        assert_eq!(*s.why.lock().unwrap(), Some(Stage::Stalled));
        *FIRST_WORD_HERE.lock().unwrap() = None;
        *FAKE_FETCH.lock().unwrap() = None;
        // Held by noobify's own limiter: nothing run at all, and said so.
        *FAKE_FETCH.lock().unwrap() = Some("echo run > /dev/null; echo 640 360 30".into());
        crate::limits::tests::hold(&crate::limits::YOUTUBE);
        let held = fetch(&Shared::new(0, 360.0), "stageheld01", 360).err().flatten().map(|(stage, _)| stage);
        let s = Shared::new(0, 360.0);
        let worked = work(&s, "stageheld01", &|| {});
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        *FAKE_FETCH.lock().unwrap() = None;
        assert_eq!(held, Some(Stage::Held));
        assert!(worked.is_none());
        assert_eq!(*s.why.lock().unwrap(), Some(Stage::Held));
    }

    /// A video still arriving that gave no picture yet (a slow line) is never counted
    /// as failed, however often; one whose download ended badly is, and the third time
    /// in a row it is given up on. Any picture shown starts the count afresh, and a file
    /// all here and whole that gave nothing (opened past its end) is no failure either.
    #[test]
    fn a_slow_video_is_not_a_failed_one() {
        // Still arriving, nothing read: never a failure, never given up.
        let mut failures = 0;
        for _ in 0..50 {
            failures = after_read(0, false, false, failures).expect("still arriving");
        }
        assert_eq!(failures, 0);
        // (The fetch's own `ok` is only ever set once it is done; either way.)
        assert_eq!(after_read(0, false, true, 1), Some(1));
        // Finished badly: once, twice, then given up on.
        assert_eq!(after_read(0, true, false, 0), Some(1));
        assert_eq!(after_read(0, true, false, 1), Some(2));
        assert_eq!(after_read(0, true, false, 2), None);
        // All here and whole, nothing from it: waits for a jump back, not a failure.
        assert_eq!(after_read(0, true, true, 2), Some(2));
        // Pictures came: the count starts again.
        assert_eq!(after_read(12, true, false, 2), Some(0));
        assert_eq!(after_read(1, false, false, 2), Some(0));
    }

    /// The wait for a part of a video to read is bounded: nothing coming for `most`
    /// and it is given up on, while a part here, a file all here, or the video stopped
    /// end it at once.
    #[test]
    fn the_wait_for_a_part_is_bounded() {
        let never = || false;
        let most = Duration::from_millis(200);
        let begun = Instant::now();
        assert!(!part_here(&never, &never, &|| 10, FILE_PART, most), "a stalled download is given up on");
        let took = begun.elapsed();
        assert!(took >= most && took < most + Duration::from_secs(2), "{took:?}");
        let begun = Instant::now();
        assert!(part_here(&never, &never, &|| FILE_PART, FILE_PART, Duration::from_secs(60)));
        assert!(part_here(&never, &|| true, &|| 0, FILE_PART, Duration::from_secs(60)));
        assert!(part_here(&|| true, &never, &|| 0, FILE_PART, Duration::from_secs(60)));
        assert!(begun.elapsed() < Duration::from_secs(2), "none of these waits");
        // The wait in use is yt-dlp's own to answer at all, not for ever.
        assert_eq!(FIRST_WORD, Duration::from_secs(45));
    }

    /// A music video that failed is opened once more for the song, a few seconds
    /// after, and only once; never while YouTube is refusing this computer.
    #[test]
    fn a_failed_video_is_opened_once_more_and_never_while_refused() {
        assert!(!reopen(Duration::ZERO, false, false), "not at once");
        assert!(!reopen(REOPEN_AFTER - Duration::from_millis(1), false, false));
        assert!(reopen(REOPEN_AFTER, false, false));
        assert!(reopen(Duration::from_secs(600), false, false));
        // Once a song.
        for after in [REOPEN_AFTER, Duration::from_secs(600)] {
            assert!(!reopen(after, true, false), "only once");
        }
        // Never while refused, however long since.
        for after in [Duration::ZERO, REOPEN_AFTER, Duration::from_secs(3600)] {
            assert!(!reopen(after, false, true), "refused");
        }
        assert!(REOPEN_AFTER >= Duration::from_secs(2) && REOPEN_AFTER <= Duration::from_secs(15), "a short pause");
    }

    /// The page's note, frame by frame: a failed video is opened once more after the
    /// pause and never again for that song, however often it fails; not at all while
    /// YouTube refuses (then once it answers); and afresh for the next song.
    #[test]
    fn the_page_opens_a_failed_video_once_a_song() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut r = Reopen::default();
        assert_eq!(r.due("song1 vid1", false, at(0), false), (false, None), "showing: nothing to do");
        assert_eq!(r.due("song1 vid1", true, at(1), false), (false, Some(REOPEN_AFTER)), "failed: waits");
        assert!(!r.due("song1 vid1", true, at(3), false).0);
        assert_eq!(r.due("song1 vid1", true, at(6), false), (true, None), "opened once more");
        // The new one fails too: never again this song.
        for s in [7, 20, 600] {
            assert_eq!(r.due("song1 vid1", true, at(s), false), (false, None), "once a song");
        }
        // Another song: its own one more try, but not while YouTube refuses.
        assert!(!r.due("song2 vid2", true, at(700), true).0);
        assert_eq!(r.due("song2 vid2", true, at(800), true), (false, Some(REFUSED_LOOK)), "refused, however long: looked at now and then, not every frame");
        assert!(r.due("song2 vid2", true, at(801), false).0, "once it answers");
        assert!(!r.due("song2 vid2", true, at(900), false).0);
    }

    /// Every case of the gate: where the window is, the setting, how long it has been
    /// focused on the video and whether that showed a picture, against what the song's
    /// sound is and what it would be.
    #[test]
    fn the_gate_lets_the_videos_sound_in_only_while_it_is_watched() {
        use RevoiceAction::*;
        // (on Now Playing, visible, focused): the full window focused on it; unfocused
        // on it; minimized; elsewhere (Home, Search, Settings) or the mini player.
        let places = [("focused", true, true, true), ("unfocused", true, true, false), ("minimized", true, false, false), ("elsewhere", false, true, true)];
        for (place, on_now_playing, window_visible, window_focused) in places {
            for video_focus_only in [false, true] {
                for dwell_met in [false, true] {
                    for video_rendered in [false, true] {
                        for (want_mv_audio, currently_voiced, explicit_song_intent) in [(true, false, false), (false, true, true), (false, true, false), (true, true, false), (false, false, true)] {
                            let i = GateInput { on_now_playing, video_on: true, window_visible, window_focused, video_focus_only, dwell_met, video_rendered, want_mv_audio, currently_voiced, explicit_song_intent };
                            let g = gate(i);
                            let case = format!("{place}, focus only {video_focus_only}, dwell {dwell_met}, rendered {video_rendered}, want {want_mv_audio}, voiced {currently_voiced}, asked {explicit_song_intent}");
                            // The sound may come in only focused on Now Playing, whatever the setting.
                            assert_eq!(g.showing, place == "focused", "{case}");
                            // Seen: wherever Now Playing is in sight, unfocused only as "Always".
                            assert_eq!(g.visual_ok, place == "focused" || place == "unfocused" && !video_focus_only, "{case}");
                            let expect = match (want_mv_audio, currently_voiced) {
                                (true, false) if place == "focused" && dwell_met && video_rendered => SwapToVideo,
                                (true, false) => CancelInFlightVideoSwap,
                                // Back to the record's only as asked; never as the window blurs.
                                (false, true) if explicit_song_intent => SwapToSong,
                                _ => None,
                            };
                            assert_eq!(g.revoice, expect, "{case}");
                        }
                    }
                }
            }
        }
        // The Video switch off: nothing watched, nothing let in, and the record's back.
        let off = gate(GateInput { on_now_playing: true, video_on: false, window_visible: true, window_focused: true, dwell_met: true, video_rendered: true, currently_voiced: true, explicit_song_intent: true, ..Default::default() });
        assert_eq!(off, Gate { visual_ok: false, showing: false, revoice: SwapToSong });
        // Already on the video's sound, the window blurred: it plays on (no hiccup).
        let blurred = gate(GateInput { on_now_playing: true, video_on: true, window_visible: true, window_focused: false, want_mv_audio: true, currently_voiced: true, ..Default::default() });
        assert_eq!((blurred.showing, blurred.revoice), (false, None));
    }

    /// Back from Sync's "Video audio" to "Auto" on a video that lines up cleanly: the
    /// record's sound comes back, as asked. On a rough one Auto still wants the video's
    /// own, and nothing (a blur, another page) switches it back.
    #[test]
    fn going_back_to_auto_on_a_clean_video_brings_the_record_back() {
        let track = Track { uri: "deezer:1".into(), ..Default::default() };
        let clean = Picture { sure: 100, ..picture(vec![(0, 900)]) };
        let rough = Picture { sure: 50, ..clean.clone() };
        let (video, auto) = (Choice { sound: Sound::Video, ..Choice::default() }, Choice::default());
        let watched = GateInput { on_now_playing: true, video_on: true, window_visible: true, window_focused: true, dwell_met: true, video_rendered: true, currently_voiced: true, ..Default::default() };
        let decide = |picture: &Picture, choice: Choice, base: GateInput| {
            let want = plays_own_sound(&track, picture, choice);
            gate(GateInput { want_mv_audio: want, explicit_song_intent: asks_for_song(true, &track, picture, choice), ..base }).revoice
        };
        assert_eq!(decide(&clean, video, watched), RevoiceAction::None);
        assert_eq!(decide(&clean, auto, watched), RevoiceAction::SwapToSong);
        assert_eq!(decide(&rough, auto, watched), RevoiceAction::None);
        for away in [GateInput { window_focused: false, ..watched }, GateInput { window_visible: false, ..watched }, GateInput { on_now_playing: false, ..watched }] {
            assert_eq!(decide(&rough, auto, away), RevoiceAction::None);
            assert_eq!(decide(&clean, video, away), RevoiceAction::None);
        }
        assert!(asks_for_song(false, &track, &rough, video));
        assert!(asks_for_song(true, &track, &rough, Choice { sound: Sound::Song, ..Choice::default() }));
    }

    /// The window has to stay focused on the video for `DWELL`; leaving it starts again.
    #[test]
    fn the_videos_sound_waits_for_the_window_to_stay_on_it() {
        let t0 = Instant::now();
        assert_eq!(dwell(None, false, t0), (None, false));
        let (since, met) = dwell(None, true, t0);
        assert_eq!((since, met), (Some(t0), false));
        assert_eq!(dwell(since, true, t0 + Duration::from_millis(1_199)), (Some(t0), false));
        assert_eq!(dwell(since, true, t0 + DWELL), (Some(t0), true));
        // Blurred a moment: begun again.
        let (gone, _) = dwell(since, false, t0 + Duration::from_millis(1_300));
        assert_eq!(gone, None);
        let back = t0 + Duration::from_millis(1_400);
        assert_eq!(dwell(gone, true, back), (Some(back), false));
    }

    /// What YouTube said a song's own upload is settles its video, except a record's
    /// (looked for further) and no answer at all (not known: asked again later).
    #[test]
    fn what_an_upload_is_settles_its_video_but_no_answer_does_not() {
        assert_eq!(by_kind("ux3QETpLcPs", Some(Kind::Video)), Some(Found::Video(Picture::own("ux3QETpLcPs"))));
        assert_eq!(by_kind("ux3QETpLcPs", Some(Kind::Other)), Some(Found::NoVideo));
        assert_eq!(by_kind("ux3QETpLcPs", Some(Kind::Record)), None);
        assert_eq!(by_kind("ux3QETpLcPs", None), Some(Found::Unsure));
        // Its videos tried: one found, none of them (every one tried), or some untried.
        let picture = Picture { id: "aaaaaaaaaaa".into(), pieces: vec![(0, 7000)], off: Vec::new(), unsure: Vec::new(), sure: 90, len_ms: 200_000, own: false };
        assert_eq!(tried(Some(picture.clone()), false), Found::Video(picture));
        assert_eq!(tried(None, true), Found::NoVideo);
        assert_eq!(tried(None, false), Found::Unsure);
    }

    /// An answer that couldn't tell is asked again 30 s, 2 min and 10 min after each,
    /// then not this session; nothing is asked while YouTube is held off, or twice at
    /// once; a settled answer is never asked again.
    #[test]
    fn a_video_not_known_is_asked_again_further_apart_then_left() {
        let mut songs = Retries::default();
        let t0 = Instant::now();
        let s = Duration::from_secs;
        // Held off: not asked, and nothing noted.
        assert_eq!(songs.look("a", t0, true, || true), Look::Wait(None));
        assert_eq!(songs.look("a", t0, false, || true), Look::Ask);
        // Being asked: not asked again meanwhile.
        assert_eq!(songs.look("a", t0 + s(1), false, || true), Look::Wait(None));
        let mut at = t0 + s(5);
        for after in [30, 120, 600] {
            songs.answered("a", Found::Unsure, at, false);
            assert_eq!(songs.look("a", at + s(after - 1), false, || true), Look::Wait(Some(s(1))));
            // Due, but held off: waits for that to end.
            assert_eq!(songs.look("a", at + s(after), true, || true), Look::Wait(None));
            assert_eq!(songs.look("a", at + s(after), false, || true), Look::Ask);
            at += s(after + 3);
        }
        // The fourth that couldn't tell: none for the session.
        songs.answered("a", Found::Unsure, at, false);
        assert_eq!(songs.look("a", at + s(86_400), false, || true), Look::Known(None));
        // A settled answer stays.
        assert_eq!(songs.look("b", t0, false, || true), Look::Ask);
        songs.answered("b", Found::NoVideo, t0, false);
        assert_eq!(songs.look("b", t0 + s(86_400), false, || true), Look::Known(None));
        // Forgotten (switched to another version), it is looked for afresh.
        songs.forget("b");
        assert_eq!(songs.look("b", t0, false, || true), Look::Ask);
    }

    /// The radio's case: a song's audio is banked and its video being looked for when
    /// noobify nears YouTube's limit (the "slow down" hold) and the ask is refused under
    /// it. However long the hold lasts, nothing is asked meanwhile and the song is never
    /// settled as having no video; once the hold lifts it is looked for again, and
    /// its video (and the Video toggle) comes. Holds that begin during several asks in
    /// turn use up none of the retries (up to `MAX_ASKS`).
    #[test]
    fn a_video_refused_under_the_hold_is_looked_for_once_it_lifts() {
        let mut songs = Retries::default();
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let uri = "youtube:ux3QETpLcPs";
        // 1. The audio is banked; Now Playing asks about its video.
        assert_eq!(songs.look(uri, t0, false, || true), Look::Ask);
        // 2-3. The hold begins while it is asked, and the ask comes back refused.
        for k in 0..MAX_ASKS as u64 - 1 {
            let at = t0 + s(1 + k * 1000);
            songs.answered(uri, Found::Unsure, at, true);
            // Skipped all through the hold: never asked, never "no video".
            for later in [0, 30, 120, 600, 900] {
                assert_eq!(songs.look(uri, at + s(later), true, || true), Look::Wait(None));
            }
            // 4. The hold lifts: looked for again at once.
            assert_eq!(songs.look(uri, at + s(950), false, || true), Look::Ask);
        }
        // 5. This time YouTube answers: the video shows, the Video toggle with it.
        songs.answered(uri, by_kind("ux3QETpLcPs", Some(Kind::Video)).unwrap(), t0 + s(20_000), false);
        assert_eq!(songs.look(uri, t0 + s(20_001), false, || true), Look::Known(Some(Picture::own("ux3QETpLcPs"))));
        // A song first seen during a hold: not asked, nothing noted, asked once it lifts.
        assert_eq!(songs.look("youtube:other", t0, true, || true), Look::Wait(None));
        assert_eq!(songs.look("youtube:other", t0 + s(3600), false, || true), Look::Ask);
    }

    /// A song that found no check left for it (the hour's spent, or its four taken)
    /// waits for one, however long, using none of its tries, and is never settled as
    /// having no video for it; once one is left it is asked again.
    #[test]
    fn a_video_with_no_check_left_waits_for_one_using_no_try() {
        let mut songs = Retries::default();
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let uri = "spotify:track:nocheckleft";
        assert_eq!(songs.look(uri, t0, false, || false), Look::Ask, "asked the first time");
        for k in 0..20 {
            songs.answered(uri, Found::Checks, t0 + s(k * 600), false);
            for later in [30, 120, 600, 3000] {
                assert_eq!(songs.look(uri, t0 + s(k * 600 + later), false, || false), Look::Wait(None));
            }
            // A check is left again: asked at once (not while YouTube is held off).
            assert_eq!(songs.look(uri, t0 + s(k * 600 + 1), true, || true), Look::Wait(None));
            assert_eq!(songs.look(uri, t0 + s(k * 600 + 1), false, || true), Look::Ask);
        }
        // Its tries are all still there.
        for after in [30, 120, 600] {
            songs.answered(uri, Found::Unsure, t0 + s(20_000), false);
            assert_eq!(songs.look(uri, t0 + s(20_000 + after), false, || true), Look::Ask);
        }
    }

    /// has_video's way through `Retries`: the window asks each frame, a look-up starts
    /// only when due, and its answer comes back later. With YouTube's hold coming and
    /// going (every look-up refused under it), a song is looked for no more than
    /// `MAX_ASKS` times a session; before, after every hold, without end. A hold that
    /// lifts for good still gets the video, within that.
    #[test]
    fn a_hold_that_comes_and_goes_asks_a_song_no_more_than_max_asks() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        // Twelve hours, a frame a second; the hold is on for 15 minutes, off for 5.
        let run = |answer_at: Option<usize>| {
            let mut songs = Retries::default();
            let (mut started, mut shown) = (0, None);
            for sec in 0..12 * 3600u64 {
                let holding = sec % 1200 < 900 && sec > 0;
                let mut start = false;
                let (picture, _) = songs.want("youtube:flappingx", t0 + s(sec), holding, || true, || start = true);
                shown = shown.or(picture);
                if start {
                    started += 1;
                    // The answer, a second later: refused under the hold that begins.
                    let found = if answer_at == Some(started) { Found::Video(Picture::own("flappingx01")) } else { Found::Unsure };
                    songs.answered("youtube:flappingx", found, t0 + s(sec + 1), true);
                }
            }
            (started, shown)
        };
        let (started, shown) = run(None);
        eprintln!("a flapping hold, 12 hours: {started} look-ups (before: one after each of 36 holds)");
        assert_eq!((started, shown), (MAX_ASKS, None));
        // Answered on its last allowed look: shown.
        assert_eq!(run(Some(MAX_ASKS)), (MAX_ASKS, Some(Picture::own("flappingx01"))));
    }

    /// What looking for a song's video asks, counted (a search pair is the two searches
    /// `official_videos` makes; a fetch is one video's sound through yt-dlp), across
    /// the looks `Retries` makes. What is known stays known for the session: a video
    /// ruled out isn't fetched again, nor the searches made again, and a video gone for
    /// good counts as tried.
    #[test]
    fn looking_again_asks_only_what_is_still_unknown() {
        static SEARCHED: Memo<Vec<(String, u32)>> = Memo::new();
        let picture = |id: &str| Picture { id: id.into(), pieces: vec![(0, 0)], off: Vec::new(), unsure: Vec::new(), sure: 90, len_ms: 200_000, own: false };
        // One look: the searches (unless known), then the candidates as `find_picture`.
        let look = |song: &str, asks: &mut usize, sound: &mut dyn FnMut(&str) -> Fetched| -> Found {
            let found = SEARCHED.or_ask(song, || {
                *asks += 2;
                vec![(format!("{song}a"), 200), (format!("{song}b"), 200), (format!("{song}c"), 200)]
            }, |_| true);
            let mut fetch = |id: &str| {
                *asks += 1;
                sound(id)
            };
            let mut fit = |id: &str, _: u32, _: &[f32], _: &mut dyn FnMut(String)| id.ends_with('c').then(|| picture(id));
            let (found_one, sure) = pick_among(&found, &format!("{song}audio"), &|| false, &mut fetch, &mut fit, &mut |_| {});
            tried(found_one, sure)
        };
        // a and b private; c not fetched the first time (YouTube slow), then it fits.
        let (mut asks, mut tries) = (0, 0);
        let mut found = Found::Unsure;
        while found == Found::Unsure {
            tries += 1;
            found = look("lookagain1", &mut asks, &mut |id| match id {
                _ if id.ends_with('c') && tries == 1 => Fetched::Failed,
                _ if id.ends_with('c') => Fetched::Sound(vec![0.5; 10]),
                _ => Fetched::Gone,
            });
        }
        eprintln!("two private, one slow: {asks} asks over {tries} looks (before: 10, every look fetching all three)");
        assert_eq!((asks, tries), (6, 2));
        assert_eq!(found, Found::Video(picture("lookagain1c")));
        // All three private: settled at once as none (before: never settled, 5 asks a
        // look until the tries ran out, 20 a session, and again every session).
        let mut asks = 0;
        assert_eq!(look("lookagain2", &mut asks, &mut |_| Fetched::Gone), Found::NoVideo);
        assert_eq!(asks, 5);
        // One not this song's, one a still, one slow: only the slow one again.
        let mut asks = 0;
        let sound = |id: &str| match id {
            _ if id.ends_with('a') => Fetched::Sound(vec![0.5; 10]),
            _ if id.ends_with('b') => Fetched::Sound(Vec::new()),
            _ => Fetched::Failed,
        };
        let mut fit_none = |_: &str, _: u32, _: &[f32], _: &mut dyn FnMut(String)| None;
        let found3 = vec![("lookagain3a".to_owned(), 200), ("lookagain3b".to_owned(), 200), ("lookagain3c".to_owned(), 200)];
        let mut fetch = |id: &str| {
            asks += 1;
            sound(id)
        };
        for _ in 0..3 {
            assert_eq!(pick_among(&found3, "lookagain3audio", &|| false, &mut fetch, &mut fit_none, &mut |_| {}), (None, false));
        }
        assert_eq!(asks, 3 + 1 + 1);
    }

    /// A music video YouTube says is gone for this computer (an age check, private,
    /// taken down) while its song plays: said once, quietly, and neither shown nor asked
    /// for again this session (the page opened it once more a while after, and again
    /// each time the song came round). The song plays on, the page showing what it
    /// shows for a song with no video (see `App::has_video`).
    #[test]
    fn a_music_video_gone_for_good_is_said_once_and_asked_for_no_more() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        let age = "ERROR: [youtube] mvgoneage01: Sign in to confirm your age. This video may be inappropriate for some users. Use --cookies-from-browser or --cookies for the authentication.";
        let warned = "WARNING: [youtube] mvgoneage01: web client https formats require a GVS PO Token which was not provided.";
        assert_eq!(gone_error(&format!("{warned}\r\n{age}\r\n")), Some(age));
        for not_now in ["ERROR: [youtube] mvgoneage01: Sign in to confirm you're not a bot", "ERROR: unable to download video data: HTTP Error 429: Too Many Requests", warned, ""] {
            assert_eq!(gone_error(not_now), None, "{not_now}");
        }
        assert!(!gone("mvgoneage01"));
        note_gone("mvgoneage01", age);
        note_gone("mvgoneage01", age);
        assert!(gone("mvgoneage01"));
        assert_eq!(notices_for(Some("mvgoneage01")), ["YouTube keeps this video behind an age check. The song plays on without its music video"]);
        assert!(notices_for(Some("mvgoneage01")).is_empty(), "said twice");
        // One fetched ahead, for the next song: said only once that song plays, the one
        // that would show it.
        note_gone("mvgonenext1", "ERROR: [youtube] mvgonenext1: Private video. Sign in if you've been granted access to this video");
        assert_eq!(notices_waiting(), 1);
        assert!(notices_for(Some("mvplaying01")).is_empty(), "said of a song not playing");
        assert!(notices_for(None).is_empty(), "said with nothing playing");
        assert_eq!(notices_for(Some("mvgonenext1")), ["This video is private. The song plays on without its music video"]);
        assert_eq!(notices_waiting(), 0);
        // Opened again: failed at once, nothing asked of YouTube.
        crate::youtube::ASKED_HERE.with(|here| here.borrow_mut().clear());
        assert!(work(&Shared::new(0, 360.0), "mvgoneage01", &|| {}).is_none());
        assert!(crate::youtube::ASKED_HERE.with(|here| here.borrow().is_empty()), "YouTube asked for a video gone for good");
    }

    /// While a note of a music video gone for good waits for its song, which video the
    /// song playing would show is looked at once a second at most (it reads the song's
    /// notes from disk), or at once when the song or the notes waiting change; and a
    /// note waiting an hour is let go of (its song may never play).
    #[test]
    fn a_waiting_note_is_looked_after_at_most_once_a_second_and_kept_an_hour() {
        let at = Instant::now();
        let last = ("spotify:track:a".to_owned(), 1, at);
        assert!(look_for_notices(None, "spotify:track:a", 1, at), "never looked");
        assert!(!look_for_notices(Some(&last), "spotify:track:a", 1, at));
        assert!(!look_for_notices(Some(&last), "spotify:track:a", 1, at + Duration::from_millis(999)), "looked twice in a second");
        assert!(look_for_notices(Some(&last), "spotify:track:a", 1, at + Duration::from_secs(1)));
        assert!(look_for_notices(Some(&last), "spotify:track:b", 1, at + Duration::from_millis(16)), "another song not looked at");
        assert!(look_for_notices(Some(&last), "spotify:track:a", 2, at + Duration::from_millis(16)), "a new note not looked at");
        assert!(still_told(at, at) && still_told(at, at + Duration::from_secs(3599)));
        assert!(!still_told(at, at + Duration::from_secs(3600)), "kept past an hour");
    }

    /// A picture whose yt-dlp says a lot on its error output (warnings, an ffmpeg it
    /// started writing its progress there), before and while it sends: it still comes,
    /// whole (unread, the full pipe held it up for good). And one whose yt-dlp ends
    /// saying it is gone for good is noted so, for its picture and its sound alike.
    #[cfg(not(windows))]
    #[test]
    fn a_picture_comes_whole_whatever_its_fetch_says_on_its_error_output() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE);
        std::fs::create_dir_all(folder()).unwrap();
        let noise = "head -c 220000 /dev/zero | tr '\\0' w >&2";
        *FAKE_FETCH.lock().unwrap() = Some(format!("{noise}; echo 640 360 30; {noise}; printf 'the whole picture' > '{{out}}'; {noise}; exit 0"));
        let fetched = fetch(&Shared::new(0, 360.0), "loudfetch01", 360).ok();
        let begun = Instant::now();
        while fetched.as_ref().is_some_and(|f| !f.done()) && begun.elapsed() < Duration::from_secs(40) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let picture = fetched.as_ref().map(|f| (f.w, f.h, f.ok(), std::fs::read_to_string(&f.file.0).unwrap_or_default()));
        // Gone for good: noted (one answer for picture and sound), nothing fetched.
        *FAKE_FETCH.lock().unwrap() = Some(format!("{noise}; echo \"ERROR: [youtube] fetchgone01: Sign in to confirm your age. This video may be inappropriate for some users.\" >&2; exit 1"));
        let gone_one = fetch(&Shared::new(0, 360.0), "fetchgone01", 360).err().flatten().map(|(stage, _)| stage);
        *FAKE_FETCH.lock().unwrap() = None;
        assert_eq!(picture, Some((640.0, 360.0, true, "the whole picture".to_owned())));
        assert_eq!(gone_one, Some(Stage::Gone));
        assert!(gone("fetchgone01") && crate::youtube::gone_now("fetchgone01"));
        assert_eq!(notices_for(Some("fetchgone01")), ["YouTube keeps this video behind an age check. The song plays on without its music video"]);
    }

    /// yt-dlp's errors that say a video is gone for this computer for good, and those
    /// that say only "not now".
    #[test]
    fn a_video_gone_for_good_is_told_from_one_not_fetched_now() {
        for gone in [
            "ERROR: [youtube] abcdefghijk: Private video. Sign in if you've been granted access to this video",
            "ERROR: [youtube] abcdefghijk: Video unavailable",
            "ERROR: [youtube] abcdefghijk: Video unavailable. This video has been removed by the uploader",
            "ERROR: [youtube] abcdefghijk: The uploader has not made this video available in your country",
            "ERROR: [youtube] abcdefghijk: Sign in to confirm your age. This video may be inappropriate for some users.",
            "ERROR: [youtube] abcdefghijk: Join this channel to get access to members-only content like this video",
        ] {
            assert!(crate::youtube::gone_for_good(gone), "{gone}");
        }
        for not_now in [
            "ERROR: [youtube] abcdefghijk: Sign in to confirm you're not a bot",
            "ERROR: [youtube] abcdefghijk: Video unavailable. This content isn't available, try again later.",
            "ERROR: unable to download video data: HTTP Error 429: Too Many Requests",
            "ERROR: [youtube] abcdefghijk: Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed>",
            "ERROR: [youtube] abcdefghijk: Read timed out.",
        ] {
            assert!(!crate::youtube::gone_for_good(not_now), "{not_now}");
        }
    }

    /// The party's case: the first ask about a song's own upload fails (YouTube
    /// wouldn't say), the next one says it is a music video, and from then on it is
    /// shown (Now Playing gives it its picture and the Video toggle).
    #[test]
    fn a_song_whose_first_ask_failed_gets_its_video_on_the_next() {
        let mut songs = Retries::default();
        let t0 = Instant::now();
        assert_eq!(songs.look("youtube:ux3QETpLcPs", t0, false, || true), Look::Ask);
        songs.answered("youtube:ux3QETpLcPs", by_kind("ux3QETpLcPs", None).unwrap(), t0, false);
        assert_eq!(songs.look("youtube:ux3QETpLcPs", t0 + Duration::from_secs(10), false, || true), Look::Wait(Some(Duration::from_secs(20))));
        assert_eq!(songs.look("youtube:ux3QETpLcPs", t0 + Duration::from_secs(30), false, || true), Look::Ask);
        songs.answered("youtube:ux3QETpLcPs", by_kind("ux3QETpLcPs", Some(Kind::Video)).unwrap(), t0 + Duration::from_secs(31), false);
        assert_eq!(songs.look("youtube:ux3QETpLcPs", t0 + Duration::from_secs(32), false, || true), Look::Known(Some(Picture::own("ux3QETpLcPs"))));
    }

    /// A made-up video played against a pretend clock while its file arrives at a
    /// download's pace (as `play` does one from YouTube): the picture shows within a
    /// second or two, keeps time, never shows a picture from before a jump, puts the
    /// still in place (not a stuck picture) while a part jumped to is on its way,
    /// grows sharper when drawn larger, and stops at the end and when dropped.
    /// Needs ffmpeg; run with `cargo test -- --ignored a_video_shows`.
    #[test]
    #[ignore]
    fn a_video_shows_while_it_arrives() {
        use std::time::Instant;
        let dir = std::env::temp_dir().join(format!("noobify-video-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A minute at 720p in pieces with the index first, as YouTube's are.
        let made = crate::youtube::tool("ffmpeg")
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30", "-t", "60", "-c:v", "libx264", "-preset", "veryfast", "-g", "60", "-b:v", "3000k", "-f", "dash", "-single_file", "1"])
            .arg(dir.join("made.mpd"))
            .status()
            .unwrap();
        assert!(made.success());
        let whole = std::fs::read(dir.join("made-stream0.mp4")).unwrap();
        let file = dir.join("arriving.video");
        std::fs::write(&file, b"").unwrap();
        let (done, ok, cancel) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        // About 2.5 MB a second: the whole minute takes around nine seconds.
        let (d, o, path, bytes) = (done.clone(), ok.clone(), file.clone(), whole.len());
        crate::pool::spawn(move || {
            use std::io::Write;
            let mut out = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            for piece in whole.chunks(128 * 1024) {
                out.write_all(piece).unwrap();
                out.flush().unwrap();
                std::thread::sleep(Duration::from_millis(50));
            }
            o.store(true, Ordering::Relaxed);
            d.store(true, Ordering::Relaxed);
        });
        let arriving = Fetch { file: Temp(file.clone()), tier: 720, w: 1280.0, h: 720.0, fps: 30.0, done, ok, cancel };
        let s = Shared::new(0, 360.0);
        s.ceiling.store(0, Ordering::Relaxed); // (no sharper copy to fetch)
        let video = Video { shared: s.clone() };
        let (ended_tx, ended) = std::sync::mpsc::channel();
        let job = s.clone();
        crate::pool::spawn(move || {
            let _ = ended_tx.send(play(&job, "test", arriving, &|| {}));
        });
        let written = || std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0) as f32 / bytes as f32;

        // Plays from `from` for `secs`, checking each picture as it comes: what came
        // first, how many, the last size, and how long the still stood in.
        let run = |from: u32, secs: f32, floor: u32| {
            let begun = Instant::now();
            let (mut first, mut count, mut size, mut behind_ms) = (None, 0, [0, 0], 0u32);
            while begun.elapsed().as_secs_f32() < secs {
                let pos = from + begun.elapsed().as_millis() as u32;
                if let Some((sz, pixels)) = video.frame(pos) {
                    let at = s.shown_ms.load(Ordering::Relaxed);
                    assert!(at >= floor, "a picture from {at} ms after jumping to {floor} ms");
                    assert!(pixels.iter().step_by(997).any(|b| *b > 0), "a blank picture");
                    assert_eq!(pixels.len(), sz[0] * sz[1] * 4);
                    first.get_or_insert(begun.elapsed().as_secs_f32());
                    count += 1;
                    size = sz;
                } else if video.behind(pos) {
                    behind_ms += 8;
                }
                std::thread::sleep(Duration::from_millis(8));
            }
            (first, count, size, behind_ms)
        };

        // The start, while little has arrived.
        let (first, count, size, behind) = run(0, 4.0, 0);
        let first = first.expect("no picture at all");
        println!("first picture {first:.2}s ({:.0}% of the file here), {count} in 4 s, {size:?}, behind {behind} ms", written() * 100.0);
        assert!(first < 2.0, "first picture after {first:.2}s");
        assert!(count > 60 && behind < 300, "{count} pictures, behind {behind} ms");
        assert_eq!(size, [640, 360]);

        // A jump ahead of what has arrived: the still stands in, then pictures from
        // there on, none from before.
        let here = written();
        let (first, count, _, behind) = run(50_000, 8.0, 49_900);
        println!("jump to 0:50 with {:.0}% here: picture after {first:?}s, {count} pictures, still for {behind} ms", here * 100.0);
        let first = first.expect("no picture after the jump ahead");
        assert!(here < 0.8 || first < 1.0);
        // (The still stood in from 0.7 s after the jump until the pictures came.)
        assert!(first < 1.0 || behind as f32 > (first - 0.9) * 1000.0, "still for {behind} ms of {first:.1}s");
        assert!(count > 100);

        // Drawn larger: sharper pictures within a second or two, with no gap.
        video.want(720.0);
        let (_, count, size, behind) = run(58_000, 1.5, 0);
        println!("drawn larger: {size:?}, {count} pictures, behind {behind} ms");
        assert_eq!(size, [1280, 720]);
        assert!(behind < 800, "behind {behind} ms while sharpening");

        // Back to what has arrived: at once.
        let (first, count, _, _) = run(10_000, 2.0, 9_900);
        println!("jump back to 0:10: picture after {first:?}s, {count} pictures");
        assert!(first.expect("no picture after the jump back") < 1.0);

        // The end of the video, then the song moving on: it stops.
        let (_, count, _, _) = run(57_000, 4.0, 56_900);
        assert!(count > 30, "{count} pictures at the end");
        drop(video);
        assert!(ended.recv_timeout(Duration::from_secs(3)).is_ok(), "still decoding after being dropped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_keeps_the_stretches_the_video_does_not_have() {
        let p = Picture { off: vec![(60_000, 80_000)], ..picture(vec![(0, 25_280), (120_000, 40_300)]) };
        let note = note_of("aud", Some(&p));
        assert_eq!(note, "aud vid 0:25280 120000:40300 !60000-80000 sure=90 len=200000 cuts=2");
        let back = noted(&note, "aud").unwrap().unwrap();
        assert_eq!(back, p);
        assert!(back_shows(&note, 59_999) && !back_shows(&note, 60_000) && back_shows(&note, 80_000));
        // None is kept; the older ways of noting none are asked again.
        assert!(noted("aud none", "aud").unwrap().is_none());
        assert!(noted("aud --", "aud").is_none());
        assert!(noted("aud -", "aud").is_none());
        // A note from before places were settled to the ms (lined up against HLS
        // sound, a tenth of a second late) is asked again.
        assert!(noted("aud vid 0:140", "aud").is_none());
    }

    /// A picture of the video "vid", 200 s long, lined up 90% surely.
    fn picture(pieces: Vec<(u32, i32)>) -> Picture {
        Picture { id: "vid".into(), pieces, off: Vec::new(), unsure: Vec::new(), sure: 90, len_ms: 200_000, own: false }
    }

    fn back_shows(note: &str, ms: u32) -> bool {
        noted(note, "aud").unwrap().unwrap().shows(ms)
    }

    /// A made-up outline `steps` long: a hit now and then, as drums and syllables
    /// make, different for every `seed`.
    fn sound(seed: u64, steps: usize) -> Vec<f32> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        (0..steps).map(|_| if next() < 0.12 { next() * 3.0 - 0.18 } else { -0.18 }).collect()
    }

    /// Three minutes of a song.
    fn song() -> Vec<f32> {
        sound(1, 18 * PART)
    }

    #[test]
    fn the_record_behind_an_intro_lines_up() {
        let video = [sound(2, 733), song(), sound(3, 400)].concat();
        let fit = line_up(&song(), &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 733 * HOP_MS as i32)]);
        assert!(fit.holds() && fit.agreeing == 18, "{fit:?}");
    }

    #[test]
    fn a_video_that_starts_a_little_into_the_song_lines_up() {
        let fit = line_up(&song(), &song()[150..]).unwrap();
        assert_eq!(fit.pieces, vec![(0, -3000)]);
        assert!(fit.holds(), "{fit:?}");
        // What cannot be shown yet holds the first picture.
        assert_eq!(picture(fit.pieces).at(1000), 0);
    }

    #[test]
    fn a_scene_in_the_middle_is_stepped_over() {
        let (song, cut) = (song(), 4270);
        let video = [sound(2, 700), song[..cut].to_vec(), sound(3, 1200), song[cut..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert!(fit.holds(), "{fit:?}");
        assert_eq!(fit.pieces.len(), 2, "{fit:?}");
        assert_eq!((fit.pieces[0], fit.pieces[1].1), ((0, 14_000), 38_000));
        // The change is found to a fifth of a second or so.
        assert!(fit.pieces[1].0.abs_diff((cut * HOP_MS) as u32) <= 400, "{fit:?}");
        let picture = picture(fit.pieces);
        assert_eq!((picture.at(60_000), picture.at(120_000)), (74_000, 158_000));
    }

    #[test]
    fn a_cleaned_up_edit_is_the_same_sound() {
        let mut video = song();
        // A word blanked every seven seconds, half a second each.
        for from in (200..video.len() - 25).step_by(350) {
            video[from..from + 25].fill(-0.18);
        }
        let fit = line_up(&song(), &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 0)]);
        assert!(fit.holds(), "{fit:?}");
    }

    #[test]
    fn another_song_does_not_line_up() {
        let fit = line_up(&song(), &sound(7, 20 * PART)).unwrap();
        assert!(!fit.holds() && fit.agreeing == 0, "{fit:?}");
    }

    #[test]
    fn a_video_without_a_verse_shows_the_cover_over_it() {
        // The middle third is something else: another take, or a part played live.
        let song = song();
        let video = [song[..6 * PART].to_vec(), sound(5, 6 * PART), song[12 * PART..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert!(fit.holds(), "{fit:?}");
        let ms = |parts: usize| (parts * PART * HOP_MS) as u32;
        assert_eq!(fit.off, vec![(ms(6), ms(12))], "{fit:?}");
        // Less than six in ten the same: nothing shown.
        let video = [song[..5 * PART].to_vec(), sound(5, 13 * PART)].concat();
        assert!(!line_up(&song, &video).unwrap().holds());
    }

    #[test]
    fn a_chorus_heard_again_is_not_another_place() {
        // The same twenty seconds three times over, verses between: every chorus is
        // found at every chorus, and the song still lies in the video in one piece.
        let chorus = sound(9, 2 * PART);
        let song = [sound(1, 3 * PART), chorus.clone(), sound(2, 4 * PART), chorus.clone(), sound(3, 3 * PART), chorus].concat();
        let video = [sound(4, 512), song.clone()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 512 * HOP_MS as i32)]);
        assert!(fit.holds(), "{fit:?}");
    }

    /// What `line_up` must find of a cut: where the song's cut-out stretch is (steps,
    /// to a fifth of a second or so), as the only thing off, and the piece after it.
    fn cut_is(fit: &Fit, piece: usize, begins: usize, gone: usize, off: usize) {
        let ms = |steps: usize| (steps * HOP_MS) as u32;
        assert!(fit.off[off].0.abs_diff(ms(begins)) <= 400 && fit.off[off].1.abs_diff(ms(begins + gone)) <= 400, "{fit:?}");
        assert_eq!(fit.pieces[piece].0, fit.off[off].1, "{fit:?}");
        assert_eq!(fit.pieces[piece - 1].1 - fit.pieces[piece].1, ms(gone) as i32, "{fit:?}");
    }

    #[test]
    fn a_video_shorter_by_a_verse_carries_on_after_the_cut() {
        // 34 s of the record left out, 62.6 s in, behind a 14 s intro (90210's video
        // leaves out about as much): the rest is the record again, that much earlier.
        let (song, begins, gone) = (song(), 3130, 1700);
        let video = [sound(2, 700), song[..begins].to_vec(), song[begins + gone..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert!(fit.holds(), "{fit:?}");
        assert_eq!((fit.pieces.len(), fit.off.len()), (2, 1), "{fit:?}");
        assert_eq!((fit.pieces[0], fit.pieces[1].1), ((0, 14_000), 14_000 - 34_000));
        cut_is(&fit, 1, begins, gone, 0);
        // Only the cut is missing: every part outside it is the same sound.
        assert_eq!(fit.agreeing, 14, "{fit:?}");
        // The song is found back from the video on either side of the cut, which is
        // what the lyrics follow under the video's own sound.
        let p = Picture { off: fit.off.clone(), ..picture(fit.pieces.clone()) };
        assert_eq!(p.song_at(14_000 + 30_000), 30_000);
        let after = fit.off[0].1 + 20_000;
        assert_eq!(p.song_at(p.at(after)), after);
        assert_eq!(p.song_at(14_000 + fit.off[0].0 + 20_000), after);
        // Under the record's sound the picture is back after the cut, and over the cut
        // the video waits where it carries on (it never goes back).
        assert!(p.shows(after) && p.shows(170_000) && !p.shows(fit.off[0].0 + 1000));
        assert_eq!(p.at(fit.off[0].0 + 10_000), p.at(fit.off[0].1));
        assert!((0..180_000).step_by(500).map(|ms| p.at(ms)).is_sorted());
        // And the words can be placed everywhere under the video's own sound.
        assert!((0..p.at(179_000)).step_by(500).all(|ms| !unplaced(&p, true, p.song_at(ms))));
    }

    #[test]
    fn a_video_without_the_songs_start_lines_up() {
        // The first 25 s of the record left out: the video opens on the song there.
        let song = song();
        let fit = line_up(&song, &song[1250..]).unwrap();
        assert_eq!(fit.pieces, vec![(0, -25_000)]);
        assert!(fit.holds() && fit.agreeing >= 15, "{fit:?}");
        assert!(fit.off.len() == 1 && fit.off[0].0 == 0 && (20_000..=30_000).contains(&fit.off[0].1), "{fit:?}");
        let p = Picture { off: fit.off.clone(), ..picture(fit.pieces) };
        assert_eq!((p.song_at(0), p.song_at(40_000)), (25_000, 65_000));
        // Behind a scene of its own as well.
        let fit = line_up(&song, &[sound(2, 600), song[1250..].to_vec()].concat()).unwrap();
        assert_eq!(fit.pieces, vec![(0, 12_000 - 25_000)]);
    }

    #[test]
    fn a_cut_that_began_before_the_last_part_on_the_old_place_is_found_where_it_began() {
        // 39.6 s left out from 45.6 s: the first part wholly after it is the ninth, and
        // four parts before that is the fifth, which begins 4.4 s after the cut did.
        let song = song();
        let cut = |begins: usize, gone: usize| {
            let fit = line_up(&song, &[song[..begins].to_vec(), song[begins + gone..].to_vec()].concat()).unwrap();
            assert_eq!((fit.pieces.len(), fit.off.len()), (2, 1), "{begins} {gone}: {fit:?}");
            fit
        };
        cut_is(&cut(2280, 1980), 1, 2280, 1980, 0);
        // And wherever in their parts a cut begins and ends: to a second here, as this
        // made-up sound has stretches without a hit, where the exact place can't be
        // told (a wrong start to look from was out by up to five).
        for begins in [2010, 2130, 2250, 2370, 2490] {
            for gone in [510, 990, 1250, 1740, 1980] {
                let fit = cut(begins, gone);
                assert!(fit.off[0].0.abs_diff((begins * HOP_MS) as u32) <= 1000, "{begins} {gone}: {fit:?}");
                assert_eq!((fit.off[0].1 - fit.off[0].0, fit.pieces[1]), ((gone * HOP_MS) as u32, (fit.off[0].1, -((gone * HOP_MS) as i32))), "{begins} {gone}: {fit:?}");
            }
        }
    }

    #[test]
    fn captions_wait_for_the_picture_and_stay_waveform_first() {
        let (whole, pieced, own) = (picture(vec![(0, 7_800)]), picture(vec![(0, 0), (95_200, -34_200)]), Picture::own("vid"));
        // Not known yet: nothing is asked of the video's captions.
        assert_eq!(Picture::captioned(None, Some("vid"), false), None);
        assert_eq!(Picture::captioned(None, Some("vid"), true), None);
        // Waveform-first: both single-piece and multi-piece waveform-aligned videos stay
        // on timed record lyrics (NEVER discard ±2 ms waveform sync for ASR captions!).
        assert_eq!(Picture::captioned(Some(&whole), Some("vid"), false), None);
        assert_eq!(Picture::captioned(Some(&pieced), Some("vid"), false), None);
        // Untimed/missing record lyrics ARE rescued by video captions.
        assert_eq!(Picture::captioned(Some(&whole), Some("vid"), true), Some("vid"));
        assert_eq!(Picture::captioned(Some(&pieced), Some("vid"), true), Some("vid"));
        // Own-upload MVs may use video captions natively.
        assert_eq!(Picture::captioned(Some(&own), Some("vid"), false), Some("vid"));
        // Under the record's sound there is no video to time them to.
        assert_eq!(Picture::captioned(Some(&whole), None, true), None);
    }

    #[test]
    fn two_cuts_are_three_pieces() {
        let song = sound(1, 24 * PART);
        let (a, a_gone, b, b_gone) = (2580, 900, 7300, 1300);
        let video = [song[..a].to_vec(), song[a + a_gone..b].to_vec(), song[b + b_gone..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert!(fit.holds(), "{fit:?}");
        assert_eq!((fit.pieces.len(), fit.off.len()), (3, 2), "{fit:?}");
        assert_eq!((fit.pieces[0], fit.pieces[1].1, fit.pieces[2].1), ((0, 0), -18_000, -44_000));
        cut_is(&fit, 1, a, a_gone, 0);
        cut_is(&fit, 2, b, b_gone, 1);
        assert_eq!(fit.agreeing, 20, "{fit:?}");
    }

    #[test]
    fn a_scene_and_a_cut_are_both_found() {
        // A scene of 24 s in the first minute, and 30 s of the record left out later.
        let song = sound(1, 24 * PART);
        let (scene, begins, gone) = (2270, 6150, 1500);
        let video = [song[..scene].to_vec(), sound(3, 1200), song[scene..begins].to_vec(), song[begins + gone..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert!(fit.holds(), "{fit:?}");
        assert_eq!((fit.pieces.len(), fit.off.len()), (3, 1), "{fit:?}");
        assert_eq!((fit.pieces[0], fit.pieces[1].1, fit.pieces[2].1), ((0, 0), 24_000, -6_000));
        assert!(fit.pieces[1].0.abs_diff((scene * HOP_MS) as u32) <= 400, "{fit:?}");
        cut_is(&fit, 2, begins, gone, 0);
        // The picture steps over the scene, and the song over the cut.
        let p = Picture { off: fit.off.clone(), ..picture(fit.pieces) };
        assert_eq!((p.at(60_000), p.song_at(84_000)), (84_000, 60_000));
        assert_eq!(p.song_at(p.at(200_000)), 200_000);
    }

    #[test]
    fn a_chorus_heard_again_is_never_a_cut() {
        // A chorus of forty seconds, three times: each is also found a verse and a
        // chorus earlier in the video, as what comes after a cut would be.
        let chorus = sound(9, 4 * PART);
        let verses = [sound(1, 3 * PART), sound(2, 4 * PART), sound(3, 3 * PART), sound(4, 2 * PART)];
        let song = [verses[0].clone(), chorus.clone(), verses[1].clone(), chorus.clone(), verses[2].clone(), chorus.clone(), verses[3].clone()].concat();
        let fit = line_up(&song, &[sound(5, 512), song.clone()].concat()).unwrap();
        assert_eq!(fit.pieces, vec![(0, 512 * HOP_MS as i32)]);
        assert!(fit.off.is_empty() && fit.agreeing == fit.parts, "{fit:?}");
        // The video plays something else over the second verse, for as long: staying
        // put costs those parts, and a cut to the chorus heard before would skip
        // them. Still one piece, with only that verse missing.
        let video = [verses[0].clone(), chorus.clone(), sound(6, 4 * PART), chorus.clone(), verses[2].clone(), chorus.clone(), verses[3].clone()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 0)], "{fit:?}");
        let ms = |parts: usize| (parts * PART * HOP_MS) as u32;
        assert_eq!(fit.off, vec![(ms(7), ms(11))], "{fit:?}");
        // The same ten seconds over and over (a loop) is no cut either.
        let bar = sound(7, PART);
        let song = [sound(1, 4 * PART), bar.repeat(8), sound(2, 6 * PART)].concat();
        let fit = line_up(&song, &song).unwrap();
        assert_eq!(fit.pieces, vec![(0, 0)], "{fit:?}");
        assert!(fit.off.is_empty(), "{fit:?}");
    }

    #[test]
    fn only_an_old_note_with_a_long_stretch_missing_is_compared_again() {
        // As noobify noted a video that cuts a verse: one piece, the rest missing.
        let old = "aud vid 0:14000 !60000-339000 sure=90 len=305000";
        assert_eq!(due_again(old, "aud").map(|p| p.id), Some("vid".to_owned()));
        // Once compared it is marked, and never due again, whatever it says.
        let marked = note_of("aud", noted(old, "aud").unwrap().as_ref());
        assert!(marked.ends_with(" cuts=2") && due_again(&marked, "aud").is_none());
        assert_eq!(noted(&marked, "aud"), noted(old, "aud"));
        // Every other note stays as it is: nothing missing, a short stretch, none,
        // one for other audio, one from before the places were settled.
        for note in ["aud vid 0:14000 sure=90 len=305000", "aud vid 0:14000 60000:38000 sure=90 len=305000", "aud vid 0:14000 !60000-69999 sure=90 len=305000", "aud none", "other vid 0:14000 !60000-339000 sure=90 len=305000", "aud vid 0:140 !60000-339000"] {
            assert!(due_again(note, "aud").is_none(), "{note}");
        }
        // Only for the song playing, with its video showing, and never from the
        // checks kept for the songs played.
        let playing = Spend::Playing("spotify:track:x");
        assert!(looks_again(playing, true, 1));
        assert!(!looks_again(playing, true, 0) && !looks_again(playing, false, 40) && !looks_again(Spend::Listed, true, 40));
    }

    #[test]
    fn a_note_from_before_scenes_landed_is_compared_again_once() {
        // Cowboys as noted (cuts=1): whole parts off on the ten-second grid inside the
        // video, a scene two bars on, cuts back, and the tail past the video's end.
        let cowboys = "aud vid 0:3400 87200:3500 164800:8900 212100:3600 262800:-1700 !10000-100000 !110000-120000 !160000-190000 !200000-210000 !212100-217400 !250000-323500 sure=0 len=290000 cuts=1";
        let p = due_again(cowboys, "aud").expect("grid stretches inside the video");
        assert_eq!((p.id.as_str(), p.pieces.len(), p.off.len()), ("vid", 5, 6));
        // Runaway's: two pieces, grid stretches between them.
        assert!(due_again("aud vid 0:20941 197800:21008 !0-30000 !80000-120000 !460000-548000 sure=17 len=509000 cuts=1", "aud").is_some());
        // A clean one (nothing off), and one whose only stretches are cuts told to a
        // fifth of a second, or the tail past the video's end: never looked at again.
        for note in [
            "aud vid 0:6729 sure=83 len=200000 cuts=1",
            "aud vid 0:10822 198160:-24546 !162792-198160 !300000-339060 sure=83 len=280000 cuts=1",
            "aud vid 0:10822 !162792-198160 sure=83 len=290000 cuts=1",
            // (The tail on the grid, but its first ten seconds past the video's end.)
            "aud vid 0:5000 !190000-230000 sure=50 len=200000 cuts=1",
            // (Its length not known: where the video ends can't be told.)
            "aud vid 0:5000 !40000-50000 sure=50 len=0 cuts=1",
            "aud none",
            "other vid 0:3400 !10000-100000 sure=0 len=290000 cuts=1",
        ] {
            assert!(due_again(note, "aud").is_none(), "{note}");
        }
        // Compared again, it is noted "cuts=2", and never due again, whatever it says.
        let marked = note_of("aud", Some(&p));
        assert!(marked.ends_with(" cuts=2") && due_again(&marked, "aud").is_none(), "{marked}");
        assert_eq!(noted(&marked, "aud"), noted(cowboys, "aud"));
        assert!(due_again("aud vid 0:3400 !10000-100000 sure=0 len=290000 cuts=3", "aud").is_none());
        // A note without "cuts=" is as before: due with ten seconds or more off.
        assert!(due_again("aud vid 0:14000 !60000-339000 sure=90 len=305000", "aud").is_some());
        assert!(due_again("aud vid 0:14000 !60000-69999 sure=90 len=305000", "aud").is_none());
    }

    #[test]
    fn a_scene_on_one_part_two_bars_on_is_no_scene() {
        // Nine parts at a lead of 3.4 s; the tenth found only two bars (5.3 s) further
        // on, as a loop repeats, and nothing after it agrees at either place.
        let song = sound(1, 12 * PART);
        let video = [sound(5, 170), song[..9 * PART].to_vec(), sound(6, 265), song[9 * PART..10 * PART].to_vec(), sound(7, 2 * PART)].concat();
        let fit = line_up(&song, &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 3_400)], "{fit:?}");
        assert_eq!(fit.off, vec![(90_000, 120_000)], "{fit:?}");
        assert_eq!(fit.agreeing, 9, "{fit:?}");
    }

    #[test]
    fn a_scene_that_lands_is_kept_and_a_small_rise_is_no_blink() {
        // Runaway's: the place rises by 60 ms 226.4 s in, and stays there to the end.
        let song = sound(1, 30 * PART);
        let at = 22 * PART + 320;
        let video = [sound(5, 1053), song[..at].to_vec(), sound(6, 3), song[at..].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert_eq!(fit.pieces.len(), 2, "{fit:?}");
        assert_eq!((fit.pieces[0], fit.pieces[1].1), ((0, 21_060), 21_120), "{fit:?}");
        assert!(fit.pieces[1].0.abs_diff(226_400) <= 400, "{fit:?}");
        assert!(fit.off.is_empty(), "{fit:?}");
        // Over the rise the song holds for 60 ms and carries on: placed all along.
        let p = Picture { off: fit.off.clone(), ..picture(fit.pieces.clone()) };
        let rise = fit.pieces[1].0 + 21_060;
        for v in (rise - 200..rise + 300).step_by(10) {
            assert!(matches!(p.song_at_checked(v, 600_000), SongPlace::At(_)), "{v}");
        }
        // Cowboys' 100 ms at 87.2 s: no "scene" blink either.
        let cowboys = picture(vec![(0, 3_400), (87_200, 3_500)]);
        for v in 90_500..90_800 {
            assert!(matches!(cowboys.song_at_checked(v, 323_500), SongPlace::At(_)), "{v}");
        }
        assert_eq!(cowboys.song_at_checked(90_650, 323_500), SongPlace::At(87_200));
        assert_eq!(cowboys.song_at_checked(90_800, 323_500), SongPlace::At(87_300));
        // A scene of two seconds or more still unplaces the words.
        let scene = picture(vec![(0, 3_400), (87_200, 5_400)]);
        assert_eq!(scene.song_at_checked(91_000, 323_500), SongPlace::Unplaced(UnplacedKind::Scene));
    }

    /// The three songs' parts as traced (`--match --trace` on 05737f1): the song, its
    /// parts' scores at their pieces' places, its pieces, and its video's length (ms).
    const TRACED: [(&str, &str, &[(u32, i32)], u32); 3] = [
        (
            "Cowboys",
            "0:0.69 1:0.47! 2:0.18! 3:0.44! 4:0.48! 5:0.20! 6:0.10! 7:0.00! 8:0.00! 9:0.42! 10:0.66 11:0.48! 12:0.68 13:0.53 14:0.52 15:0.54 16:0.34! 17:0.31! 18:0.46! 19:0.59 20:0.36! 21:0.33c! 22:0.58 23:0.61 24:0.54 25:0.47! 26:0.36! 27:0.37! 28:0.03! 29:0.00! 30:0.00! 31:0.00!",
            &[(0, 3400), (87_200, 3500), (164_800, 8900), (218_100, 3600)],
            290_000,
        ),
        ("God's Plan", "0:0.52 1:0.82 2:0.77 3:0.72 4:0.80 5:0.62 6:0.56 7:0.58 8:0.35! 9:0.60 10:0.82 11:0.84 12:0.66 13:0.73 14:0.42! 15:0.42! 16:0.65 17:0.80 18:0.61", &[(0, 107_206)], 357_000),
        (
            "Runaway",
            "0:0.05! 1:0.17! 2:0.31! 3:0.75 4:0.33! 5:0.53 6:0.43! 7:0.71 8:0.78 9:0.81 10:0.63 11:0.45! 12:0.54 13:0.45! 14:0.45! 15:0.53 16:0.76 17:0.76 18:0.80 19:0.55 20:0.35! 21:0.40! 22:0.17! 23:0.44! 24:0.52 25:0.74 26:0.90 27:0.80 28:0.39! 29:0.43! 30:0.36! 31:0.47! 32:0.46! 33:0.74 34:0.74 35:0.90 36:0.97 37:0.71 38:0.50 39:0.42! 40:0.24! 41:0.52 42:0.64 43:0.78 44:0.86 45:0.53 46:0.05! 47:0.01! 48:0.13! 49:0.00! 50:0.00! 51:0.00! 52:0.00! 53:0.00!",
            &[(0, 21_058), (226_400, 21_120)],
            509_000,
        ),
    ];

    /// A traced song's parts that don't agree, as `held` sorts them: (unsure, off).
    fn traced(scores: &str, pieces: &[(u32, i32)], len_ms: u32) -> (Vec<usize>, Vec<usize>) {
        let (mut unsure, mut off) = (Vec::new(), Vec::new());
        for (k, word) in scores.split_whitespace().enumerate() {
            let score: f32 = word.split_once(':').unwrap().1.trim_end_matches(['!', 'c']).parse().unwrap();
            let agrees = !word.ends_with('!');
            assert_eq!(agrees, score >= SAME, "{word}");
            let to = (k as u32 + 1) * 10_000;
            let lag = pieces.iter().rev().find(|(from, _)| *from < to).unwrap().1;
            let inside = to as i64 + lag as i64 <= len_ms as i64;
            if agrees {
                continue;
            }
            if held(score, true, agrees, inside) { unsure.push(k) } else { off.push(k) }
        }
        (unsure, off)
    }

    #[test]
    fn verses_under_another_vocal_are_unsure_and_film_stays_off() {
        let [cowboys, gods_plan, runaway] = TRACED.map(|(_, scores, pieces, len)| traced(scores, pieces, len));
        // Cowboys: its verses, the same beat under another vocal (0.31 to 0.48), are
        // unsure, and its words lit there; what the video doesn't have (2, 5, and 6 to
        // 8: 0.20 and under), and the tail past its end, stay off.
        assert_eq!(cowboys.0, [1, 3, 4, 9, 11, 16, 17, 18, 20, 21, 25, 26, 27]);
        assert_eq!(cowboys.1, [2, 5, 6, 7, 8, 28, 29, 30, 31]);
        // God's Plan: 8, 14 and 15 (talk over the song, at its own place).
        assert_eq!(gods_plan, (vec![8, 14, 15], vec![]));
        // Runaway: its tail (46 to 53) and its film (0, 1, 22, 40) stay off.
        assert_eq!(runaway.1, [0, 1, 22, 40, 46, 47, 48, 49, 50, 51, 52, 53]);
        assert_eq!(runaway.0, [2, 4, 6, 11, 13, 14, 20, 21, 23, 28, 29, 30, 31, 32, 39]);
        // As a picture: the words are lit over Cowboys' first verse, not over 60-90 s;
        // and its sound stays the video's own, as it was.
        let stretches = |parts: &[usize]| joined(&parts.iter().map(|&k| (k as u32 * 10_000, (k as u32 + 1) * 10_000)).collect::<Vec<_>>(), &[]);
        let p = Picture { off: stretches(&cowboys.1), unsure: stretches(&cowboys.0), sure: 0, len_ms: 290_000, ..picture(TRACED[0].2.to_vec()) };
        assert!(p.shows(15_000) && p.shows(45_000) && !p.shows(75_000) && !p.shows(300_000));
        assert_eq!(p.song_at_checked(15_000 + 3_400, 323_500), SongPlace::At(15_000));
        assert_eq!(p.song_at_checked(75_000 + 3_400, 323_500), SongPlace::Unplaced(UnplacedKind::Cut));
        assert!(!p.clean());
        let gp = Picture { unsure: stretches(&gods_plan.0), sure: 100, ..picture(vec![(0, 107_206)]) };
        assert!(gp.shows(85_000) && gp.shows(150_000) && !gp.clean());
    }

    #[test]
    fn a_part_partly_there_is_unsure_and_one_missing_is_off() {
        // The record behind 3.4 s; part 3 with something else over it, part 7 not
        // there at all, and the video ending a fifth into part 10.
        let song = sound(1, 12 * PART);
        let (over, other) = (sound(8, PART), sound(9, PART));
        let mixed: Vec<f32> = (0..PART).map(|i| 0.6 * song[3 * PART + i] + 0.8 * over[i]).collect();
        let video = [sound(5, 170), song[..3 * PART].to_vec(), mixed, song[4 * PART..7 * PART].to_vec(), other, song[8 * PART..10 * PART + PART / 5].to_vec()].concat();
        let fit = line_up(&song, &video).unwrap();
        assert_eq!(fit.pieces, vec![(0, 3_400)], "{fit:?}");
        let score = |k: usize| fit.scored[k].score;
        assert!((HELD..SAME).contains(&score(3)) && fit.scored[3].held, "{fit:?}");
        assert!(score(7) < HELD && !fit.scored[7].held, "{fit:?}");
        // (Part 10, a fifth of it in the video, is no part held: the tail is off.)
        assert!(!fit.scored[10].held && !fit.scored[10].agrees, "{fit:?}");
        assert_eq!(fit.unsure, vec![(30_000, 40_000)], "{fit:?}");
        assert_eq!(fit.off, vec![(70_000, 80_000), (100_000, 120_000)], "{fit:?}");
        assert_eq!(fit.agreeing, 8, "{fit:?}");
        assert!(fit.holds() && !fit.clean(), "{fit:?}");
        assert!(part_scores(&fit.scored, &fit.pieces).contains(" 3:") && part_scores(&fit.scored, &fit.pieces).contains("? "));
        // The words carry on over part 3 under the video's own sound, not over part 7.
        let p = Picture { off: fit.off.clone(), unsure: fit.unsure.clone(), ..picture(fit.pieces.clone()) };
        assert_eq!(p.song_at_checked(35_000 + 3_400, 120_000), SongPlace::At(35_000));
        assert_eq!(p.song_at_checked(75_000 + 3_400, 120_000), SongPlace::Unplaced(UnplacedKind::Cut));
    }

    #[test]
    fn unsure_stretches_round_trip_and_never_make_a_picture_clean() {
        let p = Picture { off: vec![(280_000, 323_500)], unsure: vec![(10_000, 20_000), (30_000, 50_000)], ..picture(vec![(0, 3_400)]) };
        let note = note_of("aud", Some(&p));
        assert_eq!(note, "aud vid 0:3400 !280000-323500 ?10000-20000 ?30000-50000 sure=90 len=200000 cuts=2");
        assert_eq!(noted(&note, "aud"), Some(Some(p.clone())));
        // Marked: never compared again, so it doesn't loop.
        assert!(due_again(&note, "aud").is_none());
        // A bad stretch is a bad note, as with "!".
        assert!(noted("aud vid 0:3400 ?10000 sure=90 len=200000 cuts=2", "aud").is_none());
        // Unsure alone keeps the record's sound from a picture that would be clean
        // without it.
        let whole = picture(vec![(0, 3_400)]);
        assert!(whole.clean());
        let held = Picture { unsure: vec![(10_000, 20_000)], ..whole.clone() };
        assert!(!held.clean() && held.shows(15_000));
        let fit = Fit { pieces: vec![(0, 3_400)], parts: 10, agreeing: 9, off: Vec::new(), unsure: vec![(10_000, 20_000)], sure: 1.0, scored: Vec::new() };
        assert!(fit.holds() && !fit.clean());
        assert!(Fit { unsure: Vec::new(), ..fit }.clean());
    }

    #[test]
    fn a_note_compared_again_gets_its_cut() {
        // The record, and its video with 34.2 s left out a minute in.
        let song = music(21, 150.0);
        let (begins, gone) = (61 * RATE, RATE * 342 / 10);
        let video = [copied(&song[..begins], 22), copied(&song[begins + gone..], 23)].concat();
        let old = Picture { off: vec![(60_000, 150_000)], ..picture(vec![(0, 0)]) };
        let mut asked = Vec::new();
        let mut fetch = |id: &str| {
            asked.push(id.to_owned());
            Fetched::Sound(video.clone())
        };
        let found = compared_again(&old, &song, &mut fetch, &mut |_| {}).unwrap();
        // Its one video's sound, once.
        assert_eq!(asked, ["vid"]);
        assert_eq!((found.id.as_str(), found.pieces.len(), found.off.len()), ("vid", 2, 1), "{found:?}");
        assert!(found.pieces[0].1.abs() <= 2 && (found.pieces[1].1 + 34_200).abs() <= 2, "{found:?}");
        assert!(found.off[0].0.abs_diff(61_000) <= 400 && found.off[0].1.abs_diff(95_200) <= 400, "{found:?}");
        assert_eq!(found.len_ms, 150_000 - 34_200);
        assert!(found.pieced() && !old.pieced());
        // Under the video's own sound the words were unplaced from the cut on, and
        // are placed to the end now.
        assert!(unplaced(&old, true, old.song_at(100_000)) && !unplaced(&found, true, found.song_at(100_000)));
        assert!(found.song_at(100_000).abs_diff(134_200) <= 2);
        // Never under the record's sound, nor for a video's own upload.
        assert!(!unplaced(&old, false, 100_000) && !unplaced(&Picture::own("vid"), true, 100_000));
        // Not fetched now: nothing to note, so it is left for another day.
        assert_eq!(compared_again(&old, &song, &mut |_| Fetched::Failed, &mut |_| {}), None);
        // Gone, a still, or another sound altogether: its place stays as it was noted
        // (and is marked), never "no video".
        assert_eq!(compared_again(&old, &song, &mut |_| Fetched::Gone, &mut |_| {}), Some(old.clone()));
        assert_eq!(compared_again(&old, &song, &mut |_| Fetched::Sound(Vec::new()), &mut |_| {}), Some(old.clone()));
        assert_eq!(compared_again(&old, &song, &mut |_| Fetched::Sound(music(24, 120.0)), &mut |_| {}), Some(old.clone()));
    }

    #[test]
    fn a_note_is_read_back_as_it_was_written() {
        let picture = Picture { id: "hsm4poTWjMs".into(), ..picture(vec![(0, 13_980), (85_400, 38_220)]) };
        assert_eq!(noted(&note_of("-tmSSWl-ZoA", Some(&picture)), "-tmSSWl-ZoA"), Some(Some(picture.clone())));
        assert_eq!(noted(&note_of("-tmSSWl-ZoA", None), "-tmSSWl-ZoA"), Some(None));
        // Noted for other audio than the song has now: not known.
        assert_eq!(noted(&note_of("-tmSSWl-ZoA", Some(&picture)), "0duGMG-_0zw"), None);
        assert_eq!(noted("", "-tmSSWl-ZoA"), None);
    }

    #[test]
    fn a_still_cover_is_not_a_moving_picture() {
        let streams = |plain: f64| serde_json::json!([
            { "height": 90, "vcodec": "none", "vbr": 0 },
            { "height": 360, "vcodec": "avc1.4D401E", "vbr": 12.4 },
            { "height": 720, "vcodec": "avc1.4D4020", "vbr": plain * 3.0 },
            { "height": 720, "vcodec": "avc1.4D4020", "vbr": plain },
            { "height": 720, "vcodec": "vp09.00.40.08", "vbr": 835.1 },
            { "height": 1080, "vcodec": "avc1.64002A", "vbr": 4000.0 },
        ]);
        assert!(!moving(&streams(112.7)));
        assert!(moving(&streams(1003.8)));
        // Not said: not held against it.
        assert!(moving(&serde_json::json!([])));
    }

    /// Made-up music, `secs` long at `RATE`: hits of decaying noise every 60 to 310 ms,
    /// each its own loudness, as drums and syllables come. Different for every `seed`.
    fn music(seed: u64, secs: f32) -> Vec<f32> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32
        };
        let n = (secs * RATE as f32) as usize;
        let mut out = vec![0.0f32; n];
        let mut at = 0;
        while at < n {
            let (mut level, fade) = (0.1 + 0.9 * next(), 0.9990 - 0.004 * next());
            for s in out.iter_mut().skip(at).take(RATE / 4) {
                *s += level * (next() * 2.0 - 1.0);
                level *= fade;
            }
            at += (RATE as f32 * (0.06 + 0.25 * next())) as usize;
        }
        out
    }

    /// `sound` as another copy of it comes: its highs softened (another encoding),
    /// a little quieter, with a hiss of its own.
    fn copied(sound: &[f32], seed: u64) -> Vec<f32> {
        let hiss = music(seed, sound.len() as f32 / RATE as f32);
        (0..sound.len()).map(|i| 0.8 * (sound[i] + sound[i.saturating_sub(1)] + sound[i.saturating_sub(2)]) / 3.0 + 0.02 * hiss[i]).collect()
    }

    fn silence(ms: usize) -> Vec<f32> {
        vec![0.0; ms * RATE / 1000]
    }

    #[test]
    fn a_known_lead_is_recovered_to_the_ms() {
        let song = music(1, 150.0);
        // An intro of 7.783 s (Tailor Swif's is about that), then the record.
        let video = [music(2, 7.783), copied(&song, 3), music(4, 20.0)].concat();
        let fit = align(&song, &video).unwrap();
        assert_eq!(fit.pieces.len(), 1, "{fit:?}");
        assert!(fit.pieces[0].1.abs_diff(7783) <= 2, "{fit:?}");
        assert!(fit.holds() && fit.sure >= 0.9, "{fit:?}");
        // The record lines up behind an intro of the video's own: the record's sound
        // plays under it, the picture starting after the intro.
        assert!(fit.clean(), "{fit:?}");
        // Behind a breath of silence it is the record's own edit, played under it.
        let video = [silence(1234), copied(&song, 5)].concat();
        let fit = align(&song, &video).unwrap();
        assert!(fit.pieces[0].1.abs_diff(1234) <= 2 && fit.clean(), "{fit:?}");
        // And a video that starts a moment into the song.
        let fit = align(&song, &copied(&song, 6)[RATE * 437 / 1000..]).unwrap();
        assert!((fit.pieces[0].1 + 437).abs() <= 2, "{fit:?}");
        assert!(fit.clean(), "{fit:?}");
    }

    /// How long an intro a video may open with under the record's sound (`LEAD_MS`)
    /// and how far a nudge goes (`NUDGE_MAX_MS`) are each their own: the intro let in
    /// is half a minute, the nudge stays three seconds.
    #[test]
    fn the_intro_let_in_is_apart_from_the_nudge() {
        assert_eq!(NUDGE_MAX_MS, 3000);
        assert_eq!(LEAD_MS, 30_000);
        assert!(clean(&[(0, 7_783)], &[], &[], 1.0) && clean(&[(0, 29_500)], &[], &[], 1.0) && clean(&[(0, -900)], &[], &[], 1.0));
        assert!(!clean(&[(0, 31_000)], &[], &[], 1.0) && !clean(&[(0, -1_100)], &[], &[], 1.0));
        // (Nor is anything else of it relaxed: a scene, a cut verse, a rough place.)
        assert!(!clean(&[(0, 5_000), (60_000, 80_000)], &[], &[], 1.0) && !clean(&[(0, 5_000)], &[(10_000, 20_000)], &[], 1.0) && !clean(&[(0, 5_000)], &[], &[], 0.5));
        assert_eq!(Choice::default().nudged(10_000).nudge_ms, 3000);
        assert_eq!(Choice::default().nudged(-10_000).nudge_ms, -3000);
    }

    #[test]
    fn a_scene_is_stepped_over_to_the_ms() {
        let song = music(7, 160.0);
        let cut = 70 * RATE + RATE / 3;
        let video = [silence(500), copied(&song[..cut], 8), music(9, 21.111), copied(&song[cut..], 10)].concat();
        let fit = align(&song, &video).unwrap();
        assert_eq!(fit.pieces.len(), 2, "{fit:?}");
        assert!(fit.pieces[0].1.abs_diff(500) <= 2 && fit.pieces[1].1.abs_diff(21_611) <= 2, "{fit:?}");
        assert!(fit.holds() && !fit.clean(), "{fit:?}");
    }

    #[test]
    fn part_scores_are_one_line_of_numbers() {
        let p = |score: f32, sounding: bool, agrees: bool, cut: bool| PartScore { score, sounding, agrees, cut, held: false };
        let scored = [p(0.824, true, true, false), p(0.415, true, false, false), p(0.0, false, false, false), p(0.3, true, false, true), p(0.61, true, true, true)];
        let line = part_scores(&scored, &[(0, 3400), (87_200, 3500), (262_800, -1700)]);
        assert_eq!(line, "parts: 0:0.82 1:0.41! 2:- 3:0.30c! 4:0.61c (lag ms per piece: 0@3400 87200@3500 262800@-1700)");
        assert!(!line.contains('\n'));
        assert_eq!(part_scores(&[], &[]), "parts:  (lag ms per piece: )");
    }

    #[test]
    fn part_scores_follow_what_line_up_counted() {
        let song = music(11, 60.0);
        // The record behind half a second of lead: every part agrees, well over SAME.
        let mut video = vec![0.0; RATE / 2];
        video.extend(copied(&song, 5));
        let fit = align(&song, &video).unwrap();
        assert_eq!(fit.scored.len(), 6, "{fit:?}");
        assert_eq!(fit.scored.iter().filter(|p| p.agrees).count(), fit.agreeing, "{fit:?}");
        assert!(fit.scored.iter().all(|p| p.sounding && p.agrees && !p.cut && p.score >= SAME), "{fit:?}");
        // Another recording: nothing agrees, and each sounding part's score is under SAME.
        let fit = align(&song, &music(12, 70.0)).unwrap();
        assert!(fit.scored.iter().all(|p| !p.agrees && p.score < SAME), "{fit:?}");
    }

    #[test]
    fn noise_is_not_sure_of_anything() {
        let song = music(11, 120.0);
        // Another recording altogether: no video of this song.
        let fit = align(&song, &music(12, 140.0)).unwrap();
        assert!(!fit.holds(), "{fit:?}");
        // Settled against noise where the coarse outline put it: nothing agrees.
        let (s, v) = (outline(&song, FINE_MS), outline(&music(13, 120.0), FINE_MS));
        let (_, sure) = settle(&s, &v, &[(0, s.len())], 0);
        assert!(sure < 0.34, "{sure}");
        // And against itself, sure.
        let (lag, sure) = settle(&s, &outline(&copied(&song, 14), FINE_MS), &[(0, s.len())], 20);
        assert!(lag.abs() <= 2 && sure >= 0.99, "{lag} {sure}");
    }

    #[test]
    fn the_song_is_found_back_from_the_video() {
        let p = picture(vec![(0, 7_800), (60_000, 30_000)]);
        // The intro is the song's start; the song runs on; the scene holds its place.
        assert_eq!((p.song_at(3_000), p.song_at(17_800), p.song_at(70_000), p.song_at(85_000)), (0, 10_000, 60_000, 60_000));
        assert_eq!(p.song_at(p.at(100_000)), 100_000);
        assert_eq!(p.song_at(p.at(42_000)), 42_000);
    }

    #[test]
    fn a_choice_counts_for_the_audio_it_was_made_against() {
        let c = Choice { nudge_ms: -150, sound: Sound::Video };
        let note = choice_note("aud", c);
        assert_eq!(read_choice(&note, Some("aud")), c);
        // Another version of the song now: the nudge goes, the sound chosen stays.
        assert_eq!(read_choice(&note, Some("other")), Choice { nudge_ms: 0, sound: Sound::Video });
        assert_eq!(read_choice("", None), Choice::default());
    }

    #[test]
    fn a_nudge_goes_no_further_than_three_seconds() {
        assert_eq!(Choice::default().nudged(2_950).nudged(250).nudge_ms, NUDGE_MAX_MS);
        assert_eq!(Choice::default().nudged(-99_999).nudge_ms, -NUDGE_MAX_MS);
        assert_eq!(Choice { nudge_ms: i32::MAX, sound: Sound::Song }.nudged(50), Choice { nudge_ms: NUDGE_MAX_MS, sound: Sound::Song });
        // An older noobify's note with a nudge grown huge, even past what fits.
        assert_eq!(read_choice("aud 250000 auto", Some("aud")).nudge_ms, NUDGE_MAX_MS);
        assert_eq!(read_choice("aud -99999999999 song", Some("aud")), Choice { nudge_ms: -NUDGE_MAX_MS, sound: Sound::Song });
        assert_eq!(choice_note("aud", Choice { nudge_ms: 7_000, sound: Sound::Auto }), "aud 3000 auto");
    }

    #[test]
    fn choices_are_kept_in_the_profile_and_old_ones_taken_in() {
        let dir = crate::store::test_run().join("choices-kept");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("video-choices.json");
        let old = dir.join("key.sync");
        std::fs::write(&old, "aud -150 video\n").unwrap();
        let mut notes = read_notes(&file);
        assert!(notes.is_empty());
        // Read once: the ".sync" moves into the profile's file, and goes.
        assert_eq!(note_of_song(&file, &mut notes, "deezer:1", Some(&old)).as_deref(), Some("aud -150 video"));
        assert!(!old.exists());
        assert_eq!(read_notes(&file), vec![("deezer:1".to_owned(), "aud -150 video".to_owned())]);
        // From then on it is the profile's that counts, with or without a ".sync".
        let mut again = read_notes(&file);
        assert_eq!(note_of_song(&file, &mut again, "deezer:1", None).as_deref(), Some("aud -150 video"));
        assert_eq!(read_choice("aud -150 video", Some("aud")), Choice { nudge_ms: -150, sound: Sound::Video });
        // A song with nothing set has no note.
        assert_eq!(note_of_song(&file, &mut again, "deezer:2", Some(&dir.join("none.sync"))), None);
        // Written, changed and let go of.
        note_down(&mut again, "deezer:2", Some(choice_note("aud2", Choice { nudge_ms: 100, sound: Sound::Auto })));
        note_down(&mut again, "deezer:1", Some(choice_note("aud", Choice { nudge_ms: 0, sound: Sound::Song })));
        save_notes(&file, &again).unwrap();
        assert_eq!(read_notes(&file), vec![("deezer:2".to_owned(), "aud2 100 auto".to_owned()), ("deezer:1".to_owned(), "aud 0 song".to_owned())]);
        note_down(&mut again, "deezer:2", None);
        assert_eq!(again, vec![("deezer:1".to_owned(), "aud 0 song".to_owned())]);
        // A song with no audio matched: its sound stays chosen, its nudge counts for nothing.
        assert_eq!(read_choice(&choice_note("-", Choice { nudge_ms: 300, sound: Sound::Video }), None), Choice { nudge_ms: 0, sound: Sound::Video });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_latest_songs_choices_are_kept() {
        let mut notes = Vec::new();
        for k in 0..KEPT_CHOICES + 5 {
            note_down(&mut notes, &format!("deezer:{k}"), Some("aud 50 auto".into()));
        }
        assert_eq!(notes.len(), KEPT_CHOICES);
        assert_eq!(notes[0].0, "deezer:5", "the oldest went first");
        // Chosen again, a song becomes the latest, and the oldest left goes next.
        note_down(&mut notes, "deezer:5", Some("aud 100 auto".into()));
        note_down(&mut notes, "deezer:new", Some("aud 0 song".into()));
        assert_eq!((notes.len(), notes[0].0.as_str()), (KEPT_CHOICES, "deezer:7"));
        assert_eq!(notes[KEPT_CHOICES - 2], ("deezer:5".to_owned(), "aud 100 auto".to_owned()));
    }

    /// Whose sound goes with a video: the song's own Sync choice first, then Settings'
    /// "Music video audio", then Auto. Auto, for a song Spotify streams under a video
    /// that lines up cleanly, plays the record (its copy lined up with the video, in
    /// place of the stream) when that copy is here, and the video's own when it isn't.
    #[test]
    fn a_songs_choice_comes_before_music_video_audio_and_auto() {
        let with = |sound| Choice { sound, ..Choice::default() };
        // A song's own choice holds whatever Settings say.
        for global in [MvAudio::Auto, MvAudio::Studio, MvAudio::Video] {
            assert_eq!(sound_chosen(with(Sound::Song), global), Sound::Song);
            assert_eq!(sound_chosen(with(Sound::Video), global), Sound::Video);
        }
        // Left to Auto, a song follows Settings; Settings left to Auto, it is Auto.
        assert_eq!(sound_chosen(with(Sound::Auto), MvAudio::Studio), Sound::Song);
        assert_eq!(sound_chosen(with(Sound::Auto), MvAudio::Video), Sound::Video);
        assert_eq!(sound_chosen(with(Sound::Auto), MvAudio::Auto), Sound::Auto);
        assert_eq!(MvAudio::default(), MvAudio::Auto);

        let clean = Picture { sure: 100, ..picture(vec![(0, 900)]) };
        let rough = picture(vec![(0, 31_000)]);
        // A clean video: the record under it, on Auto.
        assert!(clean.clean() && !own_sound(&clean, Sound::Auto));
        // A video with a long intro or cuts goes with its own sound on Auto.
        assert!(own_sound(&rough, Sound::Auto));
        // "Always studio" and "Always video" (or a song's own choice) hold.
        assert!(!own_sound(&clean, sound_chosen(with(Sound::Auto), MvAudio::Studio)));
        assert!(!own_sound(&rough, sound_chosen(with(Sound::Auto), MvAudio::Studio)));
        assert!(own_sound(&clean, sound_chosen(with(Sound::Auto), MvAudio::Video)));
        assert!(!own_sound(&clean, sound_chosen(with(Sound::Song), MvAudio::Video)));
        assert!(own_sound(&clean, sound_chosen(with(Sound::Video), MvAudio::Studio)));
        // The video's own upload is its own sound, whatever is set.
        assert!(!own_sound(&Picture::own("vid"), sound_chosen(with(Sound::Auto), MvAudio::Video)));
        // Settings keep it, and an older config without it reads as Auto.
        let kept: MvAudio = serde_json::from_str(&serde_json::to_string(&MvAudio::Video).unwrap()).unwrap();
        assert_eq!(kept, MvAudio::Video);
    }

    #[test]
    fn a_rough_place_plays_with_the_videos_own_sound() {
        let track = Track { uri: "deezer:1".into(), ..Default::default() };
        let clean = Picture { sure: 100, ..picture(vec![(0, 900)]) };
        assert!(clean.clean() && !plays_own_sound(&track, &clean, Choice::default()));
        for rough in [Picture { sure: 50, ..clean.clone() }, picture(vec![(0, 31_000)]), Picture { off: vec![(10_000, 20_000)], ..clean.clone() }] {
            assert!(plays_own_sound(&track, &rough, Choice::default()), "{rough:?}");
            assert!(!plays_own_sound(&track, &rough, Choice { sound: Sound::Song, ..Choice::default() }));
        }
        assert!(plays_own_sound(&track, &clean, Choice { sound: Sound::Video, ..Choice::default() }));
        // A song that is the video's own upload plays nothing else.
        assert!(!plays_own_sound(&track, &Picture::own("vid"), Choice { sound: Sound::Video, ..Choice::default() }));
    }

    /// A song with its video shown starts once its sound is ready and its video's first
    /// pictures are here; a video still on its way holds it `WAIT` at most, and a song
    /// with none, or whose video failed, isn't held at all.
    #[test]
    fn a_song_waits_a_moment_at_most_for_its_video() {
        let ms = Duration::from_millis;
        for coming in [Coming::Nothing, Coming::Here, Coming::Failed] {
            assert!(may_start(coming, Duration::ZERO), "{coming:?}");
        }
        assert!(!may_start(Coming::Arriving, Duration::ZERO));
        assert!(!may_start(Coming::Arriving, ms(1499)));
        assert!(may_start(Coming::Arriving, WAIT));
        assert!(may_start(Coming::Arriving, ms(5000)));
    }

    /// The next song's video is fetched in the last 20 s of a song that has played a
    /// while, never for a song of unknown length or one only just started.
    #[test]
    fn the_next_video_is_fetched_near_the_end() {
        assert!(!fetch_ahead(60_000, 240_000));
        assert!(!fetch_ahead(219_000, 240_000));
        assert!(fetch_ahead(220_000, 240_000));
        assert!(fetch_ahead(239_900, 240_000));
        assert!(fetch_ahead(250_000, 240_000));
        assert!(!fetch_ahead(5_000, 15_000), "a short song only just started");
        assert!(fetch_ahead(10_000, 15_000));
        assert!(!fetch_ahead(100_000, 0), "its length not known");
    }

    /// A decoder started while the sound plays starts ahead of it by its start-up time,
    /// so its first picture is in step; with the sound still, where it is wanted.
    #[test]
    fn a_decoder_starts_where_the_sound_will_be() {
        assert_eq!(start_at(5000, None, 600), 5000);
        assert_eq!(start_at(3000, Some(3400), 600), 3400 + 660);
        // (Jumped to: from there, ahead as much.)
        assert_eq!(start_at(90_000, Some(89_990), 400), 90_000 + 460);
        // A start-up measured absurdly is kept within reason.
        assert_eq!(start_at(0, Some(1000), 0), 1000 + 160);
        assert_eq!(start_at(0, Some(1000), 60_000), 1000 + 1560);
    }

    /// The first picture after a start is shown once one is in step, not while the
    /// decoder races up to the sound; on a PC too slow to catch up, after two seconds.
    #[test]
    fn the_first_picture_waits_to_be_in_step() {
        assert!(in_step(0, Duration::ZERO));
        assert!(in_step(IN_STEP_MS, Duration::ZERO));
        assert!(!in_step(864, Duration::from_millis(300)));
        assert!(in_step(864, Duration::from_secs(2)));
    }

    #[test]
    fn youtube_names_what_an_upload_is() {
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_OMV"), Kind::Video);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_ATV"), Kind::Record);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_UGC"), Kind::Other);
    }

    /// Switching sound carries on from the same place: the video's clock under the
    /// record (as nudged) is where its own sound takes over, and back again, the record
    /// carries on where the video's sound left it, the nudge counted both ways.
    #[test]
    fn a_switch_of_sound_carries_on_from_the_same_place() {
        let picture = Picture { id: "v".into(), pieces: vec![(0, 12_000), (60_000, 15_000)], off: Vec::new(), unsure: Vec::new(), sure: 100, len_ms: 240_000, own: false };
        for nudge in [0, 150, -150, 2_000] {
            let choice = Choice { nudge_ms: nudge, sound: Sound::Auto };
            for song in [5_000u32, 30_000, 59_000, 61_000, 120_000] {
                let video = video_clock(&picture, choice, song);
                assert_eq!(video as i64, (picture.at(song) as i64 - nudge as i64).max(0), "{song} {nudge}");
                assert_eq!(song_clock(&picture, choice, video), song, "back from {video} ({nudge})");
            }
        }
        // The video's intro, before the record begins: the record's start.
        assert_eq!(song_clock(&picture, Choice::default(), 4_000), 0);
    }

    /// `Picture::song_at_checked` classifies Intro, Scene, Cut (`off`), and Outro past
    /// `song_len_ms + 1500` as `Unplaced`, while returning exact `At(song_ms)` elsewhere.
    #[test]
    fn song_at_checked_classifies_intro_scene_cut_and_outro() {
        let p = Picture {
            off: vec![(100_000, 115_000)],
            ..picture(vec![(0, 12_000), (60_000, 32_000)])
        };
        let song_len = 180_000;
        // Intro: video_ms < 0 + 12_000.
        assert_eq!(p.song_at_checked(0, song_len), SongPlace::Unplaced(UnplacedKind::Intro));
        assert_eq!(p.song_at_checked(11_999, song_len), SongPlace::Unplaced(UnplacedKind::Intro));
        assert_eq!(p.song_at_checked(12_000, song_len), SongPlace::At(0));
        // Song running in piece 0 up to 59_999 ms (video 71_999).
        assert_eq!(p.song_at_checked(71_999, song_len), SongPlace::At(59_999));
        // Mid-song scene: [60_000 + 12_000 = 72_000, 60_000 + 32_000 = 92_000).
        assert_eq!(p.song_at_checked(72_000, song_len), SongPlace::Unplaced(UnplacedKind::Scene));
        assert_eq!(p.song_at_checked(85_000, song_len), SongPlace::Unplaced(UnplacedKind::Scene));
        assert_eq!(p.song_at_checked(91_999, song_len), SongPlace::Unplaced(UnplacedKind::Scene));
        // Piece 1 resumes at video 92_000 -> song 60_000.
        assert_eq!(p.song_at_checked(92_000, song_len), SongPlace::At(60_000));
        // Cut / off stretch: song [100_000, 115_000) -> video [132_000, 147_000).
        assert_eq!(p.song_at_checked(131_999, song_len), SongPlace::At(99_999));
        assert_eq!(p.song_at_checked(132_000, song_len), SongPlace::Unplaced(UnplacedKind::Cut));
        assert_eq!(p.song_at_checked(146_999, song_len), SongPlace::Unplaced(UnplacedKind::Cut));
        assert_eq!(p.song_at_checked(147_000, song_len), SongPlace::At(115_000));
        // Outro: song > song_len_ms + 1500 (181_500 -> video 213_500).
        assert_eq!(p.song_at_checked(213_500, song_len), SongPlace::At(181_500));
        assert_eq!(p.song_at_checked(213_501, song_len), SongPlace::Unplaced(UnplacedKind::Outro));
        assert_eq!(p.song_at_checked(240_000, song_len), SongPlace::Unplaced(UnplacedKind::Outro));
        // Unknown song length (0): never triggers Outro.
        assert_eq!(p.song_at_checked(240_000, 0), SongPlace::At(208_000));
    }

    /// Short cuts (2 s, 5 s, 8 s) are detected cleanly by `line_up` as cuts with an `off`
    /// stretch (never emitted as a lag-decreasing scene piece), and mapped strictly
    /// monotonically by `song_at_checked` without teleporting lyrics early.
    #[test]
    fn line_up_detects_short_cuts_two_five_and_eight_seconds_monotonically() {
        let song = song();
        let begins = 3100usize; // 62.0 s into the 180 s song
        for secs in [2usize, 5, 8] {
            let gone = secs * 1000 / HOP_MS;
            let video = [song[..begins].to_vec(), song[begins + gone..].to_vec()].concat();
            let fit = line_up(&song, &video).unwrap();
            assert!(fit.holds(), "{secs}s cut did not hold: {fit:?}");
            assert_eq!((fit.pieces.len(), fit.off.len()), (2, 1), "{secs}s cut: {fit:?}");
            assert_eq!(fit.pieces[0], (0, 0), "{secs}s cut: {fit:?}");
            assert_eq!(fit.pieces[1].1, -((secs * 1000) as i32), "{secs}s cut: {fit:?}");
            cut_is(&fit, 1, begins, gone, 0);

            let p = Picture { off: fit.off.clone(), ..picture(fit.pieces.clone()) };
            // Inside the cut range on the record's clock, `shows` is false.
            let mid_cut = (fit.off[0].0 + fit.off[0].1) / 2;
            assert!(!p.shows(mid_cut), "{secs}s cut mid should be off");
            // Sweeping video time: strictly monotonic `At` timestamps, zero phantom
            // `Unplaced` gap at the cut seam, and no early teleport before the cut.
            let mut prev = 0u32;
            for v in (0..180_000 - secs as u32 * 1000).step_by(20) {
                match p.song_at_checked(v, 180_000) {
                    SongPlace::At(s) => {
                        assert!(s >= prev, "{secs}s cut non-monotonic at v={v}: {s} < {prev}");
                        prev = s;
                    }
                    other => panic!("{secs}s cut had unexpected {other:?} at v={v} ({fit:?})"),
                }
            }
            // Right before the cut seam, song time has NOT teleported into the post-cut verse.
            let v_cut = (fit.pieces[1].0 as i64 + fit.pieces[1].1 as i64) as u32;
            assert_eq!(p.song_at_checked(v_cut - 1, 180_000), SongPlace::At(fit.off[0].0 - 1));
            assert_eq!(p.song_at_checked(v_cut, 180_000), SongPlace::At(fit.off[0].1));
        }
    }

    /// Settling adjacent pieces around a cut by ±60 ms must reconcile the cut seam and
    /// `off` boundary so there is ZERO phantom `Unplaced(Cut)` flash at `v_cut`.
    #[test]
    fn settled_cut_seam_has_zero_phantom_unplaced_gap() {
        // Direct worst-case ±60 ms opposite shifts in `reconcile_cuts`.
        for (d0, d1) in [(-60, 60), (60, -60), (-35, 25), (40, 10)] {
            let old_pieces = vec![(0, 14_000), (96_600, -20_000)];
            let mut pieces = vec![(0, 14_000 + d0), (96_600, -20_000 + d1)];
            let mut off = vec![(62_600, 96_600)];
            reconcile_cuts(&mut pieces, &old_pieces, &mut off);
            let p = Picture { off, ..picture(pieces.clone()) };
            let v_cut = (pieces[1].0 as i64 + pieces[1].1 as i64) as u32;
            // Sweep every millisecond around `v_cut`: NEVER flashes `Unplaced`.
            let mut prev = 0u32;
            for v in v_cut - 200..=v_cut + 200 {
                match p.song_at_checked(v, 180_000) {
                    SongPlace::At(s) => {
                        assert!(s >= prev, "shift ({d0},{d1}) non-monotonic at v={v}: {s} < {prev}");
                        prev = s;
                    }
                    other => panic!("shift ({d0},{d1}) phantom {other:?} at v={v} (v_cut={v_cut})"),
                }
            }
        }
        // End-to-end `align()` on synthetic audio with a 5.037 s cut (forces `settle` to
        // shift coarse 20 ms piece lags by odd milliseconds).
        let song = music(31, 150.0);
        let (begins, gone) = (61 * RATE, RATE * 5037 / 1000);
        let video = [copied(&song[..begins], 32), copied(&song[begins + gone..], 33)].concat();
        let fit = align(&song, &video).unwrap();
        assert_eq!((fit.pieces.len(), fit.off.len()), (2, 1), "{fit:?}");
        let p = Picture { off: fit.off.clone(), ..picture(fit.pieces.clone()) };
        let v_cut = (fit.pieces[1].0 as i64 + fit.pieces[1].1 as i64) as u32;
        for v in v_cut.saturating_sub(200)..=v_cut + 200 {
            assert!(matches!(p.song_at_checked(v, 150_000), SongPlace::At(_)), "phantom unplaced at v={v} (v_cut={v_cut}): {fit:?}");
        }
    }

    /// `SyncClock` / `LyricClock` invariants:
    /// - `choice.nudge_ms = +1500` shifts video frames under record audio, NEVER lyrics
    ///   or song position under MV audio;
    /// - timed record lyrics under MV audio stay on `LyricClock::Record` (waveform-first);
    /// - own-upload MVs and untimed rescue use `LyricClock::Video`;
    /// - manual lyric offset key stays on the record's audio key across Song <-> MV swaps.
    #[test]
    fn sync_clock_ignores_nudge_under_mv_audio_and_keys_offset_by_displayed_clock() {
        let pic = Picture { off: Vec::new(), ..picture(vec![(0, 12_000)]) };
        let nudged = Choice { nudge_ms: 1_500, sound: Sound::Auto };
        let track = Track { uri: "spotify:track:syncclock1".into(), duration_ms: 180_000, ..Default::default() };

        // 1. Under record audio: `nudge_ms = +1500` shifts video frames, lyrics stay on Record.
        let rec = SyncClock::derive(30_000, 180_000, Some(&pic), nudged, None, false);
        assert_eq!(rec.video_pos_ms, 30_000 + 12_000 - 1_500);
        assert_eq!(rec.song_pos_ms, 30_000);
        assert_eq!(rec.lyrics, LyricClock::Record { pos_ms: 30_000, unplaced: false, reason: None });

        // 2. Under MV audio with timed record lyrics: `nudge_ms = +1500` MUST NOT shift
        // lyrics or video_pos_ms; uses `song_at_checked(raw_pos_ms, ...)` directly.
        let mv = SyncClock::derive(42_000, 180_000, Some(&pic), nudged, Some("vid"), false);
        assert_eq!(mv.video_pos_ms, 42_000);
        assert_eq!(mv.song_pos_ms, 30_000);
        assert_eq!(mv.lyrics, LyricClock::Record { pos_ms: 30_000, unplaced: false, reason: None });
        // During intro under MV audio: unplaced with `Intro` (still unaffected by nudge!).
        let mv_intro = SyncClock::derive(11_000, 180_000, Some(&pic), nudged, Some("vid"), false);
        assert_eq!(mv_intro.lyrics, LyricClock::Record { pos_ms: 0, unplaced: true, reason: Some(UnplacedKind::Intro) });

        // 3. Own-upload MV and untimed MV-caption rescue use `LyricClock::Video`.
        let own = Picture::own("ownvid12345");
        let own_sync = SyncClock::derive(25_000, 180_000, Some(&own), nudged, None, false);
        assert_eq!(own_sync.lyrics, LyricClock::Video { pos_ms: 25_000 });
        let rescue_sync = SyncClock::derive(25_000, 180_000, Some(&pic), nudged, Some("vid"), true);
        assert_eq!(rescue_sync.lyrics, LyricClock::Video { pos_ms: 25_000 });

        // 4. Offset key stays on record key across Song <-> MV swaps for `LyricClock::Record`,
        // and uses the video ID only for `LyricClock::Video`.
        let rec_audio = crate::lyrics::audio_heard(&track, rec.lyrics.offset_voiced(None));
        let mv_rec_audio = crate::lyrics::audio_heard(&track, mv.lyrics.offset_voiced(Some("vid")));
        let mv_vid_audio = crate::lyrics::audio_heard(&track, rescue_sync.lyrics.offset_voiced(Some("vid")));
        assert_eq!(rec_audio, mv_rec_audio, "record lyric offset key must carry across Song <-> MV swaps");
        assert_eq!(mv_vid_audio, "vid");

        // 5. Empty-`pieces` non-own picture derives `song_pos_ms` and `lyrics.pos_ms()`
        // identically from `song_at_checked` (`raw_pos_ms`), never diverging to `0`.
        let empty = picture(Vec::new());
        let empty_sync = SyncClock::derive(25_000, 180_000, Some(&empty), nudged, Some("vid"), false);
        assert_eq!(empty_sync.song_pos_ms, 25_000);
        assert_eq!(empty_sync.lyrics, LyricClock::Record { pos_ms: 25_000, unplaced: false, reason: None });
    }

    /// While `due_again` re-checks a disk-noted picture in the background, `Retries` keeps
    /// returning the existing known `Picture` instead of dropping to `None`.
    #[test]
    fn retries_keeps_known_picture_while_due_again_rechecks_in_background() {
        let mut r = Retries::default();
        let t0 = Instant::now();
        let uri = "spotify:track:dueagain1";
        let old = Picture { off: vec![(60_000, 150_000)], ..picture(vec![(0, 0)]) };
        let updated = Picture { off: vec![(60_000, 90_000)], ..picture(vec![(0, 0), (90_000, -30_000)]) };

        r.keep_while_asking(uri, old.clone());
        assert!(!r.try_hydrate(uri));
        // Even while YouTube is holding extras, the existing disk picture stays visible.
        let (shown, _) = r.want(uri, t0, true, || true, || panic!("must not start while holding"));
        assert_eq!(shown, Some(old.clone()));
        // Hold lifts: background re-check starts, AND old picture STILL stays visible.
        let mut started = false;
        let (shown, _) = r.want(uri, t0, false, || true, || started = true);
        assert!(started);
        assert_eq!(shown, Some(old.clone()));
        // Re-check fails transiently (`Unsure`): old picture STILL stays visible while waiting.
        r.answered(uri, Found::Unsure, t0, false);
        let (shown, _) = r.want(uri, t0 + Duration::from_secs(5), false, || true, || {});
        assert_eq!(shown, Some(old.clone()));
        // Re-check succeeds: switches seamlessly to the updated picture.
        r.answered(uri, Found::Video(updated.clone()), t0 + Duration::from_secs(31), false);
        let (shown, _) = r.want(uri, t0 + Duration::from_secs(32), false, || true, || {});
        assert_eq!(shown, Some(updated));
    }

    /// When `holding` leaves a URI uninserted in `songs` (`Look::Wait(None)`) and no disk
    /// note exists, `Retries::try_hydrate` must fire at most once per URI across frames
    /// (preventing per-frame disk reads) and reset cleanly on `forget(uri)` for rematch.
    #[test]
    fn retries_hydrates_at_most_once_while_holding_and_resets_on_forget() {
        let mut r = Retries::default();
        let t0 = Instant::now();
        let uri = "spotify:track:holding_no_note";
        let mut disk_reads = 0usize;

        // Simulate 10 consecutive UI frames while `holding == true` and no disk note exists.
        for frame in 0..10 {
            if r.try_hydrate(uri) {
                disk_reads += 1;
            }
            let (pic, after) = r.want(uri, t0 + Duration::from_millis(frame * 16), true, || true, || panic!("must not start while holding"));
            assert_eq!((pic, after), (None, None));
        }
        assert_eq!(disk_reads, 1, "disk note must be checked at most once while holding");

        // After a rematch (`forget`), hydration is allowed once again for the new version.
        r.forget(uri);
        assert!(r.try_hydrate(uri));
        assert!(!r.try_hydrate(uri));
    }
}
