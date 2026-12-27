//! Songs downloaded on purpose: those of every page downloaded with its Download button
//! (Liked Songs too), and the songs added to such a page later. They come into
//! the song bank by themselves, one at a time and gently (see `gate`, and
//! `steady::download_wait` for their pace and number an hour), behind whatever
//! the listener is waiting for (each goes through `jobs::fetch` at `Idle`, so the
//! queue's next songs always go first).
//!
//! A song that couldn't be had is noted with why, beside where its audio would be
//! (`<key>.fail` in the bank: the reason, how many tries, when the next is; nothing
//! about anyone), and tried again later, less often each time (see `backoff`), so a
//! download always comes to an end: every song is either here or said not to be.
//! YouTube limiting noobify, the drive filling up or the internet going are no
//! song's fault: they only hold everything back until they pass, and are said as such.
//! While YouTube limits noobify only what comes from YouTube waits (SoundCloud's own
//! songs come as usual), and a song waiting for it comes from SoundCloud for now only
//! where SoundCloud's upload is plainly the release itself: that copy is a stand-in,
//! kept until YouTube's own takes its place once it answers (see `youtube::bring`).

use crate::api::Track;
use crate::youtube::{self, Source};
use std::collections::HashMap;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Why a song couldn't be downloaded, and when it is tried again.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Failure {
    /// Why, as the listener is told it.
    pub why: String,
    /// How many times in a row it couldn't be had.
    pub tries: u32,
    /// When it is next tried (unix seconds); 0 for as soon as its turn comes.
    pub next: u64,
}

/// How long after its `tries`th failure in a row a song is tried again: soon at first,
/// as most troubles pass (YouTube slow for a moment, a download cut short), then less
/// and less, so a song that is gone for good costs YouTube a request every few days.
pub fn backoff(tries: u32) -> u64 {
    const STEPS: [u64; 5] = [10 * 60, 3600, 6 * 3600, 86_400, 3 * 86_400];
    STEPS[(tries.max(1) as usize - 1).min(STEPS.len() - 1)]
}

impl Failure {
    /// The note for a song that couldn't be had now, `before` being its last one.
    pub fn after(before: Option<&Failure>, why: &str, now: u64) -> Failure {
        let tries = before.map_or(0, |f| f.tries) + 1;
        Failure { why: why.to_owned(), tries, next: now + backoff(tries) }
    }

    pub fn due(&self, now: u64) -> bool {
        now >= self.next
    }
}

/// The notes of the songs that couldn't be had, by key: read from the bank once, then
/// kept here, as the Download button asks after every song of its page.
static FAILED: Mutex<Option<HashMap<String, Failure>>> = Mutex::new(None);

fn failed<R>(f: impl FnOnce(&mut HashMap<String, Failure>) -> R) -> R {
    let mut guard = FAILED.lock().unwrap();
    let all = guard.get_or_insert_with(|| {
        let files = std::fs::read_dir(youtube::bank_dir()).into_iter().flatten().flatten();
        files
            .filter(|e| e.path().extension().is_some_and(|x| x == "fail"))
            .filter_map(|e| Some((e.path().file_stem()?.to_str()?.to_owned(), serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok()?)))
            .collect()
    });
    f(all)
}

fn note_file(key: &str) -> std::path::PathBuf {
    youtube::bank_dir().join(format!("{key}.fail"))
}

/// The note on why this song couldn't be downloaded, if it couldn't.
pub fn failure(key: &str) -> Option<Failure> {
    failed(|all| all.get(key).cloned())
}

/// The bank moved (see `bank_place`): the notes are read afresh from where it is now.
pub(crate) fn forget_failed() {
    *FAILED.lock().unwrap() = None;
}

/// This song couldn't be had, for this reason.
fn note_failure(key: &str, why: &str) {
    // (The drive the songs are on isn't connected: no song's fault, and nothing is
    // written, nor its folder made afresh elsewhere.)
    if !crate::bank_place::ready() {
        return;
    }
    let now = crate::now_secs();
    failed(|all| {
        let note = Failure::after(all.get(key), why, now);
        crate::trace(&format!("downloads: {key} couldn't be had ({why}); tried again in {} min", backoff(note.tries) / 60));
        let _ = std::fs::create_dir_all(youtube::bank_dir());
        if let Ok(json) = serde_json::to_vec(&note) {
            let _ = crate::config::save(note_file(key), json);
        }
        all.insert(key.to_owned(), note);
    });
}

/// This song is here now (downloaded, or its version picked by hand): its note goes.
pub(crate) fn cleared(key: &str) {
    if failed(|all| all.remove(key)).is_some() {
        let _ = std::fs::remove_file(note_file(key));
    }
}

/// What holds every download back for now. None of it is a song's fault, so nothing
/// is noted against the songs; they wait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The drive is down to what noobify leaves free for everything else.
    Full,
    /// No internet.
    Offline,
    /// YouTube is limiting noobify, for about this many minutes more.
    Limited(u64),
    /// noobify has asked YouTube for a fair amount lately (the listener's own songs
    /// count too): the next download waits, so YouTube never sees a burst.
    Pacing,
    /// The listener paused downloads (until they resume them, or noobify starts again).
    Paused,
    /// The drive the songs were put on isn't connected (see `bank_place::ready`), or
    /// they are being moved: nothing is saved anywhere else meanwhile.
    NoDrive,
}

/// Downloads paused by the listener. For this run only: a pause forgotten about never
/// leaves a playlist half downloaded for good.
static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Pauses downloads, or resumes them. Pausing lets go of the song coming in at once.
pub fn pause(on: bool) {
    PAUSED.store(on, std::sync::atomic::Ordering::Relaxed);
    line(|l| {
        l.hold = on.then_some(Hold::Paused);
        l.kicked = true;
    });
    WAKE.notify_all();
}

pub fn paused() -> bool {
    PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// How many songs asked of YouTube in ten minutes, the listener's own included, hold
/// downloads back. Well under where noobify's pace turns busy (30, see
/// `youtube::pace`), so downloading never slows down the songs being played. (The
/// downloads' own pace, a song every minute and a half at most and 40 an hour, is
/// `steady`'s: a 500-song playlist in about half a day.)
const GENTLE: usize = 20;

/// What holds downloads back, if anything: `full` the drive, `limited` YouTube's
/// minutes left, `online`, and `asks` YouTube's songs asked for in the last ten minutes.
pub fn gate(full: bool, limited: Option<u64>, online: bool, asks: usize) -> Option<Hold> {
    if full {
        Some(Hold::Full)
    } else if !online {
        Some(Hold::Offline)
    } else if let Some(minutes) = limited {
        Some(Hold::Limited(minutes.max(1)))
    } else if asks >= GENTLE {
        Some(Hold::Pacing)
    } else {
        None
    }
}

/// How a page's songs stand: here, couldn't be had, and all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub done: usize,
    pub failed: usize,
    pub total: usize,
    /// Of those here, the ones from SoundCloud for now (stand-ins, waiting for
    /// YouTube's own copy to take their place).
    pub stand_ins: usize,
    /// Of those here, the listener's own music files (here by their nature, not
    /// downloaded).
    pub local: usize,
    /// Of those here and not local files, the ones downloaded on purpose (saved, liked,
    /// or on a page kept on this PC): counted only by pages that ask (`App::page_tally`
    /// does, for a list of local files), as finding them out reads the pages kept.
    pub kept: usize,
}

impl Tally {
    /// The songs still to come (not here, and not given up on for now).
    pub fn waiting(&self) -> usize {
        self.total.saturating_sub(self.done + self.failed)
    }
}

/// Where a downloaded page stands, at a glance: what its badge shows beside the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Every song is here.
    Done,
    /// Songs are coming in.
    Coming,
    /// Waiting on something that passes by itself, or on the listener (see `Hold`).
    Held,
    /// Everything that could come has; some couldn't be downloaded.
    Short,
}

/// How far a page's download has come, in the badge's few words: "495 of 506 on this
/// PC" (or "this Mac"). Linux's "on this computer" is too long for the header the
/// badge sits in, so there it is "495 of 506 downloaded".
fn counted(done: usize, total: usize) -> String {
    if cfg!(any(windows, target_os = "macos")) { format!(concat!("{} of {} on ", crate::os::this_pc!()), done, total) } else { format!("{done} of {total} downloaded") }
}

/// What a downloaded page's badge says, short enough to read at a glance ("495 of 506
/// on this PC"), and how it stands. Why it waits, and which songs couldn't come, are
/// the Downloads panel's to say.
pub fn badge(t: Tally, hold: Option<Hold>) -> (String, Standing) {
    if t.done >= t.total {
        return (concat!("On ", crate::os::this_pc!()).to_owned(), Standing::Done);
    }
    let count = counted(t.done, t.total);
    if t.waiting() == 0 {
        return (count, Standing::Short);
    }
    match hold {
        Some(Hold::Pacing) | None => (count, Standing::Coming),
        Some(_) => (count, Standing::Held),
    }
}

/// What any list's Download button shows, from the same count Liked Songs' badge
/// reads (`tally`): one rule for every page that has the button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Button {
    /// Not kept: a plain "Download", however many of its songs happen to be here.
    /// Songs only played, fetched ahead of the queue or got ready when the page opened
    /// sit in the bank too, but that isn't downloading: counting them here made every
    /// page look as if it were downloading, one song at a time, as it was listened to.
    /// (Each row's dot still says a song is here.)
    Plain,
    /// Not kept, but its songs are the listener's own music files (and maybe songs
    /// already downloaded on purpose): "On this PC", as downloading means nothing for
    /// them. Songs only played or fetched ahead don't count: their list shows `Plain`.
    Here,
    /// Kept on this PC (downloaded on purpose): Liked Songs' own badge (see `badge`).
    Kept(String, Standing),
}

/// What a list's Download button shows: `kept` whether the list is marked for download,
/// `t` how its songs stand in the bank, `hold` what holds downloads back.
pub fn button(kept: bool, t: Tally, hold: Option<Hold>) -> Button {
    if kept {
        let (words, standing) = badge(t, hold);
        return Button::Kept(words, standing);
    }
    if t.local > 0 && t.local + t.kept >= t.total {
        return Button::Here;
    }
    Button::Plain
}

/// Why downloads are waiting, in plain words: one sentence of what is happening, and
/// whether anything needs doing.
pub fn hold_said(hold: Hold, reserve: &str) -> String {
    match hold {
        Hold::Full => format!("Stopped to leave {reserve} free on your drive. Free up some space and the rest come in by themselves."),
        Hold::Offline if crate::net::working_offline() => "Paused while working offline. Resumes by itself once you turn Work offline off in Settings.".to_owned(),
        Hold::Offline => concat!("Waiting for the internet. Resumes by itself once ", crate::os::this_pc!(), " is back online.").to_owned(),
        Hold::Limited(minutes) => format!("Paused while YouTube is limiting noobify. Resumes by itself in about {}. Nothing is lost.", crate::limits::wait(minutes)),
        Hold::Pacing => "Taking a short breather so YouTube never minds. The next song comes in a moment.".to_owned(),
        Hold::Paused => "Paused by you. The songs here stay; the rest come in when you resume (or when noobify starts again).".to_owned(),
        Hold::NoDrive => crate::bank_place::trouble().unwrap_or_else(|| "Waiting while your songs are moved. Resumes by itself once they're in their new place.".to_owned()),
    }
}

/// Why a song couldn't be downloaded, in a few plain words for its row (what was said
/// in full is the row's hint).
pub fn plain_reason(why: &str) -> &'static str {
    let s = why.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if has(&["age check", "confirm your age", "age-restricted", "inappropriate for some users"]) {
        "Age-restricted on YouTube"
    } else if has(&["soundcloud track is private"]) {
        "Private on SoundCloud"
    } else if has(&["private"]) {
        "Private on YouTube"
    } else if has(&["in your country"]) {
        "Blocked in your country"
    } else if has(&["members only", "members-only"]) {
        "For the channel's members only"
    } else if has(&["subscribers only"]) {
        "For SoundCloud subscribers only"
    } else if has(&["soundcloud track was taken down", "soundcloud track is unavailable"]) {
        "Removed from SoundCloud"
    } else if has(&["taken down", "removed", "no longer available", "unavailable"]) {
        "Removed from YouTube"
    } else if has(&["sign-in", "sign in"]) {
        "YouTube wants a sign-in for it"
    } else if has(&["no way to download"]) {
        "Can't be downloaded"
    } else if has(&["soundcloud didn't send", "soundcloud sent nothing"]) {
        "SoundCloud didn't send it"
    } else if has(&["in time"]) {
        "YouTube didn't send it"
    } else {
        "No copy found"
    }
}

/// How a page's songs stand, and the ones that couldn't be had with why.
pub fn tally<'a>(tracks: impl IntoIterator<Item = &'a Track>) -> (Tally, Vec<(Track, String)>) {
    let mut t = Tally::default();
    let mut out = Vec::new();
    for track in tracks {
        t.total += 1;
        if youtube::is_banked(track) {
            t.done += 1;
            t.local += usize::from(crate::local::is_local(&track.uri));
            t.stand_ins += usize::from(youtube::banked_stand_in(track));
            continue;
        }
        let why = match youtube::source_for(track, true) {
            None => Some("noobify has no way to download this one".to_owned()),
            Some(source) => failure(&youtube::key_of(&source)).map(|f| f.why),
        };
        if let Some(why) = why {
            t.failed += 1;
            out.push((track.clone(), why));
        }
    }
    (t, out)
}

// ---- The line of songs wanted, and the one thread that brings them in.

#[derive(Default)]
struct Line {
    /// The songs wanted, by key, in the order they come.
    songs: Vec<(String, Source)>,
    /// Something changed (more wanted, a song to try again): look at once.
    kicked: bool,
    /// What holds downloads back, as of the last look.
    hold: Option<Hold>,
    /// The song coming in now, in words.
    now: Option<String>,
}

static LINE: Mutex<Option<Line>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();

fn line<R>(f: impl FnOnce(&mut Line) -> R) -> R {
    let mut guard = LINE.lock().unwrap();
    f(guard.get_or_insert_with(Line::default))
}

/// Wants these songs in the bank: `first` ahead of the rest (a page downloaded just
/// now, a song just liked), else after them. One already wanted isn't wanted twice:
/// a downloaded page is offered again every time it is opened.
pub fn want(first: bool, sources: Vec<Source>) {
    start();
    line(|l| {
        add(l, first, sources);
        l.kicked = true;
    });
    WAKE.notify_all();
}

fn add(l: &mut Line, first: bool, sources: Vec<Source>) {
    let mut fresh: Vec<(String, Source)> = Vec::new();
    for source in sources {
        let key = youtube::key_of(&source);
        match l.songs.iter().position(|(k, _)| *k == key) {
            Some(at) if first => fresh.push(l.songs.remove(at)),
            Some(_) => {}
            None if !fresh.iter().any(|(k, _)| *k == key) => fresh.push((key, source)),
            None => {}
        }
    }
    if first {
        l.songs.splice(0..0, fresh);
    } else {
        l.songs.extend(fresh);
    }
}

/// No longer wants these songs (a download undone, a song unliked).
pub fn unwant(keys: &[String]) {
    line(|l| l.songs.retain(|(k, _)| !keys.contains(k)));
}

/// Tries a song that couldn't be had again now, ahead of the rest.
pub fn try_again(key: &str) {
    failed(|all| {
        if let Some(note) = all.get_mut(key) {
            note.next = 0;
            if let Ok(json) = serde_json::to_vec(note) {
                let _ = crate::config::save(note_file(key), json);
            }
        }
    });
    line(|l| {
        if let Some(at) = l.songs.iter().position(|(k, _)| k == key) {
            let song = l.songs.remove(at);
            l.songs.insert(0, song);
        }
        l.kicked = true;
    });
    WAKE.notify_all();
}

/// What holds downloads back now, if anything. (YouTube's limit as it is now, not as
/// the line last looked: it looks only every half a minute while it waits, and not
/// at all before noobify has started up.)
pub fn hold() -> Option<Hold> {
    match line(|l| l.hold) {
        Some(Hold::Limited(_) | Hold::Pacing) | None if youtube::refused() => Some(Hold::Limited(youtube::refused_minutes())),
        Some(Hold::Limited(_)) => None,
        other => other,
    }
}

/// The song coming in now, in words.
pub fn coming_in() -> Option<String> {
    line(|l| l.now.clone())
}

/// The songs waiting to come in, by key, in the order they will.
pub fn waiting() -> Vec<String> {
    line(|l| l.songs.iter().map(|(k, _)| k.clone()).collect())
}

/// The songs a stand-in was looked for on SoundCloud for, during this hold of
/// YouTube's: each is looked for once a hold.
static LOOKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// YouTube answers again: what waited for it goes on at once (the line would only
/// have looked in half a minute), stand-ins first given way to YouTube's copies.
pub(crate) fn lifted() {
    LOOKED.lock().unwrap().clear();
    line(|l| l.kicked = true);
    WAKE.notify_all();
}

/// Whether a song wanted may be brought in now. `youtube`: it comes from YouTube
/// (else SoundCloud, its own song, held back only by SoundCloud's own limit,
/// `sound_limited`). `held` is what holds YouTube's songs back, if anything; `stand_in`
/// that a stand-in is here for it, `can_stand_in` that one could be looked for, and
/// `looked` that one was this hold.
fn may_go(youtube: bool, held: Option<Hold>, stand_in: bool, can_stand_in: bool, looked: bool, sound_limited: bool) -> bool {
    match held {
        _ if !youtube => !sound_limited,
        // Nothing is asked of YouTube: only SoundCloud, once, for the release itself.
        Some(Hold::Limited(_)) => !stand_in && can_stand_in && !looked && !sound_limited,
        Some(_) => false,
        // (A stand-in here gives way to YouTube's copy: see `youtube::swap_in`.)
        None => true,
    }
}


/// After a song has come in (or couldn't), before the next is asked for.
#[cfg(not(test))]
const BETWEEN: Duration = Duration::from_secs(10);
#[cfg(test)]
const BETWEEN: Duration = Duration::from_millis(10);
/// How often the line looks again while something holds it back.
const HELD: Duration = Duration::from_secs(30);
/// How often it looks for songs that have come due again, with nothing else to do.
const RESTING: Duration = Duration::from_secs(300);

fn start() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        crate::pool::spawn(run);
    });
}

/// Waits `long`, or less if more is wanted meanwhile.
fn rest(long: Duration) {
    let guard = LINE.lock().unwrap();
    let (mut guard, _) = WAKE.wait_timeout_while(guard, long, |l| !l.as_ref().is_some_and(|l| l.kicked)).unwrap();
    if let Some(l) = guard.as_mut() {
        l.kicked = false;
    }
}

/// The next song to bring in: the first wanted one that isn't here, and that couldn't
/// be had before only if its time to try again has come. Those here are let go of.
fn next(now: u64, held: Option<Hold>) -> Option<(String, Source)> {
    let playing = youtube::playing_key();
    // (Looked over outside the lock: the bank is asked after each song, and the
    // Download button asks after the line every frame.)
    let songs = line(|l| l.songs.clone());
    let here: Vec<String> = songs.iter().filter(|(_, source)| youtube::is_here(source)).map(|(key, _)| key.clone()).collect();
    for key in &here {
        cleared(key);
    }
    if !here.is_empty() {
        let gone: std::collections::HashSet<&String> = here.iter().collect();
        line(|l| l.songs.retain(|(k, _)| !gone.contains(k)));
    }
    let here: std::collections::HashSet<String> = here.into_iter().collect();
    // (Not the song playing: it is coming in already, or is played from as it is.)
    let looked = LOOKED.lock().unwrap().clone();
    let sound_limited = crate::limits::SOUNDCLOUD.limited();
    songs.into_iter().find(|(key, source)| {
        !here.contains(key)
            && playing.as_deref() != Some(key.as_str())
            && failure(key).is_none_or(|f| f.due(now))
            && may_go(youtube::from_youtube(source), held, youtube::is_stand_in(key), youtube::can_stand_in(source), looked.contains(key), sound_limited)
    })
}

fn run() {
    // (Not before noobify has started up: its first page and song go first.)
    crate::jobs::wait_turn(crate::jobs::Pri::Idle);
    loop {
        let full = crate::bank::free().is_some_and(|f| f < crate::bank::reserve() + 200_000_000);
        let limited = youtube::refused().then(youtube::refused_minutes);
        // (Only looked up when there is something to say it for.)
        let wanted = line(|l| !l.songs.is_empty());
        // What holds every download back, and what holds back only YouTube's.
        let hold = if paused() {
            Some(Hold::Paused)
        } else if !crate::bank_place::ready() || crate::bank_place::moving() {
            Some(Hold::NoDrive)
        } else if wanted { gate(full, None, crate::net::may(crate::net::Turn::Downloads), 0) } else { None };
        let held = if wanted { gate(false, limited, true, youtube::asks_of(&["page", "audio", "video"], Duration::from_secs(600))) } else { None };
        // (Said once as the drive fills, not at every look.)
        if hold == Some(Hold::Full) && line(|l| l.hold) != Some(Hold::Full) {
            crate::bank::STOPPED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        line(|l| l.hold = hold.or(held));
        if hold.is_some() {
            rest(HELD);
            continue;
        }
        let Some((key, source)) = next(crate::now_secs(), held) else {
            rest(if held.is_some() { HELD } else { RESTING });
            continue;
        };
        if limited.is_some() && youtube::from_youtube(&source) {
            LOOKED.lock().unwrap().push(key.clone());
        } else if youtube::from_youtube(&source) {
            // A steady pace, and only so many an hour (see `steady`): the hour's number
            // reached is said as pacing, the gap between two is not.
            let (wait, capped) = crate::steady::download_turn();
            if wait > 0 {
                if capped {
                    line(|l| l.hold = Some(Hold::Pacing));
                }
                rest(Duration::from_secs(wait));
                continue;
            }
            crate::steady::download_begun();
        }
        line(|l| l.now = Some(youtube::words(&source)));
        let (tx, rx) = std::sync::mpsc::channel();
        crate::jobs::fetch(crate::jobs::Pri::Idle, move || {
            let _ = tx.send(youtube::bring(source));
        });
        // (A job that panicked sends nothing: taken as stopped, and tried again.)
        let brought = rx.recv().unwrap_or(youtube::Brought::Stopped);
        line(|l| l.now = None);
        match brought {
            youtube::Brought::Here => {
                cleared(&key);
                continue;
            }
            youtube::Brought::Got => cleared(&key),
            youtube::Brought::Failed(why) => note_failure(&key, &why),
            // Held back (the gate says why on its next look), or let go of: as it was.
            youtube::Brought::Waiting | youtube::Brought::Stopped => {}
        }
        rest(BETWEEN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_not_noted_while_the_banks_drive_is_away() {
        let key = "sp-note-while-unplugged-test";
        crate::bank_place::pretend(false, true);
        note_failure(key, "Could not play this video");
        crate::bank_place::pretend(false, false);
        assert_eq!(failure(key), None, "no backoff against the song");
        assert!(!note_file(key).exists(), "nothing written");
    }

    #[test]
    fn a_song_that_keeps_failing_is_tried_less_and_less() {
        let first = Failure::after(None, "This video was taken down", 1000);
        assert_eq!((first.tries, first.next), (1, 1000 + 600));
        assert!(!first.due(1000 + 599) && first.due(1000 + 600));
        let second = Failure::after(Some(&first), "Could not play this video", 2000);
        assert_eq!((second.tries, second.next, second.why.as_str()), (2, 2000 + 3600, "Could not play this video"));
        let mut note = second;
        for _ in 0..10 {
            note = Failure::after(Some(&note), "gone", 0);
        }
        // Never more than every three days, and never given up on altogether.
        assert_eq!(note.next, 3 * 86_400);
        assert_eq!(backoff(0), backoff(1));
    }

    #[test]
    fn the_note_says_nothing_but_why_and_when() {
        let note = Failure::after(None, "This video is private", 50);
        let json = serde_json::to_value(&note).unwrap();
        let mut fields: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
        fields.sort();
        assert_eq!(fields, ["next", "tries", "why"]);
        assert_eq!(serde_json::from_value::<Failure>(json).unwrap(), note);
    }

    #[test]
    fn what_holds_downloads_back() {
        assert_eq!(gate(false, None, true, 0), None);
        assert_eq!(gate(false, None, true, GENTLE - 1), None);
        // YouTube's own limit is waited out, and said with the minutes left.
        assert_eq!(gate(false, Some(12), true, 0), Some(Hold::Limited(12)));
        assert_eq!(gate(false, Some(0), true, 0), Some(Hold::Limited(1)));
        // Busy asking: the next song waits, well before YouTube would mind.
        assert_eq!(gate(false, None, true, GENTLE), Some(Hold::Pacing));
        // A full drive matters most, then the internet: YouTube can't be asked anyway.
        assert_eq!(gate(true, Some(5), false, 40), Some(Hold::Full));
        assert_eq!(gate(false, Some(5), false, 40), Some(Hold::Offline));
        assert!(GENTLE < 30, "downloads must hold back before the pace turns busy");
    }

    /// While YouTube limits noobify its songs wait (each may be looked for on
    /// SoundCloud once), SoundCloud's own come as usual, and once it answers every one
    /// goes on, a stand-in here making way for YouTube's copy.
    #[test]
    fn only_youtubes_songs_wait_while_it_limits_noobify() {
        let limited = Some(Hold::Limited(38));
        // (youtube, held, stand-in here, could have one, looked for this hold, SoundCloud limited)
        assert!(!may_go(true, limited, false, false, false, false), "asked of YouTube while it limits noobify");
        assert!(may_go(true, limited, false, true, false, false), "a stand-in is looked for once");
        assert!(!may_go(true, limited, false, true, true, false), "and only once a hold");
        assert!(!may_go(true, limited, true, true, false, false), "a stand-in here is the song for now");
        assert!(!may_go(true, limited, false, true, false, true), "SoundCloud limits noobify too");
        // SoundCloud's own songs come whatever YouTube does, unless SoundCloud limits.
        assert!(may_go(false, limited, false, false, false, false));
        assert!(may_go(false, Some(Hold::Pacing), false, false, false, false));
        assert!(!may_go(false, None, false, false, false, true));
        // Going gently: YouTube's wait.
        assert!(!may_go(true, Some(Hold::Pacing), false, true, false, false));
        // YouTube answers: all go on by themselves, a stand-in to be swapped too.
        assert!(may_go(true, None, false, false, true, false));
        assert!(may_go(true, None, true, false, false, false));
    }

    #[test]
    fn the_badge_says_how_far_it_has_come_in_a_few_words() {
        let t = |done, failed, total| Tally { done, failed, total, ..Default::default() };
        assert_eq!(badge(t(500, 0, 500), None), (concat!("On ", crate::os::this_pc!()).to_owned(), Standing::Done));
        assert_eq!(badge(t(0, 0, 0), None).1, Standing::Done);
        assert_eq!(badge(t(458, 3, 500), None), (counted(458, 500), Standing::Coming));
        assert_eq!(badge(t(458, 0, 500), Some(Hold::Pacing)).1, Standing::Coming);
        for hold in [Hold::Limited(38), Hold::Paused, Hold::Offline, Hold::Full] {
            assert_eq!(badge(t(495, 2, 506), Some(hold)), (counted(495, 506), Standing::Held));
        }
        // Everything that could come has: what's missing is said, not waited on.
        assert_eq!(badge(t(497, 3, 500), Some(Hold::Offline)).1, Standing::Short);
        // Short enough for the header whatever holds it back: the why is the panel's.
        assert!(badge(t(12_345, 7, 12_399), Some(Hold::Limited(38))).0.chars().count() <= 26);
        assert!(hold_said(Hold::Limited(38), "5 GB").contains("Resumes by itself in about 38 min. Nothing is lost."));
        assert!(hold_said(Hold::Limited(1440), "5 GB").contains("in about 24 hours."));
    }

    /// Every list's Download button: plain until the list is downloaded, however many of
    /// its songs are here already, and Liked Songs' own badge once it is, whatever kind
    /// of list.
    #[test]
    fn every_lists_button_says_where_its_songs_stand() {
        let t = |done, failed, total| Tally { done, failed, total, ..Default::default() };
        // Not kept.
        assert_eq!(button(false, t(0, 0, 12), None), Button::Plain);
        assert_eq!(button(false, t(0, 3, 12), Some(Hold::Limited(38))), Button::Plain, "nothing here, nothing to say");
        // Songs only played or fetched ahead are here, but the list isn't downloading.
        assert_eq!(button(false, t(5, 0, 6), None), Button::Plain);
        assert_eq!(button(false, t(6, 0, 6), None), Button::Plain);
        assert_eq!(button(false, t(5, 0, 6), Some(Hold::Limited(38))), Button::Plain);
        assert_eq!(button(false, t(0, 0, 0), None), Button::Plain);
        // Kept: exactly Liked Songs' badge, in every state.
        for (tally, hold) in [(t(495, 2, 506), None), (t(495, 2, 506), Some(Hold::Limited(38))), (t(506, 0, 506), None), (t(497, 3, 500), Some(Hold::Offline)), (t(0, 0, 6), Some(Hold::Pacing))] {
            let (words, standing) = badge(tally, hold);
            assert_eq!(button(true, tally, hold), Button::Kept(words, standing));
        }
        assert_eq!(button(true, t(3, 0, 6), None), Button::Kept(counted(3, 6), Standing::Coming));
        assert_eq!(button(true, t(3, 0, 6), Some(Hold::Limited(38))), Button::Kept(counted(3, 6), Standing::Held));
        assert_eq!(button(true, t(6, 0, 6), None), Button::Kept(concat!("On ", crate::os::this_pc!()).to_owned(), Standing::Done));
    }

    /// A list of the listener's own music files is on this PC by its nature: it says so
    /// rather than offering to download it, also with songs downloaded on purpose among
    /// them. Songs only cached (played, fetched ahead) still leave a plain Download.
    #[test]
    fn a_list_of_local_files_says_on_this_pc() {
        let t = |done, total, local, kept| Tally { done, total, local, kept, ..Default::default() };
        assert_eq!(button(false, t(8, 8, 8, 0), None), Button::Here, "only local files");
        assert_eq!(button(false, t(8, 8, 5, 3), None), Button::Here, "local files and kept songs");
        assert_eq!(button(false, t(8, 8, 5, 2), None), Button::Plain, "a streamed song only cached");
        assert_eq!(button(false, t(7, 8, 5, 2), None), Button::Plain, "a streamed song not here");
        assert_eq!(button(false, t(7, 8, 7, 0), None), Button::Plain, "a local file gone missing isn't counted as here");
        assert_eq!(button(false, t(6, 6, 0, 0), None), Button::Plain, "streamed songs all cached");
        assert_eq!(button(false, t(0, 0, 0, 0), None), Button::Plain);
        // A kept list keeps Liked Songs' badge.
        assert_eq!(button(true, t(8, 8, 8, 0), None), Button::Kept(concat!("On ", crate::os::this_pc!()).to_owned(), Standing::Done));
    }

    #[test]
    fn why_a_song_couldnt_come_is_said_plainly() {
        assert_eq!(plain_reason("YouTube keeps this video behind an age check, and no other upload of the song, on YouTube or SoundCloud, would give it"), "Age-restricted on YouTube");
        assert_eq!(plain_reason("Neither this upload nor any other of the song, on YouTube or SoundCloud, would give it"), "No copy found");
        assert_eq!(plain_reason("This video is private"), "Private on YouTube");
        assert_eq!(plain_reason("This video was taken down"), "Removed from YouTube");
        // (A SoundCloud track's is said of SoundCloud: see `youtube::reason_for`.)
        assert_eq!(plain_reason("This SoundCloud track is private"), "Private on SoundCloud");
        assert_eq!(plain_reason("This SoundCloud track was taken down"), "Removed from SoundCloud");
        assert_eq!(plain_reason("This video is private, and no other upload of the song, on YouTube or SoundCloud, would give it"), "Private on YouTube");
        assert_eq!(plain_reason("This video is blocked in your country"), "Blocked in your country");
        assert_eq!(plain_reason("noobify has no way to download this one"), "Can't be downloaded");
        assert_eq!(plain_reason("YouTube didn't send this song in time"), "YouTube didn't send it");
        assert_eq!(plain_reason("SoundCloud didn't send this song in time"), "SoundCloud didn't send it");
        assert_eq!(plain_reason("SoundCloud sent nothing for this track"), "SoundCloud didn't send it");
    }

    #[test]
    fn a_song_is_wanted_once_and_a_fresh_download_goes_first() {
        let song = |id: &str| Source::Video(format!("test-{id}"), None);
        let keys = || line(|l| l.songs.iter().map(|(k, _)| k.clone()).filter(|k| k.starts_with("yt_test-")).collect::<Vec<_>>());
        // (The line's own thread is not started here: nothing is fetched.)
        let add = |first: bool, ids: &[&str]| line(|l| add(l, first, ids.iter().map(|id| song(id)).collect()));
        add(false, &["a", "b", "c"]);
        add(false, &["b", "c", "d", "d"]);
        assert_eq!(keys(), ["yt_test-a", "yt_test-b", "yt_test-c", "yt_test-d"]);
        add(true, &["c", "e"]);
        assert_eq!(keys(), ["yt_test-c", "yt_test-e", "yt_test-a", "yt_test-b", "yt_test-d"]);
        unwant(&["yt_test-a".to_owned(), "yt_test-e".to_owned()]);
        assert_eq!(keys(), ["yt_test-c", "yt_test-b", "yt_test-d"]);
        unwant(&keys());
    }
}
