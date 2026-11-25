//! Music videos. The picture of a song's official music video (what YouTube itself
//! marks as one) is fetched to a temporary file (deleted when the song is left),
//! decoded by ffmpeg and shown in step with the sound.
//!
//! The sound is never the video's. A song that is the video's own upload plays that
//! upload's audio, and the two are in step by nature. Any other song plays the record:
//! the label's audio, as it was made, where the video usually carries a cleaned-up
//! edit. Its official video is looked for (`picture_for`) and shown under the record's
//! sound, but only when the two can be lined up honestly, because a video is often
//! not the record's edit: it opens with a scene, stops for a skit, or is cut shorter.
//!
//! The rule, and why. Lengths say too little. Of the videos tried while this was
//! written, the ones a few seconds longer than their records were the record whole
//! behind an intro (7 to 25 s), but one 65 s longer was the record in three pieces
//! around two scenes, and a 13-minute film had the song in no order at all. So the
//! sounds themselves are compared. The video's sound is fetched once (its smallest
//! audio, a second or two of work) and both are reduced to an outline: how much the
//! loudness rises in every 20 ms. A cleaned-up edit keeps that outline (a blanked
//! word is a few missing rises among thousands), and it does not depend on how loud
//! either was mastered. Each ten seconds of the record is then looked for in the
//! video (`line_up`), which gives the pieces the record lies in there: one, when the
//! video is the record's own edit, behind an intro or not; one more for every scene
//! the video stops the song for, which the picture then steps over as the song goes
//! on. The picture is shown only when nine in ten of the record's ten-second parts
//! are the same sound in the video where they were found, in five pieces at most
//! (`Fit::holds`). A video that is another take of the song, that leaves a verse out
//! or plays over it, fails more parts than that and shows no picture, rather than one
//! out of step; so does one whose picture is only a still cover (`moving`). What was
//! found, "none" included, is noted beside the song's audio in the bank and asked
//! once.

use std::collections::{HashMap, VecDeque};
use std::io::Read;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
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

/// What this upload is, asking YouTube when it is not known yet. `None` when it could
/// not be asked.
pub fn kind(id: &str) -> Option<Kind> {
    if let Some(known) = known_kind(id) {
        return Some(known);
    }
    crate::youtube::asked("kind");
    let body = serde_json::json!({ "videoId": id, "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en" } } });
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let v: serde_json::Value = agent.post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false").send_json(&body).ok()?.body_mut().read_json().ok()?;
    // (An answer without the video's details is a refusal, not a "no": YouTube now
    // and then answers every such question with "sign in to confirm you're not a bot".)
    let details = v["videoDetails"].as_object()?;
    let kind = details.get("musicVideoType").and_then(|said| said.as_str()).map_or(Kind::Other, Kind::named);
    note_kinds([(id.to_owned(), kind)]);
    Some(kind)
}

/// Whether YouTube lists this video as an official music video, as opposed to a
/// still cover ("art track") or someone's upload. `None` when it could not be asked.
pub fn is_music_video(id: &str) -> Option<bool> {
    kind(id).map(|kind| kind == Kind::Video)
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
}

impl Picture {
    /// The picture of an upload under its own sound: in step by nature.
    fn own(id: &str) -> Self {
        Self { id: id.to_owned(), pieces: vec![(0, 0)], off: Vec::new() }
    }

    /// Whether the video has the song at `pos_ms`, so its picture is shown there.
    pub fn shows(&self, pos_ms: u32) -> bool {
        !self.off.iter().any(|(from, to)| (*from..*to).contains(&pos_ms))
    }

    /// Where in the video the picture for the sound at `pos_ms` is.
    pub fn at(&self, pos_ms: u32) -> u32 {
        let later = self.pieces.iter().rev().find(|(from, _)| *from <= pos_ms).or(self.pieces.first()).map_or(0, |piece| piece.1);
        (pos_ms as i64 + later as i64).max(0) as u32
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
/// What a change of place has to gain over staying put (see `line_up`).
const MOVE: f32 = 0.3;

/// The outline of a sound: for every 20 ms, how much louder it got than the 20 ms
/// before (never less than nothing), with the average taken off. Drum hits and
/// syllables stand out as spikes whose pattern is the same in every copy of a
/// recording, however loud it was mastered and however it was compressed.
fn outline(samples: &[f32]) -> Vec<f32> {
    // (In log terms, so loud and quiet passages count alike; nothing under -50 dB,
    // or the edge of a blanked word would outweigh everything.)
    let loud: Vec<f32> = samples.chunks(RATE * HOP_MS / 1000).map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32 + 1e-5).ln()).collect();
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
    /// The song's stretches (ms) whose parts are not the same sound in the video.
    pub off: Vec<(u32, u32)>,
}

impl Fit {
    /// Whether the picture can be shown in step with the song: six in ten of its
    /// parts are the same sound in the video, in no more than five pieces, and the
    /// picture is shown only over those (`off` is the rest, where the cover shows).
    /// That lets in a video that cuts a verse, plays a scene over the song or ends
    /// differently, while one that is another take of the song, whose parts hardly
    /// ever agree, still shows nothing.
    pub fn holds(&self) -> bool {
        self.parts >= 3 && self.agreeing * 10 >= self.parts * 6 && self.pieces.len() <= 5
    }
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
        return Some(Fit { pieces: vec![(0, 0)], parts: sounding.iter().filter(|s| **s).count(), agreeing: 0, off: Vec::new() });
    }
    // How alike every part is at every such place, and the best way through them.
    let at = |k: usize, lag: i64| (lag - 1..=lag + 1).map(|lag| alike(song, video, lag, starts[k], starts[k] + PART)).fold(0.0f32, f32::max);
    let gain: Vec<Vec<f32>> = (0..starts.len()).map(|k| places.iter().map(|&lag| if sounding[k] { at(k, lag) - SAME } else { 0.0 }).collect()).collect();
    let mut best: Vec<Vec<(f32, usize)>> = vec![gain[0].iter().map(|g| (*g, 0)).collect()];
    for k in 1..starts.len() {
        let row = (0..places.len())
            .map(|c| {
                // (Forward only: the part before lies earlier in the video.)
                let before = (0..places.len()).filter(|&p| p == c || places[c] > places[p] - PART as i64).map(|p| (best[k - 1][p].0 - if p == c { 0.0 } else { MOVE }, p));
                let (sum, p) = before.max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((best[k - 1][c].0, c));
                (sum + gain[k][c], p)
            })
            .collect();
        best.push(row);
    }
    let mut way = vec![0; starts.len()];
    way[starts.len() - 1] = (0..places.len()).max_by(|&x, &y| best[starts.len() - 1][x].0.total_cmp(&best[starts.len() - 1][y].0))?;
    for k in (1..starts.len()).rev() {
        way[k - 1] = best[k][way[k]].1;
    }
    // The pieces, each from where its sound takes over from the one before: the point
    // in the two parts around the change that leaves most of both sides alike.
    let mut pieces: Vec<(usize, i64)> = vec![(0, places[way[0]])];
    for k in 1..starts.len() {
        let (was, now) = (places[way[k - 1]], places[way[k]]);
        if was == now {
            continue;
        }
        let (from, to) = (starts[k - 1], (starts[k] + PART).min(song.len()));
        let side = |lag: i64, i: usize| video.get((i as i64 + lag).max(0) as usize).map_or(0.0, |v| song[i] * v);
        let turn = (from..to).step_by(10).max_by(|&x, &y| {
            let sum = |t: usize| (from..t).map(|i| side(was, i)).sum::<f32>() + (t..to).map(|i| side(now, i)).sum::<f32>();
            sum(x).total_cmp(&sum(y))
        });
        pieces.push((turn.unwrap_or(starts[k]), now));
    }
    // The video as the song would see it, and the parts counted against that.
    let lag_at = |i: usize| pieces.iter().rev().find(|(from, _)| *from <= i).map_or(0, |piece| piece.1);
    let seen: Vec<f32> = (0..song.len()).map(|i| usize::try_from(i as i64 + lag_at(i)).ok().filter(|&j| (j as i64) < m).map_or(0.0, |j| video[j])).collect();
    let agrees: Vec<bool> = (0..starts.len()).map(|k| sounding[k] && (-1..=1).any(|lag| alike(song, &seen, lag, starts[k], starts[k] + PART) >= SAME)).collect();
    let agreeing = agrees.iter().filter(|a| **a).count();
    // The sounding parts that don't agree, joined where they meet. (The last part
    // reaches to the song's end.)
    let mut off: Vec<(u32, u32)> = Vec::new();
    for k in (0..starts.len()).filter(|&k| sounding[k] && !agrees[k]) {
        let (from, to) = ((starts[k] * HOP_MS) as u32, (if k + 1 == starts.len() { song.len() } else { starts[k] + PART } * HOP_MS) as u32);
        match off.last_mut() {
            Some(last) if last.1 == from => last.1 = to,
            _ => off.push((from, to)),
        }
    }
    Some(Fit { pieces: pieces.into_iter().map(|(from, lag)| ((from * HOP_MS) as u32, (lag * HOP_MS as i64) as i32)).collect(), parts: sounding.iter().filter(|s| **s).count(), agreeing, off })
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
fn sound_of(id: &str) -> Option<Vec<f32>> {
    crate::youtube::asked("video");
    let folder = crate::config::dir().join("lineup");
    std::fs::create_dir_all(&folder).ok()?;
    let file = Temp(folder.join(format!("{id}.sound")));
    let fetched = crate::procs::output_within(crate::youtube::tool("yt-dlp")
        .args(["--no-js-runtimes", "--no-warnings", "--quiet", "--no-playlist", "--no-part", "--force-overwrites", "--no-simulate"])
        .args(["--print", "%(formats.:.{height,vcodec,vbr})j", "-f", "worstaudio/bestaudio/worst", "-o"])
        .arg(&file.0)
        .arg(format!("https://www.youtube.com/watch?v={id}"))
        .stderr(Stdio::piped()), std::time::Duration::from_secs(90))
        .ok()?;
    if !fetched.status.success() {
        // A refusal of the whole computer holds everything from YouTube off.
        if let Some(error) = String::from_utf8_lossy(&fetched.stderr).lines().rev().find(|l| l.contains("ERROR")) {
            crate::youtube::saw_error(id, error);
        }
        return None;
    }
    if !moving(&serde_json::from_slice(&fetched.stdout).ok()?) {
        return Some(Vec::new());
    }
    Some(crate::youtube::decode_mono(&file.0, 0, 1200, RATE)).filter(|samples| !samples.is_empty())
}

/// What is noted about a song's video, read back: `Some(None)` for "it has none that
/// lines up". Nothing when the note is about audio from another upload (`from`) than
/// the song has now. A note reads "<audio's id> <video's id> <from>:<later> ...
/// [!<from>-<to> ...]" (the stretches the video doesn't have), or "<audio's id> --".
/// (An older "<audio's id> -" was written when a video had to agree all but
/// throughout; it is asked again.)
fn noted(note: &str, from: &str) -> Option<Option<Picture>> {
    let mut words = note.split_whitespace();
    if words.next()? != from {
        return None;
    }
    let id = words.next()?;
    match id {
        "--" => return Some(None),
        "-" => return None,
        _ => {}
    }
    let (off, pieces): (Vec<&str>, Vec<&str>) = words.partition(|w| w.starts_with('!'));
    let pieces: Vec<(u32, i32)> = pieces.iter().map(|piece| piece.split_once(':').and_then(|(from, later)| Some((from.parse().ok()?, later.parse().ok()?)))).collect::<Option<_>>()?;
    let off: Vec<(u32, u32)> = off.iter().map(|w| w[1..].split_once('-').and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)))).collect::<Option<_>>()?;
    (!pieces.is_empty()).then(|| Some(Picture { id: id.to_owned(), pieces, off }))
}

/// The note `noted` reads back.
fn note_of(from: &str, picture: Option<&Picture>) -> String {
    match picture {
        Some(p) => {
            let words = p.pieces.iter().map(|(from, later)| format!("{from}:{later}")).chain(p.off.iter().map(|(from, to)| format!("!{from}-{to}")));
            format!("{from} {} {}", p.id, words.collect::<Vec<_>>().join(" "))
        }
        None => format!("{from} --"),
    }
}

/// The official music video to show for a song and where the song lies in it, or
/// `None` when there is none that can be shown in step (see the top of this file).
/// A song that is itself the video's upload has it by nature. Takes a few seconds the
/// first time a song is asked about, and is read from a note after that.
pub fn picture_for(track: &Track) -> Option<Picture> {
    find_picture(track, &mut |line| crate::trace(&format!("video: {line}")))
}

/// `picture_for`, telling `say` how it went.
pub fn find_picture(track: &Track, say: &mut dyn FnMut(String)) -> Option<Picture> {
    // Every step below asks YouTube something; while it refuses this computer, asking
    // only keeps that going.
    if crate::youtube::holding_extras() {
        say("YouTube is refusing this computer, or noobify is near its limit: not looked for".into());
        return None;
    }
    let source = crate::youtube::source_for(track, true)?;
    let (artist, title) = match &source {
        crate::youtube::Source::Video(id, _) => {
            let said = if id.starts_with("soundcloud:") { Some(Kind::Other) } else { crate::youtube::kind_of(track) };
            let Some(said) = said else {
                say(format!("YouTube would not say what {id} is"));
                return None;
            };
            match said {
                Kind::Video => return Some(Picture::own(id)),
                // The label's audio: its video is another upload, looked for below.
                Kind::Record => (track.artists.clone(), track.name.clone()),
                Kind::Other => return None,
            }
        }
        crate::youtube::Source::Match(query, ..) => query.split_once(" - ").map(|(artist, title)| (artist.to_owned(), title.to_owned()))?,
        // (A music video is lined up against YouTube's copy of the audio, which a
        // local file doesn't have.)
        crate::youtube::Source::File(_) => {
            say("a local file: no video".into());
            return None;
        }
    };
    let Some(audio) = crate::youtube::banked_within(track, 90) else {
        say(format!("the audio of {title} did not come: nothing to line a picture up with"));
        return None;
    };
    let from = crate::youtube::matched_id(track)?;
    let note = crate::youtube::video_note(track)?;
    if let Some(known) = std::fs::read_to_string(&note).ok().and_then(|note| noted(&note, &from)) {
        return known;
    }
    // A song played by Spotify itself is not the audio in the bank. The two are the
    // same record only as far as their lengths say so; when those differ, where the
    // picture belongs in what is heard is not known.
    if track.uri.starts_with("spotify:") && crate::youtube::length_of(track).is_none_or(|ms| ms.abs_diff(track.duration_ms) > 1500) {
        say(format!("the audio matched for {title} is not as long as Spotify's: no picture"));
        return None;
    }
    // No label's audio was found and the song plays from the video itself.
    if from.len() == 11 && kind(&from) == Some(Kind::Video) {
        return Some(Picture::own(&from));
    }
    let Some(found) = crate::youtube::official_videos(&artist, &title) else {
        say(format!("YouTube could not be asked for the video of {title}"));
        return None;
    };
    say(format!("{} official video(s) for {artist} - {title}: {found:?}", found.len()));
    let song = outline(&crate::youtube::decode_mono(&audio, 0, 1200, RATE));
    let (mut picture, mut sure) = (None, true);
    for (id, secs) in found.iter().filter(|(id, secs)| *id != from && *secs <= 1200).take(3) {
        if crate::youtube::refused() {
            sure = false;
            break;
        }
        let Some(sound) = sound_of(id) else {
            say(format!("{id}: its sound could not be fetched"));
            sure = false;
            continue;
        };
        if sound.is_empty() {
            say(format!("{id} ({secs} s): its picture is a still, nothing to show"));
            continue;
        }
        let Some(fit) = line_up(&song, &outline(&sound)) else {
            say(format!("{id} ({secs} s): too short to compare"));
            continue;
        };
        let pieces: Vec<String> = fit.pieces.iter().map(|(from, later)| format!("from {:.1} s of the song {:+.2} s", *from as f32 / 1000.0, *later as f32 / 1000.0)).collect();
        let off: Vec<String> = fit.off.iter().map(|(from, to)| format!("{:.0}-{:.0} s", *from as f32 / 1000.0, *to as f32 / 1000.0)).collect();
        say(format!("{id} ({secs} s): {} of {} parts agree, {}{}: {}", fit.agreeing, fit.parts, pieces.join("; "), if off.is_empty() { String::new() } else { format!(", cover over {}", off.join(", ")) }, if fit.holds() { "lines up" } else { "does not line up" }));
        if fit.holds() {
            picture = Some(Picture { id: id.clone(), pieces: fit.pieces, off: fit.off });
            break;
        }
    }
    // (Not noted when a video could not be tried: it may line up another day.)
    if picture.is_some() || sure {
        let _ = crate::config::save(&note, note_of(&from, picture.as_ref()));
    }
    picture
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

struct Shared {
    /// Pictures decoded ahead of the sound, oldest first.
    frames: Mutex<VecDeque<Frame>>,
    /// Where the decoder should (re)start from, when `restart` is set.
    from_ms: AtomicU32,
    restart: AtomicBool,
    /// Where the sound is, as last told by the screen.
    now_ms: AtomicU32,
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
}

impl Shared {
    fn new(pos_ms: u32, px: f32) -> Arc<Self> {
        Arc::new(Shared {
            frames: Mutex::new(VecDeque::new()),
            from_ms: AtomicU32::new(pos_ms),
            restart: AtomicBool::new(false),
            now_ms: AtomicU32::new(pos_ms),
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
        let (job, id) = (shared.clone(), id.to_owned());
        std::thread::spawn(move || {
            if work(&job, &id, &wake).is_none() && !job.stop.load(Ordering::Relaxed) {
                job.failed.store(true, Ordering::Relaxed);
                crate::trace("video: could not be shown");
                wake();
            }
        });
        Self { shared }
    }

    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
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
        let jumped = s.now_ms.swap(pos_ms, Ordering::Relaxed).abs_diff(pos_ms) > 1000;
        let mut frames = s.frames.lock().unwrap();
        let ahead = frames.front().is_some_and(|(at, ..)| *at > pos_ms + 1500);
        let behind = s.decoded_ms.load(Ordering::Relaxed) + 3000 < pos_ms;
        // (A jump always sends the decoder there: past the end of the video it has
        // stopped, and only a jump brings it back.)
        if (ahead || behind || jumped) && !s.restart.load(Ordering::Relaxed) {
            frames.clear();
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
        due.map(|(at, size, pixels)| {
            s.shown_ms.store(at, Ordering::Relaxed);
            s.seen.store(true, Ordering::Relaxed);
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

/// How long yt-dlp may take to say what it is sending before the video is given up
/// on: it usually says within two or three seconds, and a slow line takes ten.
const FIRST_WORD: Duration = Duration::from_secs(45);

/// Starts fetching the picture of `id` at up to `tier` lines, H.264 when there is one
/// (every PC decodes it cheaply; above 1080 lines YouTube has VP9). Back once YouTube
/// has said what it is sending, while it arrives.
fn fetch(s: &Arc<Shared>, id: &str, tier: u32) -> Option<Fetch> {
    crate::youtube::asked("video");
    use std::io::BufRead;
    let path = folder().join(format!("{id}-{tier}.video"));
    let vp9 = if tier > 1080 { format!("bv*[height<={tier}][height>1080][vcodec^=vp9]/") } else { String::new() };
    let format = format!("{vp9}bv*[height<={tier}][vcodec^=avc1]/bv*[height<={tier}][vcodec!^=av01]/b[height<={tier}]");
    // In order from the start (yt-dlp fetches it in fast pieces, where reading
    // YouTube's stream directly is held to playing speed and seeks slowly), and left
    // as it comes (no fixing up afterwards, which would rewrite it while it is read).
    let mut child = crate::youtube::tool("yt-dlp")
        .args(["--no-js-runtimes", "--no-warnings", "--no-playlist", "--no-part", "--force-overwrites", "--no-simulate", "--fixup", "never"])
        .args(["-f", &format, "--print", "%(width)s %(height)s %(fps)s", "-o"])
        .arg(&path)
        .arg(format!("https://www.youtube.com/watch?v={id}"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    // What yt-dlp sends first is read on a thread of its own: a yt-dlp that never
    // answers (a stalled connection, a question YouTube never replies to) would
    // otherwise hold this here for ever, deaf to the song being left. It is given up
    // on after `FIRST_WORD`, or as soon as the video is stopped.
    let (said, heard) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut first = String::new();
            let read = std::io::BufReader::new(out).read_line(&mut first);
            let _ = said.send(read.ok().filter(|n| *n > 0).map(|_| first));
        });
    }
    let begun = Instant::now();
    let first = loop {
        if s.stop.load(Ordering::Relaxed) || begun.elapsed() > FIRST_WORD {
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
        return None;
    }
    let (done, ok, cancel) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (d, o, c, job, file) = (done.clone(), ok.clone(), cancel.clone(), s.clone(), path.clone());
    std::thread::spawn(move || {
        let good = loop {
            if c.load(Ordering::Relaxed) || job.stop.load(Ordering::Relaxed) {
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
    Some(Fetch { file: Temp(path), tier, w, h, fps, done, ok, cancel })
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
    std::thread::spawn(move || {
        match fetch(&job, &id, tier) {
            Some(f) if f.h > cur_h => *job.better.lock().unwrap() = Some(f),
            // The video comes no sharper: not asked again.
            Some(f) => job.ceiling.store(f.h as u32, Ordering::Relaxed),
            None => job.ceiling.store(cur_tier, Ordering::Relaxed),
        }
        job.upgrading.store(false, Ordering::Relaxed);
    });
}

/// Fetches the video, and from the moment its first part is here keeps a decoder
/// running wherever the listener is: reading the file as it grows, so the picture
/// shows within a second or two rather than once all of it has arrived.
fn work(s: &Arc<Shared>, id: &str, wake: &dyn Fn()) -> Option<()> {
    // Anything left behind by an earlier run goes first; one video is kept at a time.
    let _ = std::fs::remove_dir_all(folder());
    if crate::youtube::refused() {
        return None;
    }
    std::fs::create_dir_all(folder()).ok()?;
    // As sharp as it's drawn, or as the last one was drawn when that's sharper (the
    // first frames here are drawn before the page has settled on a size).
    let now = fetch(s, id, tier_for(s.want_px.load(Ordering::Relaxed).max(watched())))?;
    if now.h < now.tier as f32 * 0.9 {
        s.ceiling.store(now.h as u32, Ordering::Relaxed);
    }
    play(s, id, now, wake)
}

/// Keeps a decoder running wherever the listener is, on the picture `now` brings
/// (swapped for a sharper copy when one comes).
fn play(s: &Arc<Shared>, id: &str, mut now: Fetch, wake: &dyn Fn()) -> Option<()> {
    let stopped = || s.stop.load(Ordering::Relaxed);
    let (mut failures, mut shown_any) = (0, false);
    while !stopped() {
        // A first part to read: the start of the file says what is in it.
        while !stopped() && !now.done() && now.bytes() < 64 * 1024 {
            std::thread::sleep(Duration::from_millis(30));
        }
        if stopped() {
            break;
        }
        if now.done() && !now.ok() && !shown_any {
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
        let from = s.from_ms.load(Ordering::Relaxed);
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
        let Ok(mut child) = ffmpeg
            .args(["-ss", &format!("{:.3}", from as f64 / 1000.0), "-i"])
            .arg(&now.file.0)
            .args(["-an", "-vf", &format!("fps={fps},scale={out_w}:{out_h}"), "-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return None;
        };
        let Some(mut pipe) = child.stdout.take() else { return None };
        // What ends this decoder early: the song ending, a jump, a sharper copy here,
        // or the picture drawn larger than it decodes at.
        let swap = || s.better.lock().unwrap().as_ref().is_some_and(|b| b.ok());
        let grow = || s.want_px.load(Ordering::Relaxed) as f32 > out_h as f32 * 1.15 && (out_h as f32) < now.h - 1.0;
        let (child, over, cut) = (Mutex::new(child), AtomicBool::new(false), AtomicBool::new(false));
        let mut count = 0u32;
        std::thread::scope(|scope| {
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
            loop {
                let mut pixels = vec![0u8; out_w * out_h * 4];
                if pipe.read_exact(&mut pixels).is_err() {
                    break; // the video is over, or the stream broke, or it was cut
                }
                let at = from + (count as f32 * 1000.0 / fps) as u32;
                count += 1;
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
            over.store(true, Ordering::Relaxed);
        });
        let mut child = child.into_inner().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        // A sharper copy has arrived whole: on from where the sound is, the pictures
        // still to show staying until the new ones come (no gap, no jump).
        let better = s.better.lock().unwrap().take_if(|b| b.done());
        match better {
            Some(b) if b.ok() => {
                crate::trace(&format!("video: sharper copy, {}x{}", b.w, b.h));
                now = b;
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
        if count > 0 {
            failures = 0;
        }
        // Nothing from a file all here: from past its end (the song opened or jumped
        // beyond a shorter video). It waits for a jump back, not marked failed.
        if count == 0 && !now.ok() {
            // Nothing came at all. Once may be a hiccup; again and it will not work.
            failures += 1;
            if failures > 2 {
                return None;
            }
            continue;
        }
        if !now.done() {
            // Read up to what had arrived and waited 3 seconds for more (a slow line):
            // on from where the sound is now.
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
        std::thread::spawn(move || {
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
        std::thread::spawn(move || {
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
        let p = Picture { id: "vid".into(), pieces: vec![(0, 25_280), (120_000, 40_300)], off: vec![(60_000, 80_000)] };
        let note = note_of("aud", Some(&p));
        assert_eq!(note, "aud vid 0:25280 120000:40300 !60000-80000");
        let back = noted(&note, "aud").unwrap().unwrap();
        assert_eq!((back.pieces, back.off), (p.pieces, p.off));
        assert!(back_shows(&note, 59_999) && !back_shows(&note, 60_000) && back_shows(&note, 80_000));
        // None that lines up is kept; the old "none" is asked again.
        assert!(noted("aud --", "aud").unwrap().is_none());
        assert!(noted("aud -", "aud").is_none());
        // A note from before stretches were kept reads as before.
        assert!(noted("aud vid 0:140", "aud").unwrap().unwrap().off.is_empty());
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
        assert_eq!(Picture { id: String::new(), pieces: fit.pieces, off: Vec::new() }.at(1000), 0);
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
        let picture = Picture { id: String::new(), pieces: fit.pieces, off: Vec::new() };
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

    #[test]
    fn a_note_is_read_back_as_it_was_written() {
        let picture = Picture { id: "hsm4poTWjMs".into(), pieces: vec![(0, 13_980), (85_400, 38_220)], off: Vec::new() };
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

    #[test]
    fn youtube_names_what_an_upload_is() {
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_OMV"), Kind::Video);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_ATV"), Kind::Record);
        assert_eq!(Kind::named("MUSIC_VIDEO_TYPE_UGC"), Kind::Other);
    }
}
