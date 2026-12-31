//! Playback engine: the songs' sound (the bank, YouTube, SoundCloud, files here) and the
//! Spotify session read through for the library, on a background runtime, with the
//! queue kept here so tracks keep advancing even when the window is not repainting.

use crate::Locked;
use crate::api::{Album, Api, Card, Track};
use crate::youtube;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::Metadata;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Clone, Copy, PartialEq)]
pub enum Repeat {
    Off,
    All,
    Track,
}

/// Counts the versions chosen by hand (see `State::version_asked`).
static VERSIONS: AtomicU64 = AtomicU64::new(0);

pub struct State {
    pub queue: Vec<Track>,
    pub index: Option<usize>,
    pub playing: bool,
    pub loading: bool,
    shuffle: bool,
    pub repeat: Repeat,
    pub error: Option<String>,
    /// The song now couldn't be played (`error` says why: YouTube limiting this PC,
    /// say), as against paused. Until another song, or this one again, is started.
    pub failed: bool,
    /// Why the song now is taking long to start, once it has been a while (see
    /// `Cmd::Overdue`); the player bar says so in place of the artist.
    pub slow: Option<String>,
    /// The songs (by uri) another version was chosen for, still on its way (see
    /// `Cmd::Rematch`): the number of the last one chosen for each, and whether the one
    /// here plays on meanwhile, which the player bar says in place of the artist.
    versions: std::collections::HashMap<String, (u64, bool)>,
    /// The queue ran out; pressing play starts the current track over.
    pub ended: bool,
    pos_ms: u32,
    pos_at: Instant,
    /// Real wall-clock milliseconds heard of the current song (excludes seeks).
    heard_ms: u32,
    /// Shuffle's play order: every queue index once, the song playing at `at`. It is
    /// dealt once, when shuffle goes on or a new queue starts, so going back and forth
    /// walks the same order (as in any music player) and what is fetched ahead is what
    /// plays. Kept only while shuffle is on.
    order: Vec<usize>,
    at: usize,
    rng: u64,
    /// Songs the player queued by itself when the queue ran out (songs like the one
    /// playing), by uri: about ten to come all along (see `autoplay`). They stand in
    /// until the listener queues something: then the ones still to come wait unseen
    /// again (in `picks`), and the queue is the listener's own until it runs out and
    /// they come back.
    auto: std::collections::HashSet<String>,
    /// Autoplay's songs waiting unseen, and when it asks for more (see `autoplay`).
    picks: crate::autoplay::Picks,
    /// Songs the listener queued themselves, still to come, by uri: their own queue,
    /// played right after the song playing and before the rest of what was started (a
    /// playlist, an album, a page's songs), each new one after the last. A song leaves
    /// it as it starts.
    mine: std::collections::HashSet<String>,
    /// The song (by uri) playing its music video's own sound in place of the record's,
    /// which video that is, and how long it is (ms, 0 if not known): see
    /// `video::voice`. The song then runs by the video's clock and to its length.
    voice: Option<(String, String, u32)>,
    /// The song (by uri) whose sound plays here, and how long
    /// that audio really is (ms), read from its whole file (see `youtube::Event::Length`):
    /// a file can run a few seconds longer or shorter than the catalogue says, and the
    /// song runs to the end of what is heard.
    audio_len: Option<(String, u32)>,
    /// Counts each switch of sound let go by the player itself, and each start of a
    /// song: one asked of it (see `PlayerHandle::revoice`) is no longer on its way, and
    /// may be asked again.
    revoices: u64,
    /// Smart shuffle: whether it is on, and the songs it mixed in (see `smart_fill`).
    smart: Smart,
    /// What shuffle's deal knows of the queue's songs, by uri (see `shuffle::deal`):
    /// gathered before the state is locked, as a list is played or shuffle turned on.
    hints: std::collections::HashMap<String, crate::shuffle::Hint>,
    /// Songs that play once, by uri, not each time Repeat goes round: the ones the
    /// listener queued (Add to queue, Play next), autoplay's and smart shuffle's.
    /// Repeat loops what plays from the list (see `drop_once`).
    once: std::collections::HashSet<String>,
    /// The last `step` went round to the start again (under Repeat: all).
    lapped: bool,
    /// How the queue goes on while a service isn't answering (see `Going`).
    going: Going,
}

/// How the queue goes on while a service isn't answering (see `resilience`). Written
/// by the queue's own moves (`State::advance_from`, `select`, `fresh_run`) and by the
/// player when a song fails (`Engine::song_failed`, `Engine::go_on`); nothing else.
#[derive(Default)]
struct Going {
    /// A song of this PC's playing while the queue waits for its services: the song
    /// now (see `State::current`), never one of the queue's. So it is never saved with
    /// the queue, shown as queued, nor sent to a party or a room.
    bridge: Option<Track>,
    /// The last few played so, by uri: not picked again straight away.
    bridged: Vec<String>,
    /// Songs passed over because their service wasn't answering, in the order they
    /// would have played: each plays once when it answers again, and then the queue
    /// goes on from where it was. At most `resilience::OWED_MOST`. Each is one entry
    /// of the queue (its tag, see `tags`, and its uri): the same song queued twice is
    /// two entries, and only the one passed over is owed.
    owed: std::collections::VecDeque<(u64, String)>,
    /// One of those is playing: the entry the queue goes on from after it.
    detour: Option<(u64, String)>,
    /// The song that failed is not tried again by hand: it failed a second time, and
    /// the queue is moving on from it (see `State::can_retry`).
    retired: bool,
    /// One tag for each entry of the queue, in the queue's order: who an entry is,
    /// whatever is put in or taken out around it and however the queue is shuffled
    /// (shuffle deals an order, never moves entries). Kept by every change of the
    /// queue (see `State::tag_in`, `tag_out`); one that didn't keep them leaves them a
    /// different length, and they are dealt afresh, nothing owed (see `tags_kept`).
    tags: Vec<u64>,
    /// The last tag dealt.
    tagged: u64,
    /// The queue's own move now on passes over what is only held back too (see
    /// `State::advance_held`), not trying it "all the same".
    strict: bool,
}

/// How many songs played while the queue waited are not picked again straight away.
const BRIDGED_KEPT: usize = 20;

/// Whether a song of the queue's is started when its turn comes by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Turn {
    Now,
    /// Its service limits noobify, or this PC is offline: passed over for one that
    /// plays without it, and tried all the same when there is none.
    Limited,
    /// Its service isn't answering (its breaker is open): passed over, and owed.
    Unanswering,
    /// It failed for good this session: never by itself.
    Never,
}

/// The service a song not on this PC is asked of; none for a file of this PC's.
fn needs(t: &Track) -> Option<crate::resilience::Provider> {
    use crate::resilience::Provider;
    if t.uri.starts_with("soundcloud:") || youtube::chose_sound(t) {
        Some(Provider::SoundCloud)
    } else if crate::local::is_local(&t.uri) {
        None
    } else {
        Some(Provider::YouTube)
    }
}

fn turn_of(t: &Track) -> Turn {
    if crate::resilience::quarantined(&t.uri) {
        return Turn::Never;
    }
    // (As `Engine::listening_along` and `hosting` are a test's own: see `along`.)
    if playable_now(t) {
        return Turn::Now;
    }
    if !crate::net::up() {
        return Turn::Limited;
    }
    match needs(t) {
        Some(p) if crate::resilience::down(p) => Turn::Unanswering,
        Some(p) if youtube::limiter(p).limited() || youtube::refused() => Turn::Limited,
        _ => Turn::Now,
    }
}

/// What Clear took out of the queue (see `State::clear_upcoming`), for Undo.
pub struct Cleared {
    /// In the order they would have played.
    songs: Vec<Track>,
    /// Those smart shuffle had mixed in, by uri: they come back as its suggestions.
    picks: std::collections::HashSet<String>,
    /// Those that played once (see `State::once`), by uri.
    once: std::collections::HashSet<String>,
}

impl Cleared {
    pub fn len(&self) -> usize {
        self.songs.len()
    }
}

/// Smart shuffle's bookkeeping (see `State::smart_fill`).
#[derive(Default)]
struct Smart {
    /// On (with shuffle on too: smart shuffle is a kind of shuffle).
    on: bool,
    /// The songs it mixed into the queue, by uri: marked as its suggestions.
    songs: std::collections::HashSet<String>,
    /// The list's songs batches were asked for this run: each is asked about once,
    /// so the suggestions follow the whole list, not only the song playing.
    seeds: std::collections::HashSet<String>,
    /// The artists of the last few seeds (boiled down), so the next is by another.
    seed_artists: std::collections::VecDeque<String>,
    /// How far ahead each song waiting goes, by uri (see `shuffle::fit`): judged as its
    /// batch came. One not judged goes in its batch's order, behind those judged new.
    fit: std::collections::HashMap<String, f32>,
    /// Listener's cached `"upload:remix"` affinity score (refreshed off-lock in `ask_picks`).
    remix_score: f32,
}

/// How many seeds' artists smart shuffle steers the next seed away from.
const SEED_ARTISTS: usize = 4;

impl State {
    /// What is said of the song now while the version chosen for it is on its way and
    /// the one here plays on.
    pub fn version_coming(&self) -> Option<&'static str> {
        self.current().and_then(|t| self.versions.get(&t.uri)).filter(|(_, plays_on)| *plays_on).map(|_| "Getting the version you chose\u{2026}")
    }

    /// Another version was chosen for the song `uri`: its number (see `versions`).
    fn version_asked(&mut self, uri: &str, plays_on: bool) -> u64 {
        let number = VERSIONS.fetch_add(1, Ordering::SeqCst) + 1;
        self.versions.insert(uri.to_owned(), (number, plays_on));
        number
    }

    /// The version `number` of the song `uri` has come, or couldn't. False, and nothing
    /// said, if another was chosen for that song since: that one is on its way. Another
    /// song's comes and goes without a word on this one's.
    fn version_came(&mut self, uri: &str, number: u64, used: Result<(), String>) -> bool {
        if self.versions.get(uri).is_none_or(|(last, _)| *last != number) {
            return false;
        }
        self.versions.remove(uri);
        // (Of a song elsewhere in the queue, never over what is said of the one on.)
        if let Err(why) = used {
            if self.error.is_none() || self.current().is_some_and(|t| t.uri == uri) {
                self.error = Some(why);
            }
        }
        true
    }

    /// The song now: the queue's, or the one of this PC's playing while the queue
    /// waits for its services (see `Going::bridge`).
    pub fn current(&self) -> Option<&Track> {
        self.going.bridge.as_ref().or_else(|| self.queue.get(self.index?))
    }

    /// Whether a song of this PC's plays in place of the queue's (see `Going::bridge`).
    pub fn bridging(&self) -> bool {
        self.going.bridge.is_some()
    }

    /// Whether the song that failed may be tried again by hand: not once it has failed
    /// a second time and the queue is moving on (see `Engine::song_failed`).
    pub fn can_retry(&self) -> bool {
        self.failed && !self.going.retired
    }

    /// Whether every entry of the queue has its tag (see `Going::tags`); if not (the
    /// queue was changed by something that keeps none), they are dealt afresh, and
    /// nothing is owed or gone back to: what the old ones named is no longer known.
    fn tags_kept(&mut self) {
        if self.going.tags.len() != self.queue.len() {
            let from = self.going.tagged;
            self.going.tags = (1..=self.queue.len() as u64).map(|i| from + i).collect();
            self.going.tagged = from + self.queue.len() as u64;
            (self.going.owed, self.going.detour) = (Default::default(), None);
        }
    }

    /// An entry was put into the queue at `pos` (the queue has it already).
    fn tag_in(&mut self, pos: usize) {
        if self.going.tags.len() + 1 == self.queue.len() && pos <= self.going.tags.len() {
            self.going.tagged += 1;
            self.going.tags.insert(pos, self.going.tagged);
        }
    }

    /// The entry at `pos` was taken out of the queue (the queue is without it already).
    fn tag_out(&mut self, pos: usize) -> Option<u64> {
        (self.going.tags.len() == self.queue.len() + 1 && pos < self.going.tags.len()).then(|| self.going.tags.remove(pos))
    }

    /// Where the entry tagged `tag` is in the queue now, if it is still there and still
    /// the song `uri`.
    fn entry(&self, tag: u64, uri: &str) -> Option<usize> {
        if self.going.tags.len() != self.queue.len() {
            return None;
        }
        self.going.tags.iter().position(|t| *t == tag).filter(|&i| self.queue[i].uri == uri)
    }

    /// The queue's entry `i` waits for its service to answer again (see `Going::owed`),
    /// after those waiting already. Past `resilience::OWED_MOST`, the newest is not
    /// kept: those waiting longest play first.
    fn owe(&mut self, i: usize) {
        self.tags_kept();
        let (Some(&tag), Some(t)) = (self.going.tags.get(i), self.queue.get(i)) else { return };
        if !self.going.owed.iter().any(|(owed, _)| *owed == tag) && self.going.owed.len() < crate::resilience::OWED_MOST {
            self.going.owed.push_back((tag, t.uri.clone()));
        }
    }

    /// The queue's entry `i` played: owed no longer.
    fn paid(&mut self, i: usize) {
        if let Some(&tag) = self.going.tags.get(i).filter(|_| self.going.tags.len() == self.queue.len()) {
            self.going.owed.retain(|(owed, _)| *owed != tag);
        }
    }

    /// The first entry owed whose service answers again. It stays owed until it plays
    /// (see `paid`): tried and failing again, it keeps its place among them. Those no
    /// longer in the queue, or failed for good since, are owed no more.
    fn owed_due(&mut self) -> Option<usize> {
        self.tags_kept();
        let owed = std::mem::take(&mut self.going.owed);
        let places: Vec<((u64, String), usize, Turn)> = owed.into_iter().filter_map(|(tag, uri)| self.entry(tag, &uri).map(|i| ((tag, uri), i, turn_of(&self.queue[i])))).filter(|(_, _, turn)| *turn != Turn::Never).collect();
        let due = places.iter().find(|(_, _, turn)| *turn == Turn::Now).map(|(_, i, _)| *i);
        self.going.owed = places.into_iter().map(|(owed, ..)| owed).collect();
        due
    }

    /// Whether the queue waits on a service that isn't answering: a song owed, the
    /// queue's own song now, or one to come.
    fn stalled(&self) -> bool {
        let waits = |t: &Track| turn_of(t) == Turn::Unanswering;
        self.going.owed.iter().any(|(tag, uri)| self.entry(*tag, uri).is_some_and(|i| turn_of(&self.queue[i]) != Turn::Never))
            || self.index.and_then(|i| self.queue.get(i)).is_some_and(waits)
            || self.coming(self.queue.len()).iter().any(waits)
    }

    /// The first song the queue waits on whose service is due its trial (its breaker
    /// open, the wait over): one owed, else the queue's own song now. See
    /// `Engine::trial_ahead`.
    fn waiting_due(&mut self) -> Option<(u64, Track)> {
        self.tags_kept();
        let due = |t: &Track| !crate::resilience::quarantined(&t.uri) && !youtube::is_banked(t) && needs(t).is_some_and(|p| crate::resilience::due(p));
        let owed: Vec<usize> = self.going.owed.iter().filter_map(|(tag, uri)| self.entry(*tag, uri)).collect();
        owed.into_iter().chain(self.index).filter_map(|i| Some((*self.going.tags.get(i)?, self.queue.get(i)?))).find(|(_, t)| due(t)).map(|(tag, t)| (tag, t.clone()))
    }

    /// Whether the queue still waits on its entry `tag`, the song `uri`: it is there,
    /// and owed or the queue's own song now. Not once cleared or taken out (see
    /// `Engine::trial_wanted`).
    fn waits_on(&self, tag: u64, uri: &str) -> bool {
        self.entry(tag, uri).is_some_and(|i| self.index == Some(i) || self.going.owed.iter().any(|(owed, _)| *owed == tag))
    }

    /// A song of this PC's is the song now, to be started, the queue staying where it
    /// is (see `Going::bridge`).
    fn bridge(&mut self, t: Track) {
        self.going.bridged.push(t.uri.clone());
        if self.going.bridged.len() > BRIDGED_KEPT {
            self.going.bridged.remove(0);
        }
        self.going.bridge = Some(t);
        self.audio_len = None;
        self.ended = false;
        self.pos_ms = 0;
        self.pos_at = Instant::now();
        self.heard_ms = 0;
        (self.loading, self.failed, self.slow) = (true, false, None);
    }

    /// The song playing now and whether smart shuffle mixed it in: read together, as
    /// `rows` reads the songs to come, so the Now playing row never shows one song
    /// with another's mark.
    pub fn now(&self) -> Option<(Track, bool)> {
        self.current().map(|t| (t.clone(), self.suggested(&t.uri)))
    }

    pub fn position_ms(&self) -> u32 {
        let extra = if self.playing && !self.loading { self.pos_at.elapsed().as_millis() as u32 } else { 0 };
        // (A length of 0 means it is not known yet, not that the song is over.)
        let dur = Some(self.length_ms()).filter(|ms| *ms > 0).unwrap_or(u32::MAX);
        (self.pos_ms + extra).min(dur)
    }

    /// See `revoices`: a switch of sound asked before this changed isn't on its way.
    pub fn revoices(&self) -> u64 {
        self.revoices
    }

    /// The music video whose own sound the song playing plays, if it does (see
    /// `video::voice`): its clock is then the video's.
    pub fn voiced(&self) -> Option<&str> {
        self.voice.as_ref().filter(|(uri, ..)| self.current().is_some_and(|t| t.uri == *uri)).map(|(_, id, _)| id.as_str())
    }

    /// How long the song playing is, in ms (0 if not known): its video's length while
    /// it plays the video's own sound, else its audio's own as read from the file (see
    /// `audio_len`), else the catalogue's.
    pub fn length_ms(&self) -> u32 {
        let on = |uri: &str| self.current().is_some_and(|t| t.uri == uri);
        match (&self.voice, &self.audio_len) {
            (Some((uri, _, ms)), _) if *ms > 0 && on(uri) => *ms,
            (_, Some((uri, ms))) if *ms > 0 && on(uri) => *ms,
            _ => self.current().map_or(0, |t| t.duration_ms),
        }
    }

    /// The real length of the song `uri`'s audio playing here (ms), read from its file:
    /// what the song runs to (see `length_ms`). A song whose length the catalogue
    /// doesn't know takes it as its own too.
    fn heard_length(&mut self, uri: &str, ms: u32) {
        if ms == 0 {
            return;
        }
        self.audio_len = Some((uri.to_owned(), ms));
        self.queue.iter_mut().filter(|t| t.uri == uri && t.duration_ms == 0).for_each(|t| t.duration_ms = ms);
    }

    fn accrue_heard_at(&mut self, now: Instant) {
        if self.playing && !self.loading {
            let extra = now.saturating_duration_since(self.pos_at).as_millis().min(u32::MAX as u128) as u32;
            self.heard_ms = self.heard_ms.saturating_add(extra);
        }
    }

    fn accrue_heard(&mut self) {
        self.accrue_heard_at(Instant::now());
    }

    fn heard_ms_at(&self, now: Instant) -> u32 {
        let extra = if self.playing && !self.loading { now.saturating_duration_since(self.pos_at).as_millis().min(u32::MAX as u128) as u32 } else { 0 };
        let total = self.heard_ms.saturating_add(extra);
        if total == 0 && !self.playing { self.pos_ms } else { total }
    }

    fn heard_ms_now(&self) -> u32 {
        self.heard_ms_at(Instant::now())
    }

    /// Updates `(playing, loading)` and position while accruing elapsed playback time
    /// BEFORE flipping `playing`/`loading`, so load/pause idle time never leaks into
    /// `heard_ms` and pre-pause playback time is never dropped.
    fn set_playing_at(&mut self, playing: bool, loading: bool, ms: u32, now: Instant) {
        self.accrue_heard_at(now);
        self.playing = playing;
        self.loading = loading;
        self.pos_ms = ms;
        self.pos_at = now;
    }

    fn set_playing(&mut self, playing: bool, loading: bool, ms: u32) {
        self.set_playing_at(playing, loading, ms, Instant::now());
    }

    /// Marks the queue as ended naturally after `advance(true)` already recorded `AutoEnd`:
    /// clears `heard_ms` so a later `play_tracks`/`jump` cannot double-count the finished song.
    fn mark_ended(&mut self) {
        self.playing = false;
        self.loading = false;
        self.ended = true;
        self.pos_ms = 0;
        self.pos_at = Instant::now();
        self.heard_ms = 0;
    }

    fn set_pos(&mut self, ms: u32) {
        self.accrue_heard();
        self.pos_ms = ms;
        self.pos_at = Instant::now();
    }

    /// Queue entry `i` is the song now, to be started: it is at 0 and loading from this
    /// moment, not once the engine gets to it (seconds later at times), so nothing reads
    /// the last song's place as this one's meanwhile (a listening-along room would be
    /// told it began that long ago).
    fn select(&mut self, i: usize) {
        if let Some(t) = self.queue.get(i) {
            self.mine.remove(&t.uri);
        }
        self.going.bridge = None;
        self.going.retired = false;
        self.index = Some(i);
        // (The length read was the last song's.)
        self.audio_len = None;
        self.ended = false;
        self.pos_ms = 0;
        self.pos_at = Instant::now();
        self.heard_ms = 0;
        (self.loading, self.failed, self.slow) = (true, false, None);
    }

    fn roll(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn random(&mut self, n: usize) -> usize {
        (self.roll() % n as u64) as usize
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Shuffle (0 off, 1 shuffle, 2 smart shuffle) and repeat (0 off, 1 all, 2 this
    /// song only), as the settings keep them.
    pub fn modes(&self) -> (u8, u8) {
        let shuffle = if self.smart() { 2 } else { self.shuffle as u8 };
        (shuffle, match self.repeat { Repeat::Off => 0, Repeat::All => 1, Repeat::Track => 2 })
    }

    /// Shuffle and repeat as the settings kept them (see `modes`), before anything
    /// plays. Anything unknown is off.
    pub fn restore_modes(&mut self, shuffle: u8, repeat: u8) {
        self.shuffle = matches!(shuffle, 1 | 2);
        self.smart.on = shuffle == 2;
        self.repeat = match repeat {
            1 => Repeat::All,
            2 => Repeat::Track,
            _ => Repeat::Off,
        };
    }

    /// Whether smart shuffle is on: shuffle, with songs like the list mixed in.
    pub fn smart(&self) -> bool {
        self.shuffle && self.smart.on
    }

    /// Whether smart shuffle mixed this song into the queue.
    pub fn suggested(&self, uri: &str) -> bool {
        self.smart.songs.contains(uri)
    }

    /// Turns shuffle on (dealing a fresh order, the song playing first) or off (the
    /// queue's own order carries on from the song playing). Off, smart shuffle goes
    /// too, and every song it mixed in but the one playing: in the queue's own order
    /// they would come round again.
    pub fn set_shuffle(&mut self, on: bool) {
        if on && !self.shuffle {
            self.shuffle = true;
            self.deal();
        }
        if !on && self.shuffle && self.smart.on {
            self.set_smart(false, &|_| false);
            let cur = self.index;
            let mut heard: Vec<usize> = (0..self.queue.len()).filter(|&i| Some(i) != cur && self.smart.songs.contains(&self.queue[i].uri)).collect();
            heard.sort_unstable_by(|a, b| b.cmp(a));
            for i in heard {
                self.take_out(i);
            }
        }
        self.shuffle = on;
    }

    /// Smart shuffle on (shuffle too, if it wasn't) or off. On, the songs waiting are
    /// mixed in at once (nothing is asked for: only a song starting asks). Off, the
    /// suggestions still to come go, and wait unseen for when it is on again; the list
    /// carries on shuffled.
    pub fn set_smart(&mut self, on: bool, unwanted: &dyn Fn(&Track) -> bool) {
        if on {
            self.set_shuffle(true);
            self.smart.on = true;
            self.smart_fill(unwanted);
            return;
        }
        if !self.smart.on {
            return;
        }
        self.smart.on = false;
        let coming: Vec<usize> = self.upcoming().into_iter().filter(|&i| self.smart.songs.contains(&self.queue[i].uri)).collect();
        let waiting: Vec<Track> = coming.iter().map(|&i| self.queue[i].clone()).collect();
        let mut gone = coming;
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            let uri = self.queue[i].uri.clone();
            self.take_out(i);
            self.smart.songs.remove(&uri);
        }
        self.picks.keep_first(waiting);
    }

    /// The shuffle button and its key: off, shuffle, smart shuffle, off again.
    pub fn cycle_shuffle(&mut self, unwanted: &dyn Fn(&Track) -> bool) {
        match (self.shuffle, self.smart.on) {
            (false, _) => {
                self.smart.on = false;
                self.set_shuffle(true);
            }
            (true, false) => self.set_smart(true, unwanted),
            (true, true) => self.set_shuffle(false),
        }
    }

    /// Whether a song of the list (not one the player picked, nor one the listener
    /// queued) is still to come: smart shuffle mixes its suggestions in among those.
    fn smart_active(&self) -> bool {
        self.smart() && self.repeat != Repeat::Track && self.upcoming().iter().any(|&i| self.queue.get(i).is_some_and(|t| self.of_list(t)))
    }

    /// Whether a song in the queue is the list's own.
    fn of_list(&self, t: &Track) -> bool {
        !self.auto.contains(&t.uri) && !self.smart.songs.contains(&t.uri) && !self.mine.contains(&t.uri)
    }

    /// Smart shuffle's suggestions mixed into the next `shuffle::WINDOW` songs to come
    /// (after the listener's own queue), one after every two or three of the list's,
    /// from autoplay's songs waiting unseen: never anything asked for. Each goes in the
    /// queue just after the song it follows. For each place, of those waiting: none
    /// already in the queue (by uri, or as the same song from elsewhere: see
    /// `shuffle::song_key`), none by an artist already suggested in the window, and,
    /// where one is waiting that can be, none by the artist of the song before it or
    /// after; of those, the one `shuffle::fit` puts first (new to the listener, like the
    /// list). True when a place is still wanting one and none is waiting: a batch would
    /// be asked for, as the next song starts.
    fn smart_fill(&mut self, unwanted: &dyn Fn(&Track) -> bool) -> bool {
        if !self.smart_active() {
            return false;
        }
        let ahead = self.mine_ahead();
        let end = ahead + crate::shuffle::WINDOW;
        let intent = self.list_intent();
        let list_upload_heavy = self.list_is_upload_heavy();
        let remix_score = self.smart.remix_score;
        // The list's songs heard since the last suggestion, this one counted: read from
        // the play order, so every fill agrees on where the next one goes.
        let mut run = self.order.get(..=self.at).unwrap_or_default().iter().rev().map(|&i| &self.queue[i]).take_while(|t| !self.smart.songs.contains(&t.uri)).filter(|t| self.of_list(t)).count();
        // The songs of the queue as songs, read once a place wants one.
        let mut songs: Option<std::collections::HashSet<(String, String)>> = None;
        let mut p = 0;
        loop {
            let base = self.at + 1;
            let len = self.order.len().saturating_sub(base);
            if p >= len.min(end) {
                return false;
            }
            let t = &self.queue[self.order[base + p]];
            if p >= ahead {
                if self.smart.songs.contains(&t.uri) {
                    run = 0;
                } else if self.of_list(t) {
                    run += 1;
                }
            }
            let gap = crate::shuffle::gap_after(t);
            // (Between two of the list's songs only: after the last, autoplay's own.)
            let next = self.order.get(base + p + 1).and_then(|&i| self.queue.get(i));
            if p >= ahead && run >= gap && p + 1 < end && next.is_some_and(|n| self.of_list(n)) {
                let (before, after) = (crate::shuffle::artist_of(t), next.map(crate::shuffle::artist_of).unwrap_or_default());
                let have: std::collections::HashSet<String> = self.queue.iter().map(|t| t.uri.clone()).collect();
                let songs = songs.get_or_insert_with(|| self.queue.iter().map(crate::shuffle::song_key).filter(|k| !k.0.is_empty() && !k.1.is_empty()).collect());
                let window_end = (base + end).min(self.order.len());
                // Artists suggested in the window already: one song each.
                let shown: std::collections::HashSet<String> = self.order[base..window_end].iter().map(|&i| &self.queue[i]).filter(|t| self.smart.songs.contains(&t.uri)).map(crate::shuffle::artist_of).filter(|a| !a.is_empty()).collect();
                let insert_at = base + p + 1;
                let (queue, auto, smart_songs, mine) = (&self.queue, &self.auto, &self.smart.songs, &self.mine);
                let is_remix_dup = |c: &Track| {
                    intent != crate::blend::Intent::Remix
                        && crate::shuffle::is_playlist_remix_dup_iter(
                            c,
                            queue.iter().filter(|q| !auto.contains(&q.uri) && !smart_songs.contains(&q.uri) && !mine.contains(&q.uri)),
                            songs,
                        )
                };
                // On non-upload-heavy Studio playlists, keep at least 2 official-record
                // suggestions between blended uploads within the upcoming window whenever
                // an eligible official-record suggestion is available (never stalling when
                // only uploads remain in reserve).
                let disallow_upload = if intent == crate::blend::Intent::Studio && !list_upload_heavy {
                    let prev_upload = self.order[base..insert_at]
                        .iter()
                        .rev()
                        .map(|&i| &queue[i])
                        .filter(|t| smart_songs.contains(&t.uri))
                        .take(2)
                        .any(crate::blend::is_upload);
                    let next_upload = self.order[insert_at..window_end]
                        .iter()
                        .map(|&i| &queue[i])
                        .filter(|t| smart_songs.contains(&t.uri))
                        .take(2)
                        .any(crate::blend::is_upload);
                    if prev_upload || next_upload {
                        self.picks.has_matching(|c| {
                            if crate::blend::is_upload(c) {
                                return false;
                            }
                            let k = crate::shuffle::song_key(c);
                            let ok = !have.contains(&c.uri)
                                && (k.0.is_empty() || k.1.is_empty() || !songs.contains(&k))
                                && !is_remix_dup(c)
                                && !unwanted(c);
                            let a = crate::shuffle::artist_of(c);
                            ok && (a.is_empty() || !shown.contains(&a))
                        })
                    } else {
                        false
                    }
                } else {
                    false
                };
                let fit = &self.smart.fit;
                let picked = self.picks.take_best(
                    |c| {
                        let k = crate::shuffle::song_key(c);
                        let allow_remix_version = intent == crate::blend::Intent::Remix
                            && crate::blend::title_class(c) == Some(crate::blend::UploadClass::RemixOrFlip);
                        let dup = have.contains(&c.uri) || (!allow_remix_version && !k.0.is_empty() && !k.1.is_empty() && songs.contains(&k));
                        let remix_dup = is_remix_dup(c);
                        let blocked_class = crate::blend::is_upload(c)
                            && !crate::blend::class_allowed(
                                crate::blend::title_class(c).unwrap_or(crate::blend::UploadClass::UndergroundOriginal),
                                intent,
                                remix_score,
                            );
                        !dup && !remix_dup && !blocked_class && !unwanted(c)
                    },
                    |c| {
                        if disallow_upload && crate::blend::is_upload(c) {
                            return false;
                        }
                        let a = crate::shuffle::artist_of(c);
                        a.is_empty() || !shown.contains(&a)
                    },
                    |c| {
                        let a = crate::shuffle::artist_of(c);
                        a.is_empty() || (a != before && a != after)
                    },
                    |c| fit.get(&c.uri).copied().unwrap_or(0.0),
                );
                let Some(t) = picked else { return true };
                let k = crate::shuffle::song_key(&t);
                if !k.0.is_empty() && !k.1.is_empty() {
                    songs.insert(k);
                }
                self.smart.fit.remove(&t.uri);
                self.suggest_at(insert_at, t);
                run = 0;
                p += 1;
            }
            p += 1;
        }
    }

    /// Puts suggestion `t` at place `at` of the play order, in the queue right after
    /// the song before it there.
    fn suggest_at(&mut self, at: usize, t: Track) {
        let pos = (self.order[at - 1] + 1).min(self.queue.len());
        self.smart.songs.insert(t.uri.clone());
        self.once.insert(t.uri.clone());
        self.queue.insert(pos, t);
        self.tag_in(pos);
        for h in self.order.iter_mut().filter(|h| **h >= pos) {
            *h += 1;
        }
        if let Some(cur) = self.index.filter(|cur| *cur >= pos) {
            self.index = Some(cur + 1);
        }
        self.order.insert(at, pos);
    }

    /// The song a batch of suggestions is asked for: of the list's songs to come (then
    /// the song playing) not asked about yet this run, and not skipped lately where
    /// there are any, the next by the artist seeded longest ago (or not lately at all).
    /// Once all were asked about, round again the same way.
    fn smart_seed(&mut self) -> Option<Track> {
        let list: Vec<usize> = self.upcoming().into_iter().filter(|&i| self.queue.get(i).is_some_and(|t| self.of_list(t))).collect();
        let cur = self.index.filter(|&i| self.queue.get(i).is_some_and(|t| self.of_list(t)));
        let all: Vec<usize> = list.into_iter().chain(cur).collect();
        let skips = |i: usize| self.hints.get(&self.queue[i].uri).map_or(0, |h| h.skips);
        // The artist seeded longest ago (or not lately at all) first.
        let lately = |i: usize| {
            let a = crate::shuffle::artist_of(&self.queue[i]);
            self.smart.seed_artists.iter().rposition(|s| *s == a).map_or(-1, |p| p as i64)
        };
        let choose = |from: &[usize]| {
            let unskipped: Vec<usize> = from.iter().copied().filter(|&i| skips(i) == 0).collect();
            let from = if unskipped.is_empty() { from.to_vec() } else { unskipped };
            from.iter().copied().min_by_key(|&i| lately(i))
        };
        let fresh: Vec<usize> = all.iter().copied().filter(|&i| !self.smart.seeds.contains(&self.queue[i].uri)).collect();
        let i = match choose(&fresh) {
            Some(i) => i,
            None => {
                self.smart.seeds.clear();
                choose(&all)?
            }
        };
        let seed = self.queue[i].clone();
        self.smart.seeds.insert(seed.uri.clone());
        let artist = crate::shuffle::artist_of(&seed);
        if !artist.is_empty() {
            self.smart.seed_artists.push_back(artist);
            while self.smart.seed_artists.len() > SEED_ARTISTS {
                self.smart.seed_artists.pop_front();
            }
        }
        Some(seed)
    }

    /// The artists of the list's songs (boiled down: see `shuffle::artist_of`), for
    /// judging how like it a batch is (see `shuffle::judge`).
    pub fn list_artists(&self) -> std::collections::HashSet<String> {
        self.queue.iter().filter(|t| self.of_list(t)).map(crate::shuffle::artist_of).filter(|a| !a.is_empty()).collect()
    }

    /// Upload intent of the active playlist / queue around `seed`, derived from the
    /// list's title (if any) and its own songs without cloning (see `blend::intent_for_iter`).
    pub fn list_intent_for(&self, seed: &Track) -> crate::blend::Intent {
        let title = self.queue.iter().filter(|t| self.of_list(t)).find_map(|t| t.from.as_ref()).map(|s| s.card.name.as_str());
        crate::blend::intent_for_iter(seed, title, self.queue.iter().filter(|t| self.of_list(t)))
    }

    /// Whether at least half of the list's own songs are YouTube/SoundCloud uploads
    /// (e.g. a YouTube playlist), in which case Studio upload discounting/spacing is skipped.
    pub fn list_is_upload_heavy(&self) -> bool {
        let (mut total, mut uploads) = (0usize, 0usize);
        for t in self.queue.iter().filter(|t| self.of_list(t)) {
            total += 1;
            if crate::blend::is_upload(t) {
                uploads += 1;
            }
        }
        total > 0 && uploads * 2 >= total
    }

    fn list_intent(&self) -> crate::blend::Intent {
        let fallback = Track::default();
        let seed = self.current().or_else(|| self.queue.iter().find(|t| self.of_list(t))).unwrap_or(&fallback);
        self.list_intent_for(seed)
    }

    /// How far ahead the songs of a batch go (see `shuffle::judge`), kept for when they
    /// are mixed in; only for songs still waiting.
    /// (Given as the batch comes, before it waits: those of earlier batches no longer
    /// waiting are let go.)
    pub fn note_fit(&mut self, fit: std::collections::HashMap<String, f32>) {
        let waiting: std::collections::HashSet<&str> = self.picks.waiting_uris().collect();
        self.smart.fit.retain(|uri, _| waiting.contains(uri.as_str()));
        self.smart.fit.extend(fit);
    }

    /// Smart shuffle was just turned on by the listener: when the songs waiting can't
    /// fill the places to come, a batch is asked for at once, not only as the next song
    /// starts (within autoplay's own bounds: one on its way, `GAP_MS` apart). Not while
    /// listening along (`alone` false).
    pub fn smart_turned_on(&mut self, alone: bool, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        if !alone || !self.smart_active() {
            return None;
        }
        self.smart_want(now, unwanted)
    }

    /// A new shuffled order: the song playing, then everything else, every one once,
    /// as `shuffle::deal` leans it (skips, how long since heard, artists kept apart).
    fn deal(&mut self) {
        let cur = self.index.filter(|i| *i < self.queue.len());
        let hints: Vec<crate::shuffle::Hint> = self.queue.iter().map(|t| self.hints.get(&t.uri).cloned().unwrap_or_else(|| crate::shuffle::plain(t))).collect();
        let now = crate::now_secs();
        self.order = crate::shuffle::deal(&hints, cur, now, &mut || self.roll());
        self.at = 0;
        self.flow();
    }

    /// Flow shuffle (see `flow_active`): the order just dealt, after the song first in
    /// it, leaned on how well each song follows the one before (`analyze::order_by_flow`),
    /// by the readings kept only. The songs the listener queued themselves keep their
    /// places; it is never done again to an order they changed (only as one is dealt).
    fn flow(&mut self) {
        let Some(start) = self.order.first().and_then(|&i| self.queue.get(i)) else { return };
        let list = crate::transitions::list_of(start.from.as_deref());
        let edge = list.and_then(|l| crate::transitions::resolve_default(&l, &start.uri, &start.uri));
        if !flow_active(flow_shuffle(), crossfade_ms(), crossfade_mode(), edge.as_ref()) {
            return;
        }
        let first = self.order[0];
        let slots: Vec<usize> = (1..self.order.len()).filter(|&p| self.queue.get(self.order[p]).is_some_and(|t| !self.mine.contains(&t.uri))).collect();
        let rest: Vec<usize> = slots.iter().map(|&p| self.order[p]).collect();
        let seed = self.roll();
        let readings = crate::analyze::by_uri();
        let queue = &self.queue;
        let flowed = crate::analyze::order_by_flow(&first, rest, seed, |&i| queue.get(i).and_then(|t| readings.get(&t.uri)).cloned());
        for (p, i) in slots.into_iter().zip(flowed) {
            self.order[p] = i;
        }
    }

    /// The queue indices still to come, in the order they will play.
    pub fn upcoming(&self) -> Vec<usize> {
        let Some(cur) = self.index else { return Vec::new() };
        if self.shuffle { self.order.get(self.at + 1..).unwrap_or_default().to_vec() } else { (cur + 1..self.queue.len()).collect() }
    }

    /// Where the song playing is among all of the queue in the order it plays, and how
    /// many there are. (Nowhere, while a song that isn't the queue's plays.)
    pub fn place(&self) -> (Option<usize>, usize) {
        let at = self.index.filter(|_| !self.bridging());
        if self.shuffle { (at.map(|_| self.at), self.order.len()) } else { (at, self.queue.len()) }
    }

    /// The queue's songs in the order they play, from place `from`, `n` at most: each
    /// with its queue index.
    pub fn in_order(&self, from: usize, n: usize) -> Vec<(usize, Track)> {
        let order: Vec<usize> = if self.shuffle { self.order.iter().skip(from).take(n).copied().collect() } else { (0..self.queue.len()).skip(from).take(n).collect() };
        order.into_iter().filter_map(|i| Some((i, self.queue.get(i)?.clone()))).collect()
    }

    /// The songs to come at places `rows` (counted from the next song), each with its
    /// place, its queue index and whether smart shuffle mixed it in: read together, so
    /// a row never shows one song with another's index or mark. Only those rows are
    /// copied.
    pub fn rows(&self, rows: std::ops::Range<usize>) -> Vec<(usize, usize, Track, bool)> {
        let Some(cur) = self.index else { return Vec::new() };
        let (first, n) = (rows.start, rows.len());
        let at: Vec<usize> = if self.shuffle { self.order.get(self.at + 1..).unwrap_or_default().iter().skip(first).take(n).copied().collect() } else { (cur + 1..self.queue.len()).skip(first).take(n).collect() };
        at.into_iter().enumerate().filter_map(|(k, i)| self.queue.get(i).map(|t| (first + k, i, t.clone(), self.suggested(&t.uri)))).collect()
    }

    /// Where the song `uri` a row showed at queue index `index` is now: there still,
    /// or (the queue changed since) among the songs to come. None once it is gone.
    pub fn shown(&self, index: usize, uri: &str) -> Option<usize> {
        if self.queue.get(index).is_some_and(|t| t.uri == uri) {
            return Some(index);
        }
        self.upcoming().into_iter().find(|&i| self.queue.get(i).is_some_and(|t| t.uri == uri))
    }

    /// Plays queue entry `index` next: picked from the songs still to come (the ones
    /// before it count as passed), or from anywhere else.
    fn go_to(&mut self, index: usize) {
        if self.shuffle && self.index != Some(index) {
            match self.order.iter().position(|i| *i == index) {
                Some(p) if p > self.at => self.at = p,
                found => {
                    if let Some(p) = found {
                        self.order.remove(p);
                        self.at = self.at.saturating_sub(1);
                    }
                    self.at = (self.at + 1).min(self.order.len());
                    self.order.insert(self.at, index);
                }
            }
        }
        self.select(index);
    }

    /// Back one song: the one heard before this, in the order they played.
    fn back(&mut self) {
        let Some(cur) = self.index else { return };
        // (The listener's own move: the queue is where they put it, and is not taken
        // back later to where it was before a song passed over played.)
        self.going.detour = None;
        // On the first song under Repeat: all, back round to the list's last (shuffled,
        // the last of this round's order).
        let round = self.repeat == Repeat::All;
        let i = if self.shuffle {
            match self.order.iter().rposition(|&i| self.loops(i)) {
                Some(last) if round && self.at == 0 && last > 0 => self.at = last,
                _ => self.at = self.at.saturating_sub(1),
            }
            self.order.get(self.at).copied().unwrap_or(cur)
        } else if round && cur == 0 {
            (0..self.queue.len()).rev().find(|&i| self.loops(i)).unwrap_or(0)
        } else {
            cur.saturating_sub(1)
        };
        self.select(i);
    }

    /// Songs added at the end of the queue. With shuffle on they are dealt in among
    /// what is still to come of the list. True when the first of them starts playing.
    fn append(&mut self, tracks: Vec<Track>) -> bool {
        let start = self.index.is_none() && !tracks.is_empty();
        for t in tracks {
            self.queue.push(t);
            let new = self.queue.len() - 1;
            self.tag_in(new);
            if self.index.is_none() {
                self.select(new);
                if self.shuffle {
                    self.deal();
                }
            } else if self.shuffle {
                // (After the songs anyone queued themselves, which come first.)
                let from = (self.at + 1 + self.mine_ahead()).min(self.order.len());
                let slot = from + self.random(self.order.len() - from + 1);
                self.order.insert(slot, new);
            }
        }
        start
    }

    /// A list played from its song at `index` (see `PlayerHandle::play_tracks`), alone
    /// or hosting a listening party: the songs anyone queued themselves, still to
    /// come, stay, in their order, between that song and the rest of the list; what
    /// was to come of the last list played goes.
    fn play_list(&mut self, tracks: Vec<Track>, index: usize) {
        if tracks.is_empty() {
            return;
        }
        let index = index.min(tracks.len() - 1);
        let kept: Vec<Track> = self.upcoming().into_iter().filter_map(|i| self.queue.get(i)).filter(|t| self.mine.contains(&t.uri)).cloned().collect();
        let kept: Vec<Track> = kept.into_iter().filter(|k| k.uri != tracks[index].uri).collect();
        let n = kept.len();
        let mut queue = tracks;
        let after = queue.split_off(index + 1);
        queue.extend(kept);
        queue.extend(after);
        self.mine = queue[index + 1..index + 1 + n].iter().map(|t| t.uri.clone()).collect();
        self.queue = queue;
        self.fresh_run();
        // (What anyone queued themselves still plays once.)
        self.once.extend(self.mine.iter().cloned());
        self.select(index);
        if self.shuffle {
            // (Shuffled, the songs queued still come first, in their order.)
            self.deal();
            let first: Vec<usize> = (index + 1..index + 1 + n).collect();
            self.order.retain(|i| !first.contains(i));
            let at = (self.at + 1).min(self.order.len());
            self.order.splice(at..at, first);
        }
    }

    /// See `PlayerHandle::carry_on`: `cur`, playing, then `tracks`. The order is theirs
    /// with shuffle on too (it is the party's, already).
    fn carry_on(&mut self, cur: Track, tracks: Vec<Track>) {
        self.queue = std::iter::once(cur).chain(tracks).collect();
        self.going.tags.clear();
        self.tags_kept();
        self.index = Some(0);
        self.order = (0..self.queue.len()).collect();
        self.at = 0;
        self.fresh_run();
        self.mine.clear();
    }

    /// See `PlayerHandle::move_upcoming`. Shuffled, the play order changes; else the
    /// queue itself (everything moved comes after the song playing either way).
    fn move_upcoming(&mut self, from: usize, to: usize) {
        let Some(cur) = self.index else { return };
        let n = self.upcoming().len();
        if from >= n || to >= n || from == to {
            return;
        }
        if self.shuffle {
            let base = self.at + 1;
            let i = self.order.remove(base + from);
            self.order.insert(base + to, i);
        } else {
            let t = self.queue.remove(cur + 1 + from);
            let tag = self.tag_out(cur + 1 + from);
            self.queue.insert(cur + 1 + to, t);
            // (The same entry, elsewhere: it keeps its tag.)
            match tag {
                Some(tag) => self.going.tags.insert(cur + 1 + to, tag),
                None => self.going.tags.clear(),
            }
        }
    }

    /// Whether the player queued this song by itself (to keep the music going).
    pub fn picked(&self, uri: &str) -> bool {
        self.auto.contains(uri)
    }

    /// Whether everything still to come was queued by the player itself.
    pub fn auto_only(&self) -> bool {
        let coming = self.upcoming();
        !coming.is_empty() && coming.iter().all(|&i| self.queue.get(i).is_some_and(|t| self.auto.contains(&t.uri)))
    }

    /// The listener is queueing songs: the ones the player queued by itself, still to
    /// come, make way. They wait unseen, first, for when the listener's songs run out
    /// (not asked for again).
    fn drop_auto(&mut self) {
        let coming: Vec<usize> = self.upcoming().into_iter().filter(|&i| self.queue.get(i).is_some_and(|t| self.auto.contains(&t.uri))).collect();
        let waiting: Vec<Track> = coming.iter().filter_map(|&i| self.queue.get(i).cloned()).collect();
        let mut gone = coming;
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            self.take_out(i);
        }
        self.auto.clear();
        self.picks.keep_first(waiting);
    }

    /// The listener started something new (a list, an album, a song of their own
    /// picking, a party's song): the songs autoplay picked for what played before go,
    /// those waiting unseen too, so the next ones follow what plays now.
    fn fresh_run(&mut self) {
        self.auto.clear();
        self.picks.new_run();
        let on = self.smart.on;
        self.smart = Smart { on, ..Default::default() };
        self.once.clear();
        // (Nor is anything of what played before owed, or gone back to.)
        self.going = Going::default();
    }

    /// Takes one upcoming song out of the queue. One autoplay picked isn't picked
    /// again, and one waiting unseen takes its place (nothing is asked for).
    /// Returns `Some(track)` when the removed song was an auto-suggestion (Autoplay or
    /// Smart Shuffle), so callers can record a negative `TasteModel` signal.
    fn remove(&mut self, index: usize, on: bool, alone: bool, unwanted: &dyn Fn(&Track) -> bool) -> Option<Track> {
        if index >= self.queue.len() || self.index == Some(index) {
            return None;
        }
        let track = self.queue[index].clone();
        let uri = track.uri.clone();
        self.take_out(index);
        let mut suggested = false;
        if self.auto.remove(&uri) {
            suggested = true;
            self.picks.played(&uri);
            self.fill_picks(on, unwanted);
        }
        // (One of smart shuffle's the same: another waiting takes its place.)
        if self.smart.songs.remove(&uri) {
            suggested = true;
            self.picks.played(&uri);
            if alone {
                self.smart_fill(unwanted);
            }
        }
        suggested.then_some(track)
    }

    /// Drops everything after the current song. Gives what was dropped, in the order
    /// it would have played, and which were smart shuffle's or played once (for Undo).
    fn clear_upcoming(&mut self) -> Cleared {
        let Some(cur) = self.index else { return Cleared { songs: Vec::new(), picks: Default::default(), once: Default::default() } };
        let songs: Vec<Track> = self.upcoming().iter().filter_map(|&i| self.queue.get(i).cloned()).collect();
        let picks = songs.iter().map(|t| t.uri.clone()).filter(|u| self.smart.songs.contains(u)).collect();
        let once = songs.iter().map(|t| t.uri.clone()).filter(|u| self.once.contains(u)).collect();
        // Cleared stays cleared: autoplay's songs waiting unseen go too, and a batch on
        // its way is let go; more are picked only once another song starts.
        self.picks.new_run();
        // (Nor is anything cleared owed, or gone back to: a song passed over while its
        // service wasn't answering is one of those to come, and cleared with them.)
        self.tags_kept();
        (self.going.owed, self.going.detour) = (Default::default(), None);
        if !self.shuffle {
            self.queue.truncate(cur + 1);
            self.going.tags.truncate(cur + 1);
        } else {
            // What has played stays, in the order it played (Back still walks it).
            let heard: Vec<usize> = self.order.iter().take(self.at + 1).copied().collect();
            let mut kept = heard.clone();
            kept.sort_unstable();
            let queue = std::mem::take(&mut self.queue);
            self.queue = kept.iter().map(|&i| queue[i].clone()).collect();
            let tags = std::mem::take(&mut self.going.tags);
            self.going.tags = kept.iter().filter_map(|&i| tags.get(i).copied()).collect();
            let new = |i: usize| kept.binary_search(&i).unwrap_or(0);
            self.order = heard.iter().map(|&i| new(i)).collect();
            self.at = self.order.len().saturating_sub(1);
            self.index = Some(new(cur));
        }
        // A song cleared is no longer smart shuffle's, nor one that plays once: its uri
        // may come again as anything. (Autoplay's stay known: see `PlayerHandle::put_back`.)
        let left: std::collections::HashSet<&str> = self.queue.iter().map(|t| t.uri.as_str()).collect();
        for t in songs.iter().filter(|t| !left.contains(t.uri.as_str())) {
            self.smart.songs.remove(&t.uri);
            self.once.remove(&t.uri);
        }
        Cleared { songs, picks, once }
    }

    /// Puts what Clear took out back (Undo): see `PlayerHandle::put_back`. Smart
    /// shuffle's songs wait first among its suggestions and are mixed in again as it
    /// mixes them in (see `smart_fill`), not dealt in among the rest. Whether the first
    /// song back starts playing (nothing was).
    fn put_back(&mut self, gone: Cleared, unwanted: &dyn Fn(&Track) -> bool) -> bool {
        let Cleared { songs, picks, once } = gone;
        let picked: Vec<String> = songs.iter().filter(|t| self.auto.contains(&t.uri)).map(|t| t.uri.clone()).collect();
        if picked.len() < songs.len() {
            self.drop_auto();
            self.auto.extend(picked);
        }
        let (smart, songs): (Vec<Track>, Vec<Track>) = songs.into_iter().partition(|t| picks.contains(&t.uri));
        let songs: Vec<Track> = songs.into_iter().filter(|t| !self.upcoming().iter().any(|&i| self.queue[i].uri == t.uri)).collect();
        self.once.extend(songs.iter().map(|t| t.uri.clone()).filter(|u| once.contains(u)));
        let start = self.append(songs);
        let smart: Vec<Track> = smart.into_iter().filter(|t| !self.queue.iter().any(|q| q.uri == t.uri)).collect();
        self.picks.keep_first(smart);
        self.smart_fill(unwanted);
        start
    }

    /// For `--trace`: how many of autoplay's songs are to come, and how many wait.
    fn autoplay_said(&self) -> String {
        let coming = self.upcoming().iter().filter(|&&i| self.queue.get(i).is_some_and(|t| self.auto.contains(&t.uri))).count();
        let smart = if self.smart() { format!(", {} suggested by smart shuffle to come", self.upcoming().iter().filter(|&&i| self.queue.get(i).is_some_and(|t| self.smart.songs.contains(&t.uri))).count()) } else { String::new() };
        format!("{coming} picked to come, {} waiting{smart}", self.picks.reserved())
    }

    /// Whether everything still to come (if anything) is autoplay's.
    fn only_picks_ahead(&self) -> bool {
        self.upcoming().iter().all(|&i| self.queue.get(i).is_some_and(|t| self.auto.contains(&t.uri)))
    }

    /// Next up topped up to `autoplay::SHOWN` of autoplay's songs, from those waiting
    /// unseen (never anything asked for): when autoplay is `on`, repeat is off and
    /// nothing but its songs is to come. None already queued, heard lately or
    /// `unwanted`.
    fn fill_picks(&mut self, on: bool, unwanted: &dyn Fn(&Track) -> bool) {
        if !on || self.repeat != Repeat::Off || !self.only_picks_ahead() {
            return;
        }
        let mut have: std::collections::HashSet<String> = self.queue.iter().map(|t| t.uri.clone()).collect();
        let mut add = Vec::new();
        for _ in self.upcoming().len()..crate::autoplay::SHOWN {
            let Some(t) = self.picks.take(|t| !have.contains(&t.uri) && !unwanted(t)) else { break };
            have.insert(t.uri.clone());
            add.push(t);
        }
        // (Each counts as itself, not as the list that ran out: see `jump`.)
        self.auto.extend(add.iter().map(|t| t.uri.clone()));
        self.once.extend(add.iter().map(|t| t.uri.clone()));
        self.append(add);
    }

    /// A song started (and only that: never the queue being drawn or looked at).
    /// Autoplay's songs to come are topped up from those waiting, and once those are
    /// all used up and fewer than `autoplay::SHOWN` are to come, a batch is asked for:
    /// the one to ask, if any. `on`: autoplay is on and this isn't listening along;
    /// `now` in ms.
    /// `alone`: this isn't listening along, so smart shuffle may mix songs in (see
    /// `smart_want`); while a song of the list is still to come it asks in autoplay's
    /// place, which asks only once nothing but its own songs is left.
    pub fn autoplay_start(&mut self, on: bool, alone: bool, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        let uri = self.current()?.uri.clone();
        self.picks.played(&uri);
        self.want(on, alone, now, unwanted)
    }

    /// Smart shuffle's asking while a song of the list is to come, else autoplay's.
    fn want(&mut self, on: bool, alone: bool, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        if alone && self.smart_active() { self.smart_want(now, unwanted) } else { self.autoplay_want(on, now, unwanted) }
    }

    /// Smart shuffle's suggestions mixed in from those waiting, and, once those are all
    /// used up and a place still wants one, a batch asked for: seeded on the list's
    /// next song not asked about yet, through autoplay's own `Picks` (one ask on its
    /// way at most, `GAP_MS` apart, the wait growing after batches with nothing new).
    fn smart_want(&mut self, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        if !self.smart_fill(unwanted) || self.picks.reserved() > 0 {
            return None;
        }
        let artists_before = self.smart.seed_artists.clone();
        let seed = self.smart_seed()?;
        // (Songs of the list are still to come: never "nothing left".)
        if !self.picks.may_ask(&seed.uri, false, now) {
            self.smart.seeds.remove(&seed.uri);
            self.smart.seed_artists = artists_before;
            return None;
        }
        Some(self.picks.asked(seed, now))
    }

    fn autoplay_want(&mut self, on: bool, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        let cur = self.current()?.clone();
        if !on || self.repeat != Repeat::Off || !self.only_picks_ahead() {
            return None;
        }
        self.fill_picks(on, unwanted);
        let left = self.upcoming().len();
        if left >= crate::autoplay::SHOWN || self.picks.reserved() > 0 || !self.picks.may_ask(&cur.uri, left == 0, now) {
            return None;
        }
        Some(self.picks.asked(cur, now))
    }

    /// The batch asked for came with `found`: kept unseen, and Next up topped up from
    /// it (as `autoplay_start`). A batch for what played before the listener started
    /// something else is let go; then, if the run now wanted one meanwhile (a song
    /// started, or smart shuffle turned on, while it was on its way), it is the batch
    /// to ask for now: at once, the wait between batches being the new run's own (see
    /// `autoplay::Picks::new_run`). (Nothing wanted, nothing asked: Next up cleared
    /// stays cleared until a song starts.)
    /// `gated`: the service the batch is asked of was limiting noobify (its gate shut),
    /// so an empty batch is one that couldn't be asked, asked again by
    /// `autoplay_retry` once it can be, not one with nothing new.
    pub fn autoplay_answer(&mut self, ask: &crate::autoplay::Ask, found: Vec<Track>, gated: bool, on: bool, alone: bool, now: u64, unwanted: &dyn Fn(&Track) -> bool) -> Option<crate::autoplay::Ask> {
        let have: std::collections::HashSet<String> = self.queue.iter().map(|t| t.uri.clone()).collect();
        let (now_run, waiting) = if gated && found.is_empty() { self.picks.couldnt_ask(ask) } else { self.picks.answered(ask, found, |t| !have.contains(&t.uri) && !unwanted(t)) };
        if now_run {
            self.fill_picks(on, unwanted);
            if alone {
                self.smart_fill(unwanted);
            }
            None
        } else if waiting {
            self.want(on, alone, now, unwanted)
        } else {
            None
        }
    }

    /// A batch that couldn't be asked (see `autoplay_answer`), asked again once `open`
    /// (its service's gate), within autoplay's spacing: the one to ask now, if any. It
    /// is let go once it isn't wanted any more (autoplay off, a repeat, songs of the
    /// listener's own queued, or enough to come).
    pub fn autoplay_retry(&mut self, on: bool, alone: bool, open: bool, now: u64) -> crate::autoplay::Retry {
        use crate::autoplay::Retry;
        if !self.picks.held_back() {
            return Retry::Gone;
        }
        // (Smart shuffle's: wanted while the list goes on and nothing waits.)
        let smart = alone && self.smart_active();
        if smart && self.picks.reserved() > 0 {
            self.picks.let_go();
            return Retry::Gone;
        }
        if !smart && (!on || self.repeat != Repeat::Off || !self.only_picks_ahead() || self.upcoming().len() >= crate::autoplay::SHOWN || self.picks.reserved() > 0) {
            self.picks.let_go();
            return Retry::Gone;
        }
        self.picks.retry(open, now)
    }

    /// Takes a song that isn't playing out of the queue; the rest keep their order.
    fn take_out(&mut self, index: usize) {
        let t = self.queue.remove(index);
        if self.tag_out(index).is_none() {
            self.going.tags.clear();
        }
        self.mine.remove(&t.uri);
        if let Some(cur) = self.index.filter(|cur| *cur > index) {
            self.index = Some(cur - 1);
        }
        if let Some(p) = self.order.iter().position(|i| *i == index) {
            self.order.remove(p);
            if p < self.at {
                self.at -= 1;
            }
        }
        self.order.iter_mut().filter(|i| **i > index).for_each(|i| *i -= 1);
    }

    /// The listener is queueing song `uri` themselves: if smart shuffle mixed it in,
    /// that one (still to come) makes way, as autoplay's do (see `drop_auto`), and it is
    /// no longer marked as a suggestion. The song playing stays where it is.
    fn unsuggest(&mut self, uri: &str) {
        if !self.smart.songs.remove(uri) {
            return;
        }
        let mut gone: Vec<usize> = self.upcoming().into_iter().filter(|&i| self.queue.get(i).is_some_and(|t| t.uri == uri)).collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            self.take_out(i);
        }
    }

    /// One song right after the one playing.
    /// How many of the songs to come, from the next one on, are the listener's own queue.
    pub fn mine_ahead(&self) -> usize {
        self.upcoming().iter().take_while(|&&j| self.queue.get(j).is_some_and(|t| self.mine.contains(&t.uri))).count()
    }

    /// Adds a song to the listener's own queue: after the song playing and the songs
    /// they queued before it, ahead of the rest of what was started. Whether it starts
    /// at once (nothing was playing).
    fn queue_mine(&mut self, track: Track) -> bool {
        self.unsuggest(&track.uri);
        let Some(i) = self.index else {
            self.mine.insert(track.uri.clone());
            return self.append(vec![track]);
        };
        let ahead = self.mine_ahead();
        // Shuffled, the play order says where it goes; in order, the queue itself.
        let pos = if self.shuffle { i + 1 } else { (i + 1 + ahead).min(self.queue.len()) };
        self.mine.insert(track.uri.clone());
        self.queue.insert(pos, track);
        self.tag_in(pos);
        for h in self.order.iter_mut().filter(|h| **h >= pos) {
            *h += 1;
        }
        if self.shuffle {
            let at = (self.at + 1 + ahead).min(self.order.len());
            self.order.insert(at, pos);
        }
        false
    }

    /// Several songs right after the one playing, in their order, each the listener's
    /// own and played once (see `PlayerHandle::enqueue`).
    fn insert_all_next(&mut self, tracks: Vec<Track>) {
        // Last first: each goes in right after the song playing, so they end in order.
        for t in tracks.into_iter().rev() {
            let uri = t.uri.clone();
            self.once.insert(uri.clone());
            self.insert_next(t);
            self.mine.insert(uri);
        }
    }

    fn insert_next(&mut self, track: Track) -> bool {
        self.unsuggest(&track.uri);
        let Some(i) = self.index else { return self.append(vec![track]) };
        self.queue.insert(i + 1, track);
        self.tag_in(i + 1);
        for h in self.order.iter_mut().filter(|h| **h > i) {
            *h += 1;
        }
        if self.shuffle {
            let at = (self.at + 1).min(self.order.len());
            self.order.insert(at, i + 1);
        }
        false
    }

    /// The index that would follow the current one in plain (unshuffled) order.
    /// Round again under Repeat: all, it starts with the list's first song (songs that
    /// play once don't come round again).
    fn linear_next(&self) -> Option<usize> {
        let next = self.index? + 1;
        if next < self.queue.len() {
            Some(next)
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            Some((0..self.queue.len()).find(|&i| self.loops(i)).unwrap_or(0))
        } else {
            None
        }
    }

    /// Whether queue entry `i` comes round again under Repeat: all: a song of the list,
    /// not one that plays once (unless the queue is nothing else: then all of it does).
    fn loops(&self, i: usize) -> bool {
        self.queue.get(i).is_some_and(|t| !self.once.contains(&t.uri)) || !self.queue.iter().any(|t| !self.once.contains(&t.uri))
    }

    /// Gone round under Repeat: all: the songs that play once are heard (every one is
    /// behind, at the end of a round) and leave the queue, so the next round, and what
    /// is shown to come, is the list's alone. `keep` is the song to start; its place
    /// after is given.
    fn drop_once(&mut self, keep: usize) -> usize {
        if !self.queue.iter().any(|t| !self.once.contains(&t.uri)) {
            return keep;
        }
        let mut keep = keep;
        let gone: Vec<usize> = (0..self.queue.len()).rev().filter(|&i| i != keep && self.once.contains(&self.queue[i].uri)).collect();
        for i in gone {
            let uri = self.queue[i].uri.clone();
            self.take_out(i);
            if i < keep {
                keep -= 1;
            }
            self.once.remove(&uri);
            self.auto.remove(&uri);
            self.smart.songs.remove(&uri);
        }
        keep
    }

    /// The song the one playing hands over to at its end, for a blend into it: itself
    /// under Repeat one; else the next to come (`coming`); or, under Repeat: all with
    /// nothing else to come round to (a queue of one song, or the list's one song among
    /// songs that play once), itself again, as `step` has it. (A shuffled round's end
    /// deals the next round only as it is come to: nothing is known to hand over to
    /// before then, and the next round starts as usual.)
    fn hands_to(&self) -> Option<Track> {
        if self.repeat == Repeat::Track {
            return self.current().cloned();
        }
        self.coming(1).into_iter().next().or_else(|| {
            let itself = self.repeat == Repeat::All && (self.queue.len() == 1 || (!self.shuffle && self.linear_next() == self.index));
            self.current().filter(|_| itself).cloned()
        })
    }

    /// The next `count` tracks in the order they will play.
    pub fn coming(&self, count: usize) -> Vec<Track> {
        let Some(cur) = self.index else { return Vec::new() };
        let len = self.queue.len();
        let order: Vec<usize> = if self.shuffle {
            self.upcoming().into_iter().take(count).collect()
        } else {
            // Then, under Repeat: all, round after round of the list's songs.
            let mut order: Vec<usize> = (cur + 1..len).take(count).collect();
            let lap: Vec<usize> = (0..len).filter(|&i| i != cur && self.loops(i)).collect();
            while self.repeat == Repeat::All && !lap.is_empty() && order.len() < count {
                order.extend(lap.iter().take(count - order.len()));
            }
            order
        };
        order.into_iter().map(|i| self.queue[i].clone()).collect()
    }

    /// The songs to look for stand-ins for while YouTube limits noobify, the first
    /// wanted first: the song playing and the rest of what it is playing from (its
    /// playlist, album or mix, from the song playing on), and the listener's queue
    /// with the songs the player queued itself.
    pub fn wanted_stand_ins(&self, count: usize) -> (Vec<Track>, Vec<Track>) {
        let queued = |t: &Track| self.mine.contains(&t.uri) || self.auto.contains(&t.uri);
        let coming = self.coming(count);
        let playing = self.current().into_iter().cloned().chain(coming.iter().filter(|t| !queued(t)).cloned()).collect();
        (playing, coming.into_iter().filter(|t| queued(t)).collect())
    }

    /// Moves to the next track. `auto` is true when the current track ended by itself.
    fn advance(&mut self, auto: bool) -> bool {
        self.advance_from(auto, true, false)
    }

    /// `advance`, past a song cut off by going offline (see `youtube::Event::Cut`):
    /// neither heard out nor skipped, and not played again under Repeat one.
    fn advance_past_cut(&mut self) -> bool {
        self.advance_from(false, false, true)
    }

    /// `advance_past_cut`, past a song that was never asked for or was turned away at
    /// once (its service limits noobify or isn't answering, or this PC is offline): on
    /// to the next that plays now, never to another held back the same, which would
    /// be turned away in turn, and the one after it, round and round under Repeat.
    fn advance_held(&mut self) -> bool {
        self.going.strict = true;
        let moved = self.advance_past_cut();
        self.going.strict = false;
        moved
    }

    /// `advance` as the listener's own Next, past a song they just turned down: not
    /// taken as a skip of it (see `PlayerHandle::pass_over`).
    fn advance_past_turned_down(&mut self) -> bool {
        self.advance_from(false, false, false)
    }

    fn origin_of(&self, t: &Track) -> crate::taste::Origin {
        if self.auto.contains(&t.uri) || self.smart.songs.contains(&t.uri) || t.album.split(" · ").next().and_then(crate::dig::by_name).is_some() {
            crate::taste::Origin::Suggested
        } else if self.of_list(t) && self.queue.len() > 1 {
            crate::taste::Origin::Library
        } else {
            crate::taste::Origin::Neutral
        }
    }

    /// Unified playback leave outcome for `TasteModel`: captures natural end (`AutoEnd`),
    /// Repeat One wrap (`RepeatLoop`), manual Next (`ManualNext`), ignoring offline cuts
    /// (`OfflineCut`), `"Not interested"` (`NotInterested`), and < 1.5s accidental leaves.
    fn leave_outcome(&self, auto: bool, heard: bool, cut: bool) -> Option<(Track, u32, crate::taste::LeaveReason, crate::taste::Origin)> {
        use crate::taste::LeaveReason;
        self.index?;
        let t = self.current()?.clone();
        let reason = if auto && self.repeat == Repeat::Track {
            LeaveReason::RepeatLoop
        } else if auto {
            LeaveReason::AutoEnd
        } else if cut {
            LeaveReason::OfflineCut
        } else if !heard {
            LeaveReason::NotInterested
        } else {
            LeaveReason::ManualNext
        };
        if matches!(reason, LeaveReason::OfflineCut | LeaveReason::NotInterested) {
            return None;
        }
        let heard_ms = self.heard_ms_now();
        if heard_ms < 1_500 && !matches!(reason, LeaveReason::AutoEnd | LeaveReason::RepeatLoop) {
            return None;
        }
        let origin = self.origin_of(&t);
        Some((t, heard_ms, reason, origin))
    }

    /// Records a direct-pick leave (`DirectPick`) when the listener clicks another track.
    /// Returns `None` if the queue already ended naturally (`self.ended`) so a finished
    /// song is never double-counted or penalized as an early skip.
    fn direct_leave(&self) -> Option<(Track, u32, crate::taste::Origin)> {
        if self.ended {
            return None;
        }
        let t = self.current()?.clone();
        let heard_ms = self.heard_ms_now();
        (heard_ms >= 1_500).then(|| (t.clone(), heard_ms, self.origin_of(&t)))
    }

    /// Duration-aware summary of moving on from the song playing: `Some((t, false))` for
    /// natural end or substantial listen (`r >= 0.55`), `Some((t, true))` for early skip
    /// (`heard_ms >= 1_500 && r < 0.20`), `None` for offline cuts, turned-down songs, or
    /// mid-track / sub-1.5s leaves.
    #[cfg(test)]
    fn heard_as(&self, auto: bool, heard: bool) -> Option<(Track, bool)> {
        let (t, heard_ms, reason, _) = self.leave_outcome(auto, heard, false)?;
        let effective_dur = if t.duration_ms > 0 { t.duration_ms.min(360_000) } else { 180_000 };
        let r = (heard_ms as f32 / effective_dur as f32).clamp(0.0, 1.0);
        if matches!(reason, crate::taste::LeaveReason::AutoEnd | crate::taste::LeaveReason::RepeatLoop) || r >= 0.55 {
            Some((t, false))
        } else if r < 0.20 {
            Some((t, true))
        } else {
            None
        }
    }

    /// `cut`: the song was cut off by going offline (see `advance_past_cut`).
    fn advance_from(&mut self, auto: bool, heard: bool, cut: bool) -> bool {
        if self.index.is_none() {
            return false;
        }
        // Record continuous playback outcome (early skip, mid-track, substantial/outro, or full end).
        if let Some((t, heard_ms, reason, origin)) = self.leave_outcome(auto, heard, cut) {
            crate::pool::spawn(move || crate::taste::record_playback(&t, heard_ms, reason, origin));
        }
        // (A song of this PC's that played while the queue waited is not the queue's
        // to play again under Repeat one; with nowhere to move to, it stays the song.)
        let bridge = self.going.bridge.take();
        let again = auto && self.repeat == Repeat::Track && bridge.is_none();
        let moved = self.advance_on(again, cut);
        if !moved {
            self.going.bridge = bridge;
        }
        moved
    }

    /// `advance_from`, once what was heard is noted. `again`: the song once more.
    fn advance_on(&mut self, again: bool, cut: bool) -> bool {
        let Some(mut cur) = self.index else { return false };
        if again {
            self.select(cur);
            return true;
        }
        // Back from a song that was owed: the queue goes on from where it was.
        if let Some((tag, uri)) = self.going.detour.take() {
            if let Some(i) = self.entry(tag, &uri) {
                (self.index, cur) = (Some(i), i);
            }
        }
        // A song passed over while its service wasn't answering plays now that it
        // does, once, before the queue goes on (see `Going::owed`).
        if let Some(i) = self.owed_due() {
            self.going.detour = self.going.tags.get(cur).copied().zip(self.queue.get(cur).map(|t| t.uri.clone()));
            self.select(i);
            return true;
        }
        // Songs that won't play now are passed over for the next one that does: one
        // that failed for good this session (never by itself again), one whose
        // service isn't answering (owed: it plays once it does), and, while YouTube
        // refuses this computer or this PC is offline (see `net`), one that would have
        // to come from it (`playable_now`). The walk is undone whole (where the shuffle
        // is, and its order, which a lap under Repeat deals afresh) unless it finds
        // one, so the songs to come stay as they were.
        let before = (self.at, self.order.clone());
        let (mut next, mut passed) = (None, Vec::new());
        self.lapped = false;
        let mut walked = self.step();
        for _ in 0..self.queue.len() {
            match walked {
                Some(i) => match turn_of(&self.queue[i]) {
                    Turn::Now => {
                        next = Some(i);
                        break;
                    }
                    turn => {
                        if turn == Turn::Unanswering {
                            passed.push(i);
                        }
                        self.index = Some(i);
                        walked = self.step();
                    }
                },
                None => break,
            }
        }
        if next.is_none() {
            self.index = Some(cur);
            (self.at, self.order) = before.clone();
            self.lapped = false;
            // (Past a song cut off offline, none is tried that would need the
            // internet: it would only be cut off in turn, and the next after it.)
            if cut && !crate::net::up() {
                return false;
            }
            // (Nor, past a song that was only held back (its service limiting noobify,
            // or not answering), another that is held back the same: see `advance_held`.)
            if self.going.strict {
                return false;
            }
            // None plays now. Where that is only a limit or being offline, the next is
            // tried anyway (another copy of it may be found); one failed for good, or
            // whose service isn't answering, is not: the queue stays where it is.
            match self.step() {
                Some(i) if matches!(turn_of(&self.queue[i]), Turn::Now | Turn::Limited) => next = Some(i),
                Some(_) => {
                    (self.at, self.order) = before;
                    self.lapped = false;
                    return false;
                }
                None => {}
            }
        } else {
            for i in passed {
                self.owe(i);
            }
        }
        match next {
            Some(i) => {
                let i = if std::mem::take(&mut self.lapped) { self.drop_once(i) } else { i };
                self.select(i);
                true
            }
            None => {
                self.heard_ms = 0;
                false
            }
        }
    }

    /// The next entry in play order, moving shuffle's place on to it.
    fn step(&mut self) -> Option<usize> {
        if self.shuffle {
            if self.at + 1 < self.order.len() {
                self.at += 1;
                Some(self.order[self.at])
            } else if self.repeat == Repeat::All && !self.queue.is_empty() {
                // Another time round, in a new order that doesn't start with this song.
                self.deal();
                if self.order.len() > 1 {
                    self.order.rotate_left(1);
                }
                // The new round is the list's: what plays once was heard (see
                // `drop_once`); smart shuffle mixes new suggestions in as it goes.
                let loops: Vec<bool> = self.order.iter().map(|&i| self.loops(i)).collect();
                let mut keep = loops.iter();
                self.order.retain(|_| *keep.next().unwrap_or(&true));
                self.lapped = true;
                Some(self.order[0])
            } else {
                None
            }
        } else {
            let next = self.linear_next();
            self.lapped |= next.is_some_and(|i| self.index.is_some_and(|cur| i <= cur));
            next
        }
    }
}

/// The song now couldn't be played: stopped on it, saying `why`; `retry`: the listener
/// may try it again by hand (see `State::can_retry`).
fn stopped(s: &mut State, why: String, retry: bool) {
    (s.playing, s.loading, s.error, s.failed, s.slow) = (false, false, Some(why), true, None);
    s.going.retired = !retry;
}

#[cfg(test)]
thread_local! {
    /// Whether this test's player makes a breaker's trial behind a song of this PC's
    /// (see `Engine::trial_ahead`): it fetches the song for real, so only a test that
    /// gives the download its own answer says so.
    pub(crate) static TRIAL_AHEAD_HERE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A test's own songs of this PC's to play while the queue waits (see `bridge_songs`).
    pub(crate) static BRIDGE_SONGS: std::cell::RefCell<Vec<Track>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The songs of this PC's that can play while the queue waits for its services: the
/// files here that are where they were, and the saved songs whose audio is in the bank.
fn bridge_songs() -> Vec<Track> {
    #[cfg(test)]
    return BRIDGE_SONGS.with(|b| b.borrow().clone());
    #[cfg(not(test))]
    crate::local::all().into_iter().filter(|t| !crate::local::missing(&t.uri)).chain(youtube::saved().into_iter().filter(youtube::is_banked)).collect()
}

/// What is said, for a moment, of a song passed over because it couldn't be played.
fn skipped_words(name: &str, why: &str) -> String {
    if name.is_empty() { format!("Skipped a song: {why}") } else { format!("Skipped \"{name}\": {why}") }
}

/// How long what was said of a song passed over stays up, the next one playing.
const NOTICE_FOR: std::time::Duration = std::time::Duration::from_secs(8);

/// A player gone (its window signed out, or closed): every sound it had goes with it.
impl Drop for Engine {
    fn drop(&mut self) {
        // (Every sound let go of: no decoder outlives the player, and no seam tried out
        // is left showing as playing.)
        self.preview_stop(None);
        self.crossfade_cancel();
        self.yt = None;
        // (Its trial, never told of, is another player's to take.)
        self.give_back();
        self.ahead_cancel();
    }
}

/// A breaker's trial out behind a song of this PC's (see `Engine::trial_ahead`): the
/// service, the trial's token, the song fetched, and what stops waiting for it.
struct TrialAhead {
    provider: crate::resilience::Provider,
    token: u64,
    /// The queue's entry it is fetched for (see `Going::tags`), and its song.
    tag: u64,
    uri: String,
    stop: Arc<AtomicBool>,
}

/// Whether a song plays without asking YouTube (see `turn_of`): from this PC, the
/// bank, SoundCloud, or (while YouTube limits noobify) a stand-in.
/// Offline (see `net`), only what is on this PC: its own files, the bank, and a file
/// of its own standing in; SoundCloud's stream waits for the internet.
/// SoundCloud's own count only while it answers: neither limiting noobify nor with
/// its breaker open (see `resilience`).
pub fn playable_now(t: &Track) -> bool {
    if !crate::net::up() {
        return youtube::is_banked(t) || matches!(crate::standin::ready(t), Some(crate::standin::StandIn::Local(_)));
    }
    let sound = || !crate::limits::SOUNDCLOUD.limited() && !crate::resilience::down(crate::resilience::Provider::SoundCloud);
    // (A file found missing when its turn came is kept out for the session, see
    // `Engine::song_failed`: not offered again a few seconds later, when the look at
    // the disk that `local::missing` keeps has been let go of.)
    (crate::local::is_local(&t.uri) && !crate::local::missing(&t.uri) && !crate::resilience::quarantined(&t.uri)) || youtube::is_banked(t) || ((t.uri.starts_with("soundcloud:") || youtube::chose_sound(t)) && sound()) || crate::standin::ready(t).is_some()
}

enum Cmd {
    Connect,
    /// Start the queue's current song. Each asks with the next number of `loads`; only
    /// the newest is carried out, so a burst of skips starts just the song landed on.
    LoadCurrent(u64),
    Play,
    Pause,
    /// A jump in the song of this load (see `PlayerHandle::seek_in`).
    Seek(u64, u32),
    /// Ask Spotify for songs similar to this track, artist or album uri.
    Radio(String, std::sync::mpsc::Sender<Result<Vec<Track>, String>>),
    Artist(String, std::sync::mpsc::Sender<Result<Artist, String>>),
    Similar(String, Vec<(String, String)>, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Albums(Vec<String>, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Releases(String, usize, std::sync::mpsc::Sender<Result<Vec<Card>, String>>),
    Album(String, std::sync::mpsc::Sender<Result<Album, String>>),
    /// News from the YouTube playback with this number.
    Yt(u64, youtube::Event),
    /// The connected session, and the runtime it lives on, for an asker who waits for
    /// it until the time given: one asked for after that is not connected for.
    Session(Instant, std::sync::mpsc::Sender<Result<(Session, tokio::runtime::Handle), String>>),
    /// The connecting begun with this number (see `Engine::begin_connect`) is over.
    Connected(u64, Result<Session, String>),
    /// Swap this song's YouTube match for another version.
    Rematch(Track, Option<String>),
    /// Switch the song (by uri), if it is still the one playing, to its music video's
    /// own sound (`true`) or back to the record's, carrying on from the same place: by
    /// the other sound taking over as it plays (see `Engine::stage`) where it can, or
    /// else started again from this point (on the clock of the sound switched to) as the
    /// last field says.
    Revoice(String, bool, u32, bool),
    /// The sound staged to take over (by its number) is due to now.
    RevoiceGo(u64),
    /// Time to look again whether the song playing blends into the next (see
    /// `Engine::crossfade_check`), for the look-ahead with this number.
    Crossfade(u64),
    /// The crossfade was changed in Settings: the song playing blends by it from now on
    /// (see `Engine::crossfade_changed`).
    CrossfadeChanged,
    /// A playlist's mix was changed (see `transitions`): the song playing hands over to
    /// the next by it from now on, as for `CrossfadeChanged`.
    MixChanged,
    /// Listening along: the blend into the room's next song its host named, to make
    /// with it here; `None`: none now (see `Engine::party_mix`).
    PartyMix(Option<Box<crate::along::PartyMixGo>>),
    /// Time to look again at the blend with the room (see `Engine::party_step`), for
    /// the one with this number.
    PartyMixStep(u64),
    /// Try a seam of a playlist's mix out (see `PlayerHandle::preview_transition`).
    Preview(Box<PreviewAsk>),
    /// Stop the seam being tried out.
    PreviewStop,
    /// The lengths of a seam's two songs were read beside the player, for the preview
    /// with this number (see `Engine::preview_start`): it starts, if still asked for.
    PreviewReady(u64, Box<PreviewReady>),
    /// What a song of the seam tried out (that preview's number; the second song: true)
    /// says.
    PreviewYt(u64, bool, youtube::Event),
    /// The seam tried out (by its number) moves on to its next stage (the step it was
    /// asked for at: see `Engine::preview_after`).
    PreviewStep(u64, u32),
    /// The song (by uri) is to keep the sound it plays now after all: one staged to take
    /// over from it is let go.
    RevoiceCancel(String),
    /// Fetch the songs to come ahead again: they changed while the song plays.
    Ahead,
    /// Ask for this batch of autoplay's songs (see `Engine::ask_picks`).
    Picks(crate::autoplay::Ask),
    /// The song of this load has not started in a while: said why (false), or, at the
    /// limit, given up on (true) rather than left loading for good.
    /// (Which wait it is of, then the load. See `Engine::expect_start`.)
    Overdue(u64, u64, bool),
    /// The song of this load couldn't be played and the queue is to go on by itself
    /// now, if that load is still the one on: after the beat a song the listener
    /// started is given once it has failed twice (any press meanwhile is another load,
    /// and wins), or once a service that wasn't answering is due its trial (see
    /// `Engine::park`).
    MoveOn(u64),
    /// While a song of this PC's plays in place of the queue's (load given), a
    /// breaker's trial may be due: see `Engine::trial_ahead`.
    TrialAhead(u64),
    /// What became of the trial with this token, fetched behind a song of this PC's.
    TrialDone(u64, youtube::Tried),
    /// A party began here while a song of this PC's played in place of the queue's,
    /// or (true) this noobify began listening along in someone's room: see
    /// `Engine::end_bridge`.
    EndBridge(bool),
    /// The trial with this token, fetched behind a song of this PC's, is still coming:
    /// see `Engine::trial_beat`. (0: only looked at, after the queue was changed.)
    TrialBeat(u64),
    /// Next, pressed while a song of this PC's plays in place of the queue's and
    /// nothing of the queue's plays: see `Engine::bridge_next`.
    BridgeNext,
}

impl Cmd {
    /// Whether the listener hears or waits on it (see `CmdTx`): a song started, played,
    /// paused, sought, its sound switched, said slow or given up on, news of what plays,
    /// Spotify connected (which songs wait on). The rest are reads through the session.
    fn foreground(&self) -> bool {
        match self {
            Cmd::LoadCurrent(_) | Cmd::Play | Cmd::Pause | Cmd::Seek(..) | Cmd::Yt(..) | Cmd::Overdue(..) | Cmd::MoveOn(_) | Cmd::TrialAhead(_) | Cmd::TrialDone(..) | Cmd::EndBridge(_) | Cmd::TrialBeat(_) | Cmd::BridgeNext | Cmd::Rematch(..) | Cmd::Revoice(..) | Cmd::RevoiceGo(_) | Cmd::RevoiceCancel(_) | Cmd::Crossfade(_) | Cmd::CrossfadeChanged | Cmd::MixChanged | Cmd::PartyMix(_) | Cmd::PartyMixStep(_) | Cmd::Preview(_) | Cmd::PreviewStop | Cmd::PreviewReady(..) | Cmd::PreviewYt(..) | Cmd::PreviewStep(..) | Cmd::Connected(..) => true,
            Cmd::Connect | Cmd::Session(..) | Cmd::Radio(..) | Cmd::Artist(..) | Cmd::Similar(..) | Cmd::Albums(..) | Cmd::Releases(..) | Cmd::Album(..) | Cmd::Ahead | Cmd::Picks(_) => false,
        }
    }

    /// Its name, for the e2e stress test's measure of how soon each is taken up.
    #[cfg(any(test, feature = "e2e"))]
    fn kind(&self) -> &'static str {
        match self {
            Cmd::LoadCurrent(_) => "LoadCurrent",
            Cmd::Play => "Play",
            Cmd::Pause => "Pause",
            Cmd::Seek(..) => "Seek",
            Cmd::Yt(..) => "Yt",
            Cmd::Overdue(..) => "Overdue",
            Cmd::MoveOn(_) => "MoveOn",
            Cmd::Connected(..) => "Connected",
            _ => "other",
        }
    }
}

/// A command on its way, with when it was sent.
struct Sent {
    at: Instant,
    cmd: Cmd,
}

/// Foreground commands sent and not yet taken up, and a wake for whoever waits on them
/// (see `Engine::connect`).
#[derive(Default)]
struct FgSignal {
    pending: AtomicUsize,
    notify: tokio::sync::Notify,
}

/// Where the player's commands go: what the listener hears and waits on (see
/// `Cmd::foreground`) has a lane of its own, always read first (see `Engine::run`), so
/// a song started, a pause or a song given up on never waits behind reads through the
/// session, nor behind Spotify being connected to.
#[derive(Clone)]
struct CmdTx {
    fg: UnboundedSender<Sent>,
    bg: UnboundedSender<Sent>,
    signal: Arc<FgSignal>,
}

impl CmdTx {
    fn send(&self, cmd: Cmd) -> Result<(), tokio::sync::mpsc::error::SendError<Cmd>> {
        let back = |e: tokio::sync::mpsc::error::SendError<Sent>| tokio::sync::mpsc::error::SendError(e.0.cmd);
        let sent = Sent { at: Instant::now(), cmd };
        if sent.cmd.foreground() {
            self.signal.pending.fetch_add(1, Ordering::SeqCst);
            self.fg.send(sent).map_err(|e| {
                self.signal.pending.fetch_sub(1, Ordering::SeqCst);
                back(e)
            })?;
            self.signal.notify.notify_waiters();
            Ok(())
        } else {
            self.bg.send(sent).map_err(back)
        }
    }

    fn is_closed(&self) -> bool {
        self.fg.is_closed()
    }
}

/// The engine's ends of the two lanes (see `CmdTx`).
struct Lanes {
    fg: UnboundedReceiver<Sent>,
    bg: UnboundedReceiver<Sent>,
    signal: Arc<FgSignal>,
}

impl Lanes {
    /// The next command waiting, the foreground's first (for tests).
    #[cfg(test)]
    fn try_recv(&mut self) -> Result<Cmd, tokio::sync::mpsc::error::TryRecvError> {
        match self.fg.try_recv() {
            Ok(sent) => {
                self.signal.pending.fetch_sub(1, Ordering::SeqCst);
                Ok(sent.cmd)
            }
            Err(_) => self.bg.try_recv().map(|sent| sent.cmd),
        }
    }
}

fn lanes() -> (CmdTx, Lanes) {
    let ((fg, fg_rx), (bg, bg_rx)) = (unbounded_channel(), unbounded_channel());
    let signal = Arc::new(FgSignal::default());
    (CmdTx { fg, bg, signal: signal.clone() }, Lanes { fg: fg_rx, bg: bg_rx, signal })
}

/// How soon each foreground command was taken up after it was sent, in µs, by kind
/// (the e2e stress test's measure; the newest `DISPATCH_KEPT`).
#[cfg(any(test, feature = "e2e"))]
static DISPATCH: Mutex<Vec<(&'static str, u32)>> = Mutex::new(Vec::new());
#[cfg(any(test, feature = "e2e"))]
const DISPATCH_KEPT: usize = 20_000;

#[cfg(any(test, feature = "e2e"))]
fn note_dispatch(sent: &Sent) {
    let us = u32::try_from(sent.at.elapsed().as_micros()).unwrap_or(u32::MAX);
    let mut kept = DISPATCH.lock().unwrap_or_else(|e| e.into_inner());
    if kept.len() >= DISPATCH_KEPT {
        kept.remove(0);
    }
    kept.push((sent.cmd.kind(), us));
}

/// What `note_dispatch` kept, taken (for the e2e stress test).
#[cfg(any(test, feature = "e2e"))]
pub(crate) fn take_dispatch() -> Vec<(&'static str, u32)> {
    std::mem::take(&mut *DISPATCH.lock().unwrap_or_else(|e| e.into_inner()))
}

/// In tests and the e2e stress test: Spotify is connected to by waiting this long and
/// then failing, as a Spotify that doesn't answer does (no network is used).
#[cfg(any(test, feature = "e2e"))]
pub(crate) static CONNECT_HANGS: Mutex<Option<std::time::Duration>> = Mutex::new(None);

/// Opens a session: the token (which may go to Spotify for a fresh one) and the
/// session itself, beside the player's loop (see `Engine::begin_connect`).
async fn open_session(api: Option<Api>) -> Result<Session, String> {
    #[cfg(any(test, feature = "e2e"))]
    {
        let hangs = *CONNECT_HANGS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hangs) = hangs {
            tokio::time::sleep(hangs).await;
            return Err("Spotify did not answer".to_owned());
        }
    }
    let token = tokio::task::spawn_blocking(move || api.ok_or("Spotify is not connected".to_owned()).and_then(|api| api.token())).await.map_err(|e| e.to_string())?;
    crate::session::open(token).await.inspect_err(|e| {
        if crate::net::offline_words(e) {
            crate::net::failed("spotify.com", crate::net::Failure::Unreachable);
        }
    })
}

/// How long Spotify, once it couldn't be connected to, is left alone before a song
/// tries it again: each try holds the player up for as long as Spotify takes to not
/// answer (half a minute, see `session::open`), which every song in a row would
/// otherwise wait. Longer each time it fails again (see `SpotifyDown::wait`). Coming
/// back online forgets it (`Cmd::Connect`), and a page the listener opens tries
/// Spotify whatever it is.
const SPOTIFY_BACKOFF: std::time::Duration = std::time::Duration::from_secs(120);
/// The longest it is left alone, however often it failed.
const SPOTIFY_BACKOFF_MOST: std::time::Duration = std::time::Duration::from_secs(480);

/// What `Engine::connect_session` says when it stops waiting for Spotify to be connected
/// to, the listener having asked for something else meanwhile (which comes first):
/// connecting goes on beside the loop.
const CONNECT_LET_GO: &str = "Spotify is still being connected to";

/// Spotify as the player last found it, for what reads through it next (see
/// `Engine::connect_session_for_song`): since when it couldn't be connected to, with what it
/// said, and how many times in a row.
#[derive(Default)]
struct SpotifyDown {
    since: Option<(Instant, String)>,
    failures: u32,
}

impl SpotifyDown {
    /// How long it is left alone after its last failure: `SPOTIFY_BACKOFF`, twice that
    /// after the second in a row, twice again after the third, and no longer.
    fn wait(&self) -> std::time::Duration {
        (SPOTIFY_BACKOFF * 2u32.pow(self.failures.saturating_sub(1).min(8))).min(SPOTIFY_BACKOFF_MOST)
    }

    /// It couldn't be connected to (`now`), saying `why`.
    fn failed(&mut self, now: Instant, why: String) {
        self.failures += 1;
        self.since = Some((now, why));
    }

    /// It was connected to, or this PC is back online (it is tried afresh): nothing is
    /// held against it, and its next failure is its first.
    fn clear(&mut self) {
        *self = Self::default();
    }

    /// What it said, while (at `now`) it is still left alone; `None` once it is tried.
    fn holds(&self, now: Instant) -> Option<&str> {
        self.since.as_ref().filter(|(at, _)| now.saturating_duration_since(*at) < self.wait()).map(|(_, why)| why.as_str())
    }
}

/// When a song not started yet is said to be taking long, and why.
const SLOW: std::time::Duration = std::time::Duration::from_secs(8);
/// When a song not started yet is given up on, with why, so nothing loads for ever.
/// Long enough for every honest way a song comes (YouTube's slow way, another upload,
/// SoundCloud's), each of which is cut off well within it (see `youtube::fill`).
const LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Whether autoplay may pick songs: it is on, and this isn't listening along (the
/// friend's next song comes instead). Never asked with the player's state locked.
fn autoplay_on() -> bool {
    crate::config::load().autoplay && crate::along::following().is_none()
}

/// Whether this isn't listening along: the queue is this noobify's own, so smart
/// shuffle may mix songs into it.
fn alone() -> bool {
    crate::along::following().is_none()
}

/// Whether the services a batch of autoplay's songs for `seed` is asked of are open:
/// the gated one its own picks come from (see `own_picks_from`) and the catalogue's,
/// whose neighbours every batch has (see `dig::radio`). Shut, a batch that came empty
/// couldn't be asked.
/// Offline (see `net`), shut too: a batch from this PC that came empty is asked of the
/// services once back.
fn picks_open(seed: &str) -> bool {
    crate::net::may(crate::net::Turn::Autoplay) && own_picks_from(seed).is_none_or(|own| !own.limited()) && !crate::limits::DEEZER.limited()
}

/// The gated service a batch for `seed` asks for its own picks, as `Engine::ask_picks`
/// asks them: YouTube's mix for a video (`youtube::mix`), SoundCloud's related tracks
/// for a SoundCloud track (`youtube::sound_related`). None for the rest: Spotify's
/// station comes through the playback session, which no gate holds back (Spotify's
/// gate is the Web API's, see `api`), and a record or a song of the listener's own
/// has no picks of its own, only the catalogue's.
fn own_picks_from(seed: &str) -> Option<&'static crate::limits::Limiter> {
    if youtube::is_sound(seed) {
        Some(&crate::limits::SOUNDCLOUD)
    } else if youtube::is_video(seed) {
        Some(&crate::limits::YOUTUBE_MEDIA)
    } else {
        None
    }
}

/// Autoplay's clock (see `autoplay`): ms since the first time it was read.
fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Each time this PC is back online (see `net`), the player's turns: first of all, the
/// song that stopped for want of the internet goes on (and stand-ins found meanwhile,
/// this PC's files alone, are let go of); then Spotify's session is opened again.
fn back_online(state: Arc<Mutex<State>>, tx: CmdTx, loads: Arc<AtomicU64>, no_spotify: bool) {
    use crate::net::Turn;
    crate::pool::spawn(move || {
        let mut seen = crate::net::returns();
        while !tx.is_closed() {
            crate::net::wait_back(Turn::Playing, &mut seen);
            crate::standin::back_online();
            let stopped = {
                let s = state.locked();
                !s.playing && !s.loading && s.failed && s.error.as_deref().is_some_and(|e| e.starts_with(crate::net::OFFLINE))
            };
            if stopped {
                load_current(&tx, &loads);
            }
            // (Not streaming from Spotify itself, this only has it tried again at once by
            // whatever reads through the session next: see `Cmd::Connect`.)
            if !no_spotify && crate::net::wait_turn(Turn::Spotify, std::time::Duration::from_secs(60)) {
                let _ = tx.send(Cmd::Connect);
            }
        }
    });
}

/// Asks the engine to start the current song (see `Cmd::LoadCurrent`).
fn load_current(tx: &CmdTx, loads: &AtomicU64) {
    let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = tx.send(Cmd::LoadCurrent(n));
}

/// `load_current`, for the song now on started again (found elsewhere, or as another
/// version): one the `listener` started themselves is still theirs (see
/// `PlayerHandle::load_chosen`), so that failing again it stays, saying why, and has
/// the listener's own go at YouTube. One that came up by itself stays that.
fn load_again(tx: &CmdTx, loads: &AtomicU64, chosen: &AtomicU64, listener: bool) {
    let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
    if listener {
        chosen.store(n, Ordering::SeqCst);
    }
    let _ = tx.send(Cmd::LoadCurrent(n));
}

/// What the playback session knows of an artist.
#[derive(Default)]
pub struct Artist {
    pub name: String,
    /// The artist's own picture, at its largest.
    pub portrait: Option<String>,
    /// The year the artist's work begins, when Spotify says.
    pub since: Option<u16>,
    pub top: Vec<Track>,
    /// The ids of the albums, the singles and EPs, the compilations, and the records
    /// of others this artist appears on, each in Spotify's order (see `listed`).
    pub groups: [Vec<String>; 4],
    /// Similar artists as (id, name), when Spotify lists them.
    pub related: Vec<(String, String)>,
}

#[derive(Clone)]
pub struct PlayerHandle {
    pub state: Arc<Mutex<State>>,
    tx: CmdTx,
    loads: Arc<AtomicU64>,
    /// The load the listener asked for themselves (see `load_chosen`).
    chosen: Arc<AtomicU64>,
    /// Bits of the volume as an `f32`, for the songs' playback.
    volume: Arc<AtomicU32>,
}

impl PlayerHandle {
    /// Starts the engine thread. Spotify's session is opened by the first that reads
    /// through it (the library's sync, see `with_session`).
    pub fn start(no_spotify: bool, api: Option<Api>, notify: Notify, volume: f32) -> Result<Self, String> {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64 | 1);
        let state = Arc::new(Mutex::new(State {
            queue: Vec::new(),
            index: None,
            playing: false,
            loading: false,
            shuffle: false,
            repeat: Repeat::Off,
            error: None,
            failed: false,
            slow: None,
            versions: Default::default(),
            ended: false,
            pos_ms: 0,
            pos_at: Instant::now(),
            heard_ms: 0,
            order: Vec::new(),
            at: 0,
            rng: seed,
            auto: Default::default(),
            picks: Default::default(),
            mine: Default::default(),
            voice: None,
            audio_len: None,
            revoices: 0,
            smart: Default::default(),
            hints: Default::default(),
            once: Default::default(),
            lapped: false,
            going: Default::default(),
        }));
        // Shuffle and repeat as they were left.
        let cfg = crate::config::load();
        state.locked().restore_modes(cfg.shuffle, cfg.repeat);
        let (tx, rx) = lanes();
        *CROSSFADE_TELL.lock().unwrap() = Some(tx.clone());
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let volume_bits = Arc::new(AtomicU32::new(volume.to_bits()));
        let loads = Arc::new(AtomicU64::new(0));
        let chosen = Arc::new(AtomicU64::new(0));
        let engine = Engine {
            tx: tx.clone(),
            loads: loads.clone(),
            chosen: chosen.clone(),
            volume: volume_bits.clone(),
            yt: None,
            yt_count: 0,
            api,
            state: state.clone(),
            no_spotify,
            notify,
            session: None,
            sought: None,
            listener: false,
            struck: None,
            trial: None,
            ahead_trial: None,
            asking: None,
            fault: None,
            counted: None,
            notice: None,
            waiting: None,
            waits: 0,
            spotify_down: Default::default(),
            staged: None,
            fading_yt: None,
            crossfade_staged: None,
            xf_gen: 0,
            crossfade_go: None,
            crossfade_failed: None,
            jumped_to: None,
            started: None,
            entered: None,
            party_arm: None,
            party_gen: 0,
            mix_planned: false,
            preview: None,
            previews: 0,
            preview_waiting: None,
            connecting: None,
            connects: 0,
            session_waiters: Vec::new(),
            waited_on: None,
        };
        crate::pool::spawn(move || rt.block_on(engine.run(rx)));
        back_online(state.clone(), tx.clone(), loads.clone(), no_spotify);
        let handle = Self { state, tx, loads, chosen, volume: volume_bits };
        handle.set_volume(volume);
        crate::remote::serve(handle.clone());
        Ok(handle)
    }

    /// Replaces the queue and starts playing at `index`.
    /// Plays these shuffled, from a song picked at random: while YouTube refuses this
    /// computer, one that plays without it, when there is one.
    pub fn play_shuffled(&self, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        let hints = crate::shuffle::hints(&tracks);
        // (Asked before the state is locked: see `along::capability`.)
        let own_shuffle = crate::along::capability().can(crate::along::Action::Shuffle);
        let mut s = self.state.locked();
        s.hints = hints;
        // (Listening along, the host's shuffle is the party's: this listener's own stays
        // as it was, as their repeat does, whether the song is asked of the host or they
        // are asked about leaving, and stay.)
        if own_shuffle {
            s.set_shuffle(true);
        }
        let pick = s.random(tracks.len());
        let refused = youtube::refused();
        drop(s);
        let start = if refused { (0..tracks.len()).map(|n| (pick + n) % tracks.len()).find(|&i| playable_now(&tracks[i])).unwrap_or(pick) } else { pick };
        self.remember();
        self.play_tracks(tracks, start);
    }

    pub fn play_tracks(&self, tracks: Vec<Track>, index: usize) {
        // Listening along, the song (and its list) is asked of the room's host instead.
        if tracks.get(index).is_some_and(|t| !t.unloaded())
            && crate::along::following().is_some()
            && crate::along::ask(crate::along::Ask::Play(tracks.clone(), index))
        {
            return;
        }
        // Songs Spotify could not describe are left out; the chosen one keeps its place.
        let chosen = tracks.get(index).map(|t| t.uri.clone());
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if tracks.is_empty() {
            return;
        }
        let index = chosen.and_then(|uri| tracks.iter().position(|t| t.uri == uri)).unwrap_or(0);
        // Shuffled, what the deal knows of the songs (read unlocked).
        let hints = self.state.locked().shuffle().then(|| crate::shuffle::hints(&tracks));
        let mut s = self.state.locked();
        if let Some((prev, heard_ms, origin)) = s.direct_leave() {
            if tracks.get(index).is_none_or(|next| next.uri != prev.uri) {
                crate::pool::spawn(move || crate::taste::record_playback(&prev, heard_ms, crate::taste::LeaveReason::DirectPick, origin));
            }
        }
        if let Some(hints) = hints {
            s.hints = hints;
        }
        // What the listener queued themselves stays, ahead of the list (hosting a party,
        // what anyone in it queued). Listening along, the queue is the party's: the
        // room's song takes its place whole.
        if crate::along::following().is_none() {
            if crate::along::started() {
                crate::along::host_listed(&tracks);
            }
            s.play_list(tracks, index);
        } else {
            s.queue = tracks;
            s.fresh_run();
            s.mine.clear();
            s.select(index);
            if s.shuffle {
                s.deal();
            }
        }
        drop(s);
        self.load_chosen();
    }

    /// For the demo's clips (`--playing`): `tracks` queued and the one at `index` shown
    /// playing from `from_ms`, its clock running, though nothing is loaded or heard; or
    /// paused there (`--paused`).
    pub fn seem_playing(&self, tracks: Vec<Track>, index: usize, from_ms: u32, playing: bool) {
        let mut s = self.state.locked();
        s.queue = tracks;
        s.fresh_run();
        s.mine.clear();
        s.select(index);
        s.set_pos(from_ms);
        (s.playing, s.loading) = (playing, false);
    }

    /// A party's member played `first` from a list (see `along::obey`): it plays now,
    /// and `rest`, the rest of the list, comes after what anyone queued themselves.
    pub fn play_list_now(&self, first: Track, rest: Vec<Track>) {
        let all: Vec<Track> = std::iter::once(&first).chain(&rest).cloned().collect();
        let hints = self.state.locked().shuffle().then(|| crate::shuffle::hints(&all));
        let mut s = self.state.locked();
        if let Some(hints) = hints {
            s.hints = hints;
        }
        s.play_list(std::iter::once(first).chain(rest).collect(), 0);
        drop(s);
        self.load_chosen();
    }

    /// More of the list playing, at the end of the queue (not anyone's own queue: a list
    /// played next takes its place, see `State::play_list`).
    pub fn append_list(&self, tracks: Vec<Track>) {
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if self.state.locked().append(tracks) {
            self.load_chosen();
        } else {
            self.next_changed();
        }
    }

    pub fn jump(&self, index: usize, uri: &str) {
        let mut s = self.state.locked();
        // (The row clicked showed `uri` there: the queue may have changed since.)
        let Some(index) = s.shown(index, uri) else { return };
        if index < s.queue.len() {
            if s.index != Some(index) {
                if let Some((prev, heard_ms, origin)) = s.direct_leave() {
                    crate::pool::spawn(move || crate::taste::record_playback(&prev, heard_ms, crate::taste::LeaveReason::DirectPick, origin));
                }
            }
            // One autoplay picked carries on its run; any other is something new (the
            // songs it picked to come stay, as they are seen).
            if !s.auto.contains(&s.queue[index].uri) && !s.smart.songs.contains(&s.queue[index].uri) {
                s.picks.new_run();
            }
            // (Their own pick: nothing passed over before it is gone back to.)
            (s.going.owed, s.going.detour) = (Default::default(), None);
            s.go_to(index);
            drop(s);
            self.load_chosen();
        }
    }

    /// The song that couldn't be played, tried again as the listener asks (the
    /// player bar's Retry): as a press of Play on it is.
    pub fn retry(&self) {
        if crate::along::ask(crate::along::Ask::Toggle) {
            return;
        }
        let s = self.state.locked();
        // (Not one that failed a second time and is being moved on from.)
        if s.index.is_some() && s.can_retry() {
            drop(s);
            self.load_chosen();
        }
    }

    /// A party began here while a song of this PC's played in place of the queue's
    /// (see `along::share_from`): it ends, and the queue's own song is the song again.
    pub fn end_bridge(&self) {
        if self.state.locked().bridging() {
            let _ = self.tx.send(Cmd::EndBridge(false));
        }
    }

    /// This noobify began listening along in someone's room (see `along::follow_as`):
    /// a song of this PC's playing in place of the queue's ends, whatever the room
    /// plays (nothing, or paused, too), and a trial out behind it is given back.
    pub fn end_bridge_as_guest(&self) {
        let _ = self.tx.send(Cmd::EndBridge(true));
    }

    /// Puts `with` in the place of song `uri` wherever it is in the queue (another
    /// version of it, chosen in "Choose a version"), starting it if that song was the
    /// one playing. False when the song was nowhere in the queue.
    pub fn replace(&self, uri: &str, with: Track) -> bool {
        let current = self.state.locked().current().is_some_and(|t| t.uri == uri);
        // Listening along, the song is asked of the room's host instead.
        if current && crate::along::ask(crate::along::Ask::Play(vec![with.clone()], 0)) {
            return true;
        }
        let mut s = self.state.locked();
        let mut found = false;
        for t in s.queue.iter_mut().filter(|t| t.uri == uri) {
            *t = Track { from: t.from.clone(), ..with.clone() };
            found = true;
        }
        if s.auto.remove(uri) {
            s.auto.insert(with.uri.clone());
        }
        if s.mine.remove(uri) {
            s.mine.insert(with.uri.clone());
        }
        if s.smart.songs.remove(uri) {
            s.smart.songs.insert(with.uri.clone());
        }
        if s.once.remove(uri) {
            s.once.insert(with.uri.clone());
        }
        drop(s);
        if current {
            self.load_chosen();
        } else if found {
            self.next_changed();
        }
        found
    }

    /// Takes one upcoming song out of the queue (see `State::remove`). Removing an
    /// auto-suggested song (Autoplay / Smart Shuffle) records a negative `TasteModel` signal.
    pub fn remove(&self, index: usize) {
        let (on, alone) = (autoplay_on(), alone());
        let removed = self.state.locked().remove(index, on, alone, &crate::dig::unwanted);
        self.next_changed();
        if alone {
            if let Some(track) = removed {
                crate::pool::spawn(move || crate::taste::record_queue_remove(&track));
            }
        }
    }

    /// As `remove`, for a queue row that showed song `uri` at `index`: the song taken
    /// out is that one, wherever it is now (see `State::shown`).
    pub fn remove_shown(&self, index: usize, uri: &str) {
        let (on, alone) = (autoplay_on(), alone());
        let removed = {
            let mut s = self.state.locked();
            s.shown(index, uri).and_then(|i| s.remove(i, on, alone, &crate::dig::unwanted))
        };
        self.next_changed();
        if alone {
            if let Some(track) = removed {
                crate::pool::spawn(move || crate::taste::record_queue_remove(&track));
            }
        }
    }

    /// Takes one upcoming song out of the queue because it was explicitly turned down
    /// ("Not interested"), without also recording a queue-remove skip signal.
    pub fn remove_passed(&self, index: usize) {
        let (on, alone) = (autoplay_on(), alone());
        self.state.locked().remove(index, on, alone, &crate::dig::unwanted);
        self.next_changed();
    }

    /// The songs to come changed (shuffle, repeat, the queue itself): the song playing
    /// hands over to whichever comes next now, planned again at once (a blend got
    /// ready for another let go of; see `Engine::crossfade_changed`).
    fn next_changed(&self) {
        let _ = self.tx.send(Cmd::MixChanged);
    }

    /// For the demo (`--shuffle`): shuffle on, or smart shuffle with `like` waiting
    /// to be mixed in as its suggestions.
    pub fn demo_shuffle(&self, smart: bool, like: Vec<Track>) {
        let mut s = self.state.locked();
        s.picks.keep_first(like);
        if smart {
            s.set_smart(true, &|_| false);
        } else {
            s.set_shuffle(true);
        }
    }

    /// The shuffle button and its key (see `State::cycle_shuffle`): off, shuffle,
    /// smart shuffle, off. What the deal knows of the songs is read first, unlocked.
    /// Nothing for a guest of a listening party, whose host's order the party plays in:
    /// their own shuffle stays as it was, as their repeat does (see `views::repeat_after`).
    pub fn cycle_shuffle(&self) {
        if !Self::shuffles_its_own() {
            return;
        }
        let queue = {
            let s = self.state.locked();
            (!s.shuffle()).then(|| s.queue.clone())
        };
        let hints = queue.map(|q| crate::shuffle::hints(&q));
        let mut s = self.state.locked();
        if let Some(hints) = hints {
            s.hints = hints;
        }
        let was = s.smart();
        s.cycle_shuffle(&crate::dig::unwanted);
        // Turned on by the listener: songs like the list asked for now if none wait.
        let ask = (!was && s.smart()).then(|| s.smart_turned_on(alone(), clock_ms(), &crate::dig::unwanted)).flatten();
        drop(s);
        if let Some(ask) = ask {
            crate::trace("autoplay: smart shuffle turned on; asking for more");
            let _ = self.tx.send(Cmd::Picks(ask));
        }
        self.remember();
        self.next_changed();
    }

    /// Whether the shuffle is this listener's to turn (see `cycle_shuffle`).
    fn shuffles_its_own() -> bool {
        crate::along::capability().can(crate::along::Action::Shuffle)
    }

    /// Shuffle on or off, as the linked phone asks (see `cycle_shuffle`, which this is
    /// but for smart shuffle).
    pub fn shuffle_to(&self, on: bool) {
        if !Self::shuffles_its_own() || self.state.locked().shuffle() == on {
            return;
        }
        let hints = crate::shuffle::hints(&self.state.locked().queue.clone());
        let mut s = self.state.locked();
        s.hints = hints;
        s.set_shuffle(on);
        drop(s);
        self.remember();
        self.next_changed();
    }

    /// Pauses this player, whatever party it is in (see `companion_audio::guard`).
    pub fn pause_here(&self) {
        let _ = self.tx.send(Cmd::Pause);
    }

    /// Repeat set (the repeat button and its key), and kept for next time.
    pub fn set_repeat(&self, repeat: Repeat) {
        self.state.locked().repeat = repeat;
        self.remember();
        self.next_changed();
    }

    /// Keeps shuffle and repeat as they are now in the settings, for the next start.
    fn remember(&self) {
        let (shuffle, repeat) = self.state.locked().modes();
        let cfg = crate::config::load();
        if (cfg.shuffle, cfg.repeat) != (shuffle, repeat) {
            crate::config::update(|c| (c.shuffle, c.repeat) = (shuffle, repeat));
        }
    }

    /// Drops everything after the current song (see `State::clear_upcoming`). Gives
    /// what was dropped, in the order it would have played (for Undo).
    pub fn clear_upcoming(&self) -> Cleared {
        let gone = self.state.locked().clear_upcoming();
        self.next_changed();
        gone
    }

    /// Puts cleared songs back after the song playing (Undo). Songs the player picked
    /// by itself since give way to them as to any song queued, unless all that comes
    /// back was picked too. Smart shuffle's come back as its suggestions (see
    /// `State::put_back`).
    pub fn put_back(&self, gone: Cleared) {
        let mut s = self.state.locked();
        if s.put_back(gone, &crate::dig::unwanted) {
            drop(s);
            self.load_chosen();
        } else {
            drop(s);
            self.next_changed();
        }
    }

    /// Moves the song at place `from` among those still to come to place `to` (both
    /// counted from the next song), as dragged in the queue.
    pub fn move_upcoming(&self, from: usize, to: usize) {
        self.state.locked().move_upcoming(from, to);
        self.next_changed();
    }

    /// Adds several songs to the end of the queue, as the listener's own (see
    /// `Track::from`: songs queued by hand count as themselves, whatever list they
    /// were queued from).
    pub fn enqueue_all(&self, mut tracks: Vec<Track>) {
        crate::jump::tag(&mut tracks, None);
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if tracks.is_empty() || crate::along::ask(crate::along::Ask::Queue(tracks.clone(), false)) {
            return;
        }
        self.queue_all_mine(tracks);
    }

    /// Puts several songs right after the one playing, in their order and as the
    /// listener's own (a whole album's Play next). With nothing playing they are the
    /// queue, as `enqueue_all` makes them. In a party, asked as any Play next is.
    pub fn enqueue_all_next(&self, mut tracks: Vec<Track>) {
        crate::jump::tag(&mut tracks, None);
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if tracks.is_empty() || crate::along::ask(crate::along::Ask::Queue(tracks.clone(), true)) {
            return;
        }
        let mut s = self.state.locked();
        if s.index.is_none() {
            drop(s);
            return self.queue_all_mine(tracks);
        }
        s.drop_auto();
        s.insert_all_next(tracks);
        drop(s);
        self.next_changed();
    }

    /// Adds the rest of a list that is playing to the end of the queue (songs that
    /// arrived after Play, a radio's next batch), each still saying which list it is.
    pub fn enqueue_listed(&self, tracks: Vec<Track>) {
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !t.unloaded()).collect();
        if tracks.is_empty() || crate::along::ask(crate::along::Ask::More(tracks.clone())) {
            return;
        }
        // Hosting a party: the list goes on, as the list (see `State::play_list`).
        if crate::along::started() && crate::along::following().is_none() {
            self.append_list(tracks);
            return;
        }
        self.list_goes_on(tracks);
    }

    /// Alone, more of the list playing: at the end of the queue, after the rest of the
    /// list and whatever the listener queued, and not their own queue (as `queue_mine`
    /// made it, each batch went ahead of the rest of the one before, and a song queued
    /// after it behind the whole batch). The songs autoplay picked make way, as for
    /// anything the listener adds; a song of the list that smart shuffle had mixed in
    /// is the list's now, and comes round again under Repeat.
    fn list_goes_on(&self, tracks: Vec<Track>) {
        let mut s = self.state.locked();
        s.drop_auto();
        for t in &tracks {
            s.once.remove(&t.uri);
            s.unsuggest(&t.uri);
        }
        let start = s.append(tracks);
        drop(s);
        if start {
            self.load_chosen();
        } else {
            self.next_changed();
        }
    }

    /// Queued by the listener (Add to queue), not the list going on: each played
    /// once, not each time Repeat goes round.
    fn queue_all_mine(&self, tracks: Vec<Track>) {
        let mut s = self.state.locked();
        s.drop_auto();
        let mut start = false;
        for t in tracks {
            s.once.insert(t.uri.clone());
            start |= s.queue_mine(t);
        }
        drop(s);
        if start {
            self.load_chosen();
        } else {
            self.next_changed();
        }
    }

    /// Inserts right after the current track, or appends to the end.
    pub fn enqueue(&self, track: Track, next: bool) {
        let track = Track { from: None, ..track };
        if crate::along::ask(crate::along::Ask::Queue(vec![track.clone()], next)) {
            return;
        }
        let mut s = self.state.locked();
        s.drop_auto();
        // Play next goes before the listener's own queue; Add to queue after it, and
        // either way ahead of the rest of the playlist or page that was started.
        // (Played once: Repeat doesn't bring it round again.)
        s.once.insert(track.uri.clone());
        let start = if next {
            // (Their own too: what's added after it goes after it.)
            let uri = track.uri.clone();
            let start = s.insert_next(track);
            s.mine.insert(uri);
            start
        } else {
            s.queue_mine(track)
        };
        drop(s);
        if start {
            self.load_chosen();
        } else {
            self.next_changed();
        }
    }

    pub fn toggle(&self) {
        if crate::along::ask(crate::along::Ask::Toggle) {
            return;
        }
        let s = self.state.locked();
        if s.index.is_none() {
            return;
        }
        // Played to its end, or couldn't be played (nothing is loaded then to play on
        // from): started again, as a play of it would.
        // (Not one that failed a second time: the queue is moving on from it after a
        // beat, and a press of Play or Space in that beat doesn't bring it back.)
        if s.ended || s.can_retry() {
            self.load_chosen();
        } else if s.failed {
        } else {
            if !s.playing {
                crate::companion_audio::pressed();
            }
            let _ = self.tx.send(if s.playing { Cmd::Pause } else { Cmd::Play });
        }
    }

    /// Tries the seam `key` of a playlist's mix out: the end of `from` handing over to
    /// `to` as `edge` says, a moment of each, on speakers of their own. The song playing
    /// pauses for it; the queue, what was played and what was skipped are as they were.
    /// Said as it goes by `preview_state`; stopped by `stop_preview`, or by anything
    /// played (see `Engine::preview_stop`).
    pub fn preview_transition(&self, key: &str, from: &Track, to: &Track, edge: &crate::transitions::TransitionEdge) {
        set_preview(PreviewStage::Loading, key, None);
        let ask = PreviewAsk { key: key.to_owned(), from: from.clone(), to: to.clone(), edge: edge.clone() };
        let _ = self.tx.send(Cmd::Preview(Box::new(ask)));
    }

    /// Stops the seam being tried out (see `preview_transition`).
    pub fn stop_preview(&self) {
        let _ = self.tx.send(Cmd::PreviewStop);
    }

    pub fn next(&self) {
        if crate::along::ask(crate::along::Ask::Next) {
            return;
        }
        let mut s = self.state.locked();
        if s.advance(false) {
            drop(s);
            self.load_chosen();
        } else if s.bridging() {
            // (Nothing of the queue's plays: on to another song of this PC's.)
            drop(s);
            let _ = self.tx.send(Cmd::BridgeNext);
        }
    }

    /// On from the song playing, which the listener just turned down: on this player
    /// only, never asked of a listening party as Next is, and not taken as a skip of
    /// it (being turned down already says so). Following someone's party, the song
    /// plays on in step with it: moving on alone would leave the party.
    pub fn pass_over(&self) {
        if crate::along::following().is_some() {
            return;
        }
        if self.state.locked().advance_past_turned_down() {
            self.load_chosen();
        }
    }

    /// Restarts the track, or goes to the previous one when near the start.
    pub fn prev(&self) {
        if crate::along::ask(crate::along::Ask::Prev) {
            return;
        }
        let mut s = self.state.locked();
        if s.index.is_none() {
            return;
        }
        if s.position_ms() > 3000 {
            drop(s);
            self.seek(0);
            return;
        }
        s.back();
        drop(s);
        self.load_chosen();
    }

    /// Lets the keyboard's (or headset's) media keys, and the shortcuts that work
    /// anywhere (`keys::GLOBAL`), drive this player whichever window is in front.
    /// `woke` is called after each key so the screen updates. One thread holds the
    /// keys for the whole run and drives whichever player is the latest, so a new
    /// player (signing in) takes them over instead of leaving them with the old one.
    /// (macOS, Linux: the media keys come through the system's media panel alone, see
    /// `panel`; the shortcuts that work anywhere are held in `hotkeys`.)
    pub fn media_keys(&self, woke: impl Fn() + Send + 'static) {
        // The media panel drives this player too, so it is kept even in a test run,
        // which only must not take the keys from the desktop.
        *HOTKEY_PLAYER.locked() = Some((self.clone(), Box::new(woke)));
        #[cfg(windows)]
        {
            if crate::offscreen() {
                return;
            }
            static STARTED: std::sync::Once = std::sync::Once::new();
            STARTED.call_once(|| {
                crate::pool::spawn(hotkeys);
            });
        }
        #[cfg(not(windows))]
        if !crate::offscreen() {
            crate::hotkeys::start();
        }
    }

    pub fn rematch(&self, track: Track, want: Option<String>) {
        let _ = self.tx.send(Cmd::Rematch(track, want));
    }

    /// Carries the song `uri` on with the sound that now goes with its music video: its
    /// own (`to_video`), or the record's again (see `video::voice`), heard without a
    /// break. `at_ms`, on the clock of the sound it switches to, is where it starts
    /// again from when that can't be done (back to a song Spotify plays, say).
    pub fn revoice(&self, uri: &str, to_video: bool, at_ms: u32) {
        let _ = self.tx.send(Cmd::Revoice(uri.to_owned(), to_video, at_ms, true));
    }

    /// The song `uri` keeps the sound it plays now: a switch asked by `revoice` and not
    /// made yet isn't.
    pub fn revoice_cancel(&self, uri: &str) {
        let _ = self.tx.send(Cmd::RevoiceCancel(uri.to_owned()));
    }

    /// Gets the songs to come ready again, as when a song starts (see `Engine::ahead`):
    /// listening along, the party's queue changed while the song plays.
    pub fn fetch_ahead(&self) {
        let _ = self.tx.send(Cmd::Ahead);
    }

    /// Listening along: the blend into the room's next song its host named, to make with
    /// it here, if this player can (see `Engine::party_mix`); `None`: none now.
    pub fn party_mix(&self, go: Option<crate::along::PartyMixGo>) {
        let _ = self.tx.send(Cmd::PartyMix(go.map(Box::new)));
    }

    /// Carries on a listening party this noobify now hosts: the song playing (the
    /// party's `song`) plays on, and the party's queue comes after it, in its order, in
    /// place of anything else.
    pub fn carry_on(&self, song: Option<&str>, tracks: Vec<Track>) {
        let mut s = self.state.locked();
        let Some(cur) = s.current().filter(|t| song.is_none_or(|uri| t.uri == uri)).cloned() else {
            drop(s);
            // (Not the party's song: the party's queue plays from its first.)
            if !tracks.is_empty() {
                self.play_tracks(tracks, 0);
            }
            return;
        };
        s.carry_on(cur, tracks);
        drop(s);
        self.next_changed();
    }

    pub fn seek(&self, ms: u32) {
        self.seek_in(self.load_number(), ms);
    }

    /// Starts the song held at its start for a listening party (see `along::hold_start`),
    /// when the party starts it.
    pub fn play_held(&self) {
        let _ = self.tx.send(Cmd::Play);
    }

    /// Starts the queue's current song, as the listener asked (a click, a skip, a song
    /// put on): one not here yet may have a real go at YouTube while it limits noobify
    /// (see `youtube::play`), which a song coming next by itself never has.
    /// For a test (`stop` in e2e-in.txt, see src/e2e.rs): nothing chosen any more, as
    /// before anything was played, and what played let go (`Engine::load` drops the
    /// playback when there is no song to start).
    /// The session gone invalid, as for the e2e stress test: connected again.
    #[cfg(feature = "e2e")]
    pub fn e2e_reconnect(&self) {
        let _ = self.tx.send(Cmd::Connect);
    }

    #[cfg(feature = "e2e")]
    pub fn e2e_stop(&self) {
        {
            let mut s = self.state.locked();
            s.queue.clear();
            s.order.clear();
            s.at = 0;
            s.index = None;
            s.mine.clear();
            s.voice = None;
            s.audio_len = None;
            s.fresh_run();
            (s.playing, s.loading, s.ended, s.failed, s.slow, s.error) = (false, false, false, false, None, None);
            s.set_pos(0);
        }
        self.load_chosen();
    }

    pub(crate) fn load_chosen(&self) {
        crate::companion_audio::pressed();
        let n = self.loads.fetch_add(1, Ordering::SeqCst) + 1;
        self.chosen.store(n, Ordering::SeqCst);
        let _ = self.tx.send(Cmd::LoadCurrent(n));
    }

    /// Which start of a song this is (see `Cmd::LoadCurrent`). A jump is made in the
    /// song it was meant for: one dragged to on the seek bar while the song changed
    /// would otherwise land at that point of the next song.
    pub fn load_number(&self) -> u64 {
        self.loads.load(Ordering::SeqCst)
    }

    /// A jump to `ms` in the song started by load `n` (`load_number` when it was
    /// picked); none once another song has been asked for since.
    pub fn seek_in(&self, n: u64, ms: u32) {
        if n != self.load_number() || crate::along::ask(crate::along::Ask::Seek(ms)) {
            return;
        }
        self.state.locked().set_pos(ms);
        let _ = self.tx.send(Cmd::Seek(n, ms));
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    pub fn set_volume(&self, v: f32) {
        self.volume.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    /// Songs similar to `uri` (a track, artist or album). Blocks: call from a worker thread.
    /// A playlist's songs by way of the playback session. The Web API refuses this app
    /// the contents of playlists the user does not own; this does not. Blocks.
    /// All the songs of a playlist, read beside the player (a long one takes a while
    /// the first time, and must not hold up play and skip meanwhile).
    pub fn playlist(&self, id: &str) -> Result<Vec<Track>, String> {
        let id = id.to_owned();
        self.through(|session| async move {
            let listing = crate::lists::listing(&session, &id).await?.0;
            Ok(crate::shelf::songs(&session, &listing.uris).await)
        })?
    }

    /// Reads something through the playback session without holding the player up:
    /// `ask` runs beside it. Blocks: call from a worker thread.
    pub fn through<T, F: Future<Output = T>>(&self, ask: impl FnOnce(Session) -> F) -> Result<T, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        let within = std::time::Duration::from_secs(30);
        self.tx.send(Cmd::Session(Instant::now() + within, tx)).map_err(|e| e.to_string())?;
        let (session, runtime) = rx.recv_timeout(within).map_err(|_| "Spotify did not answer".to_owned())??;
        // However it goes, it ends: a request that never answers would otherwise leave
        // a page loading for good.
        runtime.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(120), ask(session)).await }).map_err(|_| "Spotify took too long to answer. Try again in a moment.".to_owned())
    }

    /// An artist: picture, most played songs, and which releases there are.
    pub fn artist(&self, id: &str) -> Result<Artist, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Artist(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(META_WITHIN).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The artists listened to alongside this one (`named` is `Artist::related`).
    pub fn similar(&self, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Similar(id.to_owned(), named, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(META_WITHIN).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The releases with these ids, in that order, each with its year and kind.
    pub fn albums(&self, ids: &[String]) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Albums(ids.to_vec(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(META_WITHIN).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn album(&self, id: &str) -> Result<Album, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Album(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(META_WITHIN).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// An artist's albums and singles, newest first, through the playback session.
    pub fn releases(&self, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Releases(id.to_owned(), most, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(META_WITHIN).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn radio(&self, uri: &str) -> Result<Vec<Track>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Radio(uri.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(25)).map_err(|_| "Spotify radio did not answer".to_owned())?
    }
}

/// How long the player's callers wait for a page read through Spotify's session (an
/// artist, an album, a station): as long as each waits for its answer.
const META_WITHIN: std::time::Duration = std::time::Duration::from_secs(30);

struct Engine {
    tx: CmdTx,
    /// How many times the current song was asked for (see `Cmd::LoadCurrent`).
    loads: Arc<AtomicU64>,
    chosen: Arc<AtomicU64>,
    volume: Arc<AtomicU32>,
    /// The YouTube video playing now, with its number.
    yt: Option<(u64, youtube::Playback)>,
    yt_count: u64,
    api: Option<Api>,
    state: Arc<Mutex<State>>,
    /// No Spotify account (or the demo): Spotify is never contacted.
    no_spotify: bool,
    notify: Notify,
    session: Option<Session>,
    /// The load a file of this PC's, gone from where it was, was searched for (see
    /// `load`): once a load.
    sought: Option<u64>,
    /// Whether the listener started the song of the load now on themselves (see
    /// `PlayerHandle::load_chosen`), rather than it coming up by itself.
    listener: bool,
    /// The song (by uri) the listener started that failed once, with no song played
    /// since: failing again, it is moved on from (see `song_failed`). Written there, and
    /// cleared by a song playing.
    struck: Option<(String, u64)>,
    /// The breaker's one trial this player's song is (see `resilience`), the load it
    /// is, and the trial's token: told of as the song plays or fails, given back when
    /// another load takes its place or the player goes, always with that token.
    /// Written by `load_at`, `playing_event`, `song_failed` and `drop`.
    trial: Option<(crate::resilience::Provider, u64, u64)>,
    /// A breaker's trial out behind a song of this PC's (see `trial_ahead`). Written
    /// there, by `trial_done`, `begin` (a song picked by hand) and `drop`.
    ahead_trial: Option<TrialAhead>,
    /// The service the song of this load is asked of, when it is not here already.
    asking: Option<crate::resilience::Provider>,
    /// Whose doing the failure about to be said was (see `youtube::Event::Fault`).
    fault: Option<crate::resilience::Failure>,
    /// The load whose song was told to the breakers as played: once a load, not with
    /// every pause and jump in it.
    counted: Option<u64>,
    /// What is said of the song just passed over, with the load of the song after it,
    /// which shows it (see `song_failed`).
    notice: Option<(u64, String)>,
    /// The wait for a song that hasn't started yet (see `Cmd::Overdue`), by its number.
    waiting: Option<u64>,
    /// How many such waits were begun (see `expect_start`).
    waits: u64,
    /// Spotify found unreachable: nothing waits on it again for a while (see
    /// `connect_session_for_song`).
    spotify_down: SpotifyDown,
    /// The song's other sound, getting ready to take over from the one playing (see
    /// `stage`).
    staged: Option<Staged>,
    /// The song fading out under the one after it (see `crossfade_check`), with its
    /// number: nothing it says moves the queue on (`youtube_event`).
    fading_yt: Option<(u64, youtube::Playback)>,
    /// The next song, got ready to blend in as the one playing ends.
    crossfade_staged: Option<CrossfadeStaged>,
    /// The look-ahead for a blend now on (see `crossfade_plan`): a check of an older
    /// one is let go.
    xf_gen: u64,
    /// The load that starts the song blending in, and how it blends (see `load_at`).
    crossfade_go: Option<(u64, crate::output::TransitionSpec)>,
    /// The next song couldn't be got ready to blend in (its file damaged, empty or cut
    /// short): the song, where it plays from and where it was to start. It isn't got
    /// ready again for that (see `stage_failed`) while the song playing plays.
    crossfade_failed: Option<(String, String, u32)>,
    /// Where the listener last jumped to in the song playing (none since it started):
    /// see `outro`.
    jumped_to: Option<u32>,
    /// The load that started the song now playing elsewhere (`yt`), and the song: what
    /// it says (its end), and a blend out of it, move the queue on only while the queue
    /// is still where that load left it (see `moved_on`).
    started: Option<(u64, String)>,
    /// The song playing came in by a blend, and where in it it was once that was over
    /// (ms): its own hand-over never begins before it has played a while alone from
    /// there (see `after_entry`). None for a song started, or jumped in, as usual.
    entered: Option<(String, u32)>,
    /// Listening along: the blend with the room to be made here, not begun yet (see
    /// `party_mix`), and the number of the look at it now on (an older one is let go).
    party_arm: Option<crate::along::PartyMixGo>,
    party_gen: u64,
    /// Hosting a party: the room was told of this player's next blend (see
    /// `along::plan_mix`), to be told it is off.
    mix_planned: bool,
    /// A seam of a playlist's mix being tried out (see `preview_start`).
    preview: Option<PreviewRun>,
    /// How many seams were tried out: each has the next number. (Also counted on as
    /// one stops, so the lengths of one stopped while they were read start nothing.)
    previews: u64,
    /// The seam (by its key) whose songs' lengths are being read beside the player,
    /// to be tried out once they are (see `preview_ready`).
    preview_waiting: Option<String>,
    /// The connecting under way, if any (see `begin_connect`): its number, and where
    /// what came of it is said.
    connecting: Option<(u64, tokio::sync::watch::Receiver<Option<Result<Session, String>>>)>,
    /// How many connectings were begun.
    connects: u64,
    /// What waits for the session being connected (reads through it: see `with_session`).
    session_waiters: Vec<Box<dyn FnOnce(Result<Session, String>) + Send>>,
    /// What the song of this load is being waited on from: YouTube's (or another)
    /// source, or `None` for Spotify's own stream (said by `Cmd::Overdue`).
    waited_on: Option<(u64, Option<youtube::Source>)>,
}

/// The next song, getting ready to blend in from its start as the one playing ends
/// (see `Engine::crossfade_check`).
struct CrossfadeStaged {
    number: u64,
    playback: youtube::Playback,
    uri: String,
    /// Where it plays from (`youtube::key_of`): the song taken over only from there.
    key: String,
    /// Where in it it starts (ms; a playlist's mix may start it in: see `transitions`).
    at: u32,
    /// Its first sound is read: it can blend in at once.
    ready: bool,
}

/// A song's other sound (its music video's own, or the record's again), getting ready
/// to take over from the one playing without a break (see `Engine::stage`).
struct Staged {
    number: u64,
    playback: youtube::Playback,
    source: youtube::Source,
    uri: String,
    /// The video whose sound it is, and its length: what `State::voice` becomes as it
    /// takes over. `None`: the record's.
    voice: Option<(String, u32)>,
    /// Whether the sound it takes over from is the video's own (`State::voice`): its
    /// clock is then the video's, else the record's (see `live_on`).
    from_video: bool,
    picture: crate::video::Picture,
    choice: crate::video::Choice,
    /// Where it is staged, on its own clock.
    at: u32,
    /// How many times it has been staged again, too late for where the other had got to.
    tries: u32,
    /// Where the song was, on this sound's clock, when it was last found not there yet
    /// (see `due`).
    seen: Option<u32>,
}

impl Staged {
    fn live(&self, s: &State) -> u32 {
        live_on(self.from_video, self.voice.is_some(), &self.picture, self.choice, s.position_ms())
    }

    fn lead(&self) -> u32 {
        lead_for(&self.source, self.tries)
    }

    /// Whether it is made only while the video is watched: to the video's own sound
    /// (see `take_over`).
    fn focus_gated(&self) -> bool {
        self.voice.is_some()
    }
}

/// Where the song playing now (`pos`, on the clock of the sound playing: the video's
/// when `from_video`, else the record's) is on the clock of the sound taking over: the
/// video's (`to_video`) or the record's (see `video::video_clock`). From one record's
/// sound to another's (Spotify's stream to the copy its video was lined up with) the
/// clock is the same: `pos` as it is.
fn live_on(from_video: bool, to_video: bool, picture: &crate::video::Picture, choice: crate::video::Choice, pos: u32) -> u32 {
    match (from_video, to_video) {
        (false, true) => crate::video::video_clock(picture, choice, pos),
        (true, false) => crate::video::song_clock(picture, choice, pos),
        _ => pos,
    }
}

/// How far ahead of where the song is a sound is staged (`tries` times staged again
/// already): time for its decoder to start and, not here yet, for its first part to
/// arrive; more each time that wasn't enough.
fn lead_for(source: &youtube::Source, tries: u32) -> u32 {
    let base = if youtube::is_here(source) { 700 } else { 2_500 };
    base * (tries + 1)
}

/// How many times a sound is staged again before it is started the plain way.
const STAGE_TRIES: u32 = 3;

/// What the sound staged does when it is due (see `Engine::revoice_due`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Due {
    TakeOver,
    /// Not there yet: due again in this many ms.
    Wait(u32),
    /// Staged again where the song is now.
    Restage,
    /// Started again the plain way with it.
    Restart,
}

/// When the sound staged at `at` takes over, the song now at `live` on its clock (and
/// at `seen` when it was last found not there yet). A song whose place on that clock
/// stood still meanwhile (in a video's intro or scene, or a part of the record the
/// video cut, where the other clock holds at one place) is taken over at once: it
/// would never get there.
fn due(live: u32, seen: Option<u32>, at: u32, playing: bool, tries: u32) -> Due {
    if playing && live > at + 60 && tries >= STAGE_TRIES {
        Due::Restart
    } else if !playing || live > at + 60 {
        Due::Restage
    } else if live + 20 < at && seen != Some(live) {
        Due::Wait(at - live)
    } else {
        Due::TakeOver
    }
}

/// Whether a song `len_ms` long is near enough its end, `pos_ms` in, for the next one
/// to be fetched without fail: time for a slow line to bring its start.
fn nearly_over(pos_ms: u32, len_ms: u32) -> bool {
    len_ms > 0 && len_ms.saturating_sub(pos_ms) <= 45_000
}

impl Engine {
    /// One command at a time: the listener's lane first, always (see `CmdTx`), then
    /// reads through the session.
    async fn run(mut self, mut lanes: Lanes) {
        loop {
            tokio::select! {
                biased;
                sent = lanes.fg.recv() => match sent {
                    Some(sent) => {
                        lanes.signal.pending.fetch_sub(1, Ordering::SeqCst);
                        #[cfg(any(test, feature = "e2e"))]
                        note_dispatch(&sent);
                        // (With `--trace`: what the listener asked for should never wait.)
                        if sent.at.elapsed() > std::time::Duration::from_secs(1) {
                            crate::trace(&format!("player: a command of the listener's waited {} ms to be taken up", sent.at.elapsed().as_millis()));
                        }
                        self.command(sent.cmd).await;
                    }
                    None => break,
                },
                sent = lanes.bg.recv() => match sent {
                    Some(sent) => self.command(sent.cmd).await,
                    None => break,
                },
            }
            (self.notify)();
        }
    }

    fn fail(&mut self, msg: String) {
        let mut s = self.state.locked();
        s.error = Some(msg);
        s.slow = None;
        s.loading = false;
        s.playing = false;
        s.failed = true;
    }

    /// `connect_session`, for the station autoplay asks for after a song: found unreachable, Spotify is left alone for `SPOTIFY_BACKOFF`,
    /// saying again what it said, so the songs in a row don't each wait out its silence
    /// in turn.
    async fn connect_session_for_song(&mut self) -> Result<Session, String> {
        if let Some(why) = self.spotify_down.holds(Instant::now()) {
            return Err(why.to_owned());
        }
        self.connect_session().await
    }

    /// The live session, if there is one: all that reading through it needs.
    fn session_alive(&self) -> Option<Session> {
        self.session.clone().filter(|s| !s.is_invalid())
    }

    /// Why Spotify isn't connected to at all now (no account, offline), if so.
    fn not_tried(&self) -> Option<String> {
        // (A test's own Spotify, connected to without any network: see `CONNECT_HANGS`.)
        #[cfg(any(test, feature = "e2e"))]
        if CONNECT_HANGS.lock().unwrap_or_else(|e| e.into_inner()).is_some() {
            return None;
        }
        if self.no_spotify {
            return Some("Spotify is not connected".into());
        }
        // Offline, Spotify isn't tried (nor waited on): it is connected again once back.
        if !crate::net::allows("spotify.com") {
            return Some(crate::net::OFFLINE.into());
        }
        None
    }

    /// Makes sure there is a live session, reconnecting if the old one dropped.
    /// Connecting runs beside the loop (see `begin_connect`), and is waited for here only
    /// until the listener asks for something else: then `CONNECT_LET_GO`.
    async fn connect_session(&mut self) -> Result<Session, String> {
        if let Some(session) = self.session_alive() {
            return Ok(session);
        }
        if let Some(why) = self.not_tried() {
            return Err(why);
        }
        let mut told = self.begin_connect();
        let number = self.connects;
        let signal = self.tx.signal.clone();
        let got = loop {
            if let Some(got) = told.borrow().clone() {
                break got;
            }
            let notified = signal.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if signal.pending.load(Ordering::SeqCst) > 0 {
                return Err(CONNECT_LET_GO.to_owned());
            }
            tokio::select! {
                biased;
                changed = told.changed() => if changed.is_err() {
                    break Err("Spotify did not answer".to_owned());
                },
                () = &mut notified => {}
            }
        };
        match self.connected(number, got) {
            Some(connected) => connected,
            None => self.session_alive().ok_or_else(|| "Not connected to Spotify".to_owned()),
        }
    }

    /// Begins connecting to Spotify beside the loop, unless it already is: one connecting
    /// at a time, whoever asks, and what comes of it is said to all (`Cmd::Connected`, and
    /// the receiver given).
    fn begin_connect(&mut self) -> tokio::sync::watch::Receiver<Option<Result<Session, String>>> {
        if let Some((_, told)) = &self.connecting {
            return told.clone();
        }
        self.connects += 1;
        let number = self.connects;
        let (tell, told) = tokio::sync::watch::channel(None);
        self.connecting = Some((number, told.clone()));
        let (api, tx) = (self.api.clone(), self.tx.clone());
        tokio::spawn(async move {
            let got = open_session(api).await;
            let _ = tell.send(Some(got.clone()));
            let _ = tx.send(Cmd::Connected(number, got));
        });
        told
    }

    /// The connecting of this number is over: its session taken up (or why not noted, so
    /// nothing waits on Spotify again for a while), and what waited on it answered.
    /// `None` if this was said already.
    fn connected(&mut self, number: u64, got: Result<Session, String>) -> Option<Result<Session, String>> {
        if self.connecting.as_ref().map(|(n, _)| *n) != Some(number) {
            return None;
        }
        self.connecting = None;
        match &got {
            Ok(session) => {
                self.session = Some(session.clone());
                self.spotify_down.clear();
            }
            Err(why) => {
                self.spotify_down.failed(Instant::now(), why.clone());
                crate::trace(&format!("player: Spotify couldn't be connected to ({why}); nothing waits on it again for {} s", self.spotify_down.wait().as_secs()));
            }
        }
        for waiter in std::mem::take(&mut self.session_waiters) {
            waiter(got.clone());
        }
        Some(got)
    }

    /// Gives `then` the live session: at once if there is one, or once connected (one
    /// connecting for all who wait: see `begin_connect`), never holding up the loop.
    /// While Spotify was found unreachable a moment ago (see `SpotifyDown`), it is told
    /// so at once rather than trying again for each read.
    fn with_session(&mut self, then: Box<dyn FnOnce(Result<Session, String>) + Send>) {
        if let Some(session) = self.session_alive() {
            return then(Ok(session));
        }
        if let Some(why) = self.not_tried() {
            return then(Err(why));
        }
        if let Some(why) = self.spotify_down.holds(Instant::now()) {
            return then(Err(why.to_owned()));
        }
        self.session_waiters.push(then);
        self.begin_connect();
    }

    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            // This PC is back online (see `back_online`): what Spotify failed at before
            // says nothing of it now, so its back-off begins anew, and whatever reads
            // through the session next opens it.
            Cmd::Connect => self.spotify_down.clear(),
            Cmd::Connected(number, got) => {
                if let Some(Err(e)) = self.connected(number, got) {
                    log::warn!("connecting to spotify: {e}");
                }
            }
            Cmd::LoadCurrent(n) => {
                if n != self.loads.load(Ordering::SeqCst) {
                    return; // a newer ask is on its way, for the song landed on
                }
                // (A song started stops a seam being tried out.)
                self.preview_stop(None);
                self.load().await;
                self.top_up().await;
            }
            Cmd::Picks(ask) => self.ask_picks(ask).await,
            Cmd::Ahead => {
                let track = self.state.locked().current().cloned();
                if let Some(track) = track.filter(|_| self.yt.is_some()) {
                    self.ahead(&track);
                }
            }
            Cmd::Rematch(track, want) => {
                let current = self.state.locked().current().is_some_and(|t| t.uri == track.uri);
                // A whole song here plays on while the version chosen comes in beside it
                // (see `youtube::use_version`). One still coming is stopped: the chosen
                // one comes in its place.
                let plays_on = youtube::whole_here(&track);
                if current && !plays_on {
                    self.yt = None;
                    self.state.locked().loading = true;
                }
                let number = self.state.locked().version_asked(&track.uri, plays_on);
                // (Its turn is taken here, in the order chosen: the work may begin in another.)
                let pick = youtube::pick_version(&track);
                let (tx, loads, chosen, state, notify) = (self.tx.clone(), self.loads.clone(), self.chosen.clone(), self.state.clone(), self.notify.clone());
                crate::pool::spawn(move || {
                    let used = youtube::use_version(&track, want, pick);
                    let (last, still) = {
                        let mut state = state.locked();
                        (state.version_came(&track.uri, number, used), state.current().is_some_and(|t| t.uri == track.uri))
                    };
                    // Started again to be heard as chosen, if it is still the song on (never
                    // the one skipped to since) and no other version was chosen for it: the
                    // version that came takes the old one's place as it starts.
                    let heard = if plays_on { youtube::swap_waits(&track) } else { current };
                    if last && still && heard {
                        // (The version the listener picked by hand: theirs, so one that
                        // can't be played says why and is never passed over.)
                        load_again(&tx, &loads, &chosen, true);
                    }
                    notify();
                });
            }
            Cmd::Revoice(uri, to_video, at, seamless) => {
                let Some(track) = self.state.locked().current().filter(|t| t.uri == uri).cloned() else { return };
                // (To the video's sound only while it is watched: see `take_over`.)
                if to_video && !crate::video::is_voicing() {
                    crate::trace("audio: the switch to the video's sound let go: it isn't being watched");
                    self.state.locked().revoices += 1;
                    return;
                }
                // Back to the record's sound only from the video's: the record's plays already.
                let voiced = self.state.locked().voiced().is_some();
                if !to_video && !voiced {
                    crate::trace("audio: the switch to the record's sound let go: it plays already");
                    self.state.locked().revoices += 1;
                    return;
                }
                if seamless && self.stage(&track, to_video) {
                    return;
                }
                // Started again with the other sound, from where the song is.
                self.load_at(at).await;
                if let Some((_, yt)) = &self.yt {
                    yt.seek(at);
                    self.state.locked().set_pos(at);
                }
            }
            Cmd::RevoiceGo(number) => self.revoice_due(number),
            Cmd::Crossfade(look) => self.crossfade_check(look),
            Cmd::CrossfadeChanged | Cmd::MixChanged => {
                // (The queue may have changed: a trial fetched for a song cleared or
                // taken out of it is cancelled now, see `trial_beat`.)
                self.trial_beat(0);
                self.blend_off();
                self.crossfade_changed()
            }
            Cmd::PartyMix(go) => self.party_mix(go.map(|g| *g)),
            Cmd::PartyMixStep(look) => self.party_step(look),
            Cmd::Preview(ask) => self.preview_start(*ask),
            Cmd::PreviewStop => self.preview_stop(None),
            Cmd::PreviewReady(number, ready) => self.preview_ready(number, *ready),
            Cmd::PreviewYt(number, second, ev) => self.preview_event(number, second, ev),
            Cmd::PreviewStep(number, step) => self.preview_step(number, step),
            Cmd::RevoiceCancel(uri) => {
                if self.staged.as_ref().is_some_and(|st| st.uri == uri) {
                    crate::trace("audio: the switch of sound was taken back before it was made");
                    self.staged = None;
                }
            }
            // (The asker gave up already: nothing is connected for it.)
            Cmd::Session(within, _) if Instant::now() >= within => {}
            Cmd::Session(within, reply) => self.with_session(Box::new(move |session| {
                if Instant::now() < within {
                    let _ = reply.send(session.map(|s| (s, tokio::runtime::Handle::current())));
                }
            })),
            // Spotify's pages are read beside the loop (see `aside`): one slow to answer
            // never holds up Play, Pause, a seek or the end of a song.
            Cmd::Artist(id, reply) => self.aside(reply, move |s| async move { Self::artist(s, &id).await }),
            Cmd::Similar(id, named, reply) => self.aside(reply, move |s| async move { Self::similar(s, &id, named).await }),
            Cmd::Albums(ids, reply) => self.aside(reply, move |s| async move { Self::albums(s, &ids, false).await }),
            Cmd::Album(id, reply) => self.aside(reply, move |s| async move { Self::album(s, &id).await }),
            Cmd::Releases(id, most, reply) => self.aside(reply, move |s| async move { Self::releases(s, &id, most).await }),
            Cmd::Radio(uri, reply) => self.aside(reply, move |s| async move { Self::radio(&s, &uri).await }),
            Cmd::Yt(number, ev) => self.youtube_event(number, ev),
            Cmd::Overdue(wait, n, _) if self.waiting != Some(wait) || n != self.loads.load(Ordering::SeqCst) => {}
            Cmd::Overdue(_, _, last) => {
                // (A song that failed meanwhile has said why already.)
                let track = {
                    let s = self.state.locked();
                    s.current().filter(|_| s.loading && !s.failed).cloned()
                };
                let Some(track) = track else { return };
                // Said of what the song is actually being waited on from (see `waited_on`).
                let n = self.loads.load(Ordering::SeqCst);
                let source = match self.waited_on.clone() {
                    Some((of, source)) if of == n => source,
                    _ => self.youtube_source(&track),
                };
                let why = match source {
                    Some(source) => youtube::why_slow(&source),
                    None => "This song is slow to start".to_owned(),
                };
                if !last {
                    self.state.locked().slow = Some(why);
                } else {
                    // Stopped for good (a download still trying is let go of), so the
                    // song can be played again afresh, or another version picked.
                    crate::trace(&format!("player: gave up on {} after {} s: {why}", track.uri, LIMIT.as_secs()));
                    // (Nothing came in all that time: the service's doing, for now.)
                    self.fault = self.asking.map(|p| crate::resilience::Failure::of(p, crate::resilience::Fault::Passing));
                    self.song_failed(format!("{why}, so noobify stopped waiting. Play it again, or right-click it for Wrong version?"));
                }
                (self.notify)();
            }
            Cmd::MoveOn(n) => self.move_on(n),
            Cmd::TrialAhead(n) => {
                if n == self.loads.load(Ordering::SeqCst) {
                    self.trial_ahead();
                }
            }
            Cmd::TrialDone(token, came) => self.trial_done(token, came),
            Cmd::EndBridge(guest) => self.end_bridge(guest),
            Cmd::TrialBeat(token) => self.trial_beat(token),
            Cmd::BridgeNext => self.bridge_next(),
            // Meant for a song since replaced (or started over).
            Cmd::Seek(n, _) if n != self.loads.load(Ordering::SeqCst) => {}
            Cmd::Play | Cmd::Pause | Cmd::Seek(..) => {
                // Played on or jumped in, the song playing is heard again: a seam being
                // tried out stops (a pause leaves it, the song playing paused for it).
                if !matches!(cmd, Cmd::Pause) {
                    self.preview_stop(None);
                }
                // Paused, the room is no longer told of the blend planned (its moment
                // passes while nothing plays), nor is it looked at again: played on, it is
                // planned from where the song is then (see `crossfade_plan`). A blend
                // begun, and the next song got ready, are kept, paused with the song.
                if matches!(cmd, Cmd::Pause) {
                    self.unplan_mix();
                    self.xf_gen += 1;
                }
                // A jump lets go of the song fading out and of the one got ready to
                // blend in: the look-ahead begins again from where it lands.
                if let Cmd::Seek(_, ms) = &cmd {
                    // (But for a blend with the room, armed and not begun: it is due by
                    // the room's clock, wherever this song is put, and this jump is as
                    // likely the room's own, placing the song here: see
                    // `along::carry_out`. Kept, with the song got ready for it, and
                    // looked at afresh; nothing else tells the player of it again.)
                    let room = self.party_arm.take().filter(|_| crate::along::listening_along());
                    let ready = room.as_ref().and_then(|_| self.crossfade_staged.take());
                    self.crossfade_cancel();
                    self.jumped_to = Some(*ms);
                    if room.is_some() {
                        (self.party_arm, self.crossfade_staged) = (room, ready);
                        self.party_step(self.party_gen);
                    }
                }
                // The song fading out under the next is paused and played on with it:
                // still the one heard while the next hasn't taken the speakers over yet
                // (paused alone once it has, it is held as it is, and gone on with).
                if let Some((_, fading)) = &self.fading_yt {
                    fading.pause(matches!(cmd, Cmd::Pause));
                }
                // (Nothing else loaded, the song failed, or its other version on its way, or
                // the blend begun and the next song not started yet: the song fading out is
                // all there is to pause, and it was, above.)
                if let Some((_, yt)) = &self.yt {
                    match cmd {
                        Cmd::Seek(_, ms) => yt.seek(ms),
                        other => yt.pause(matches!(other, Cmd::Pause)),
                    }
                    return;
                }
                // The blend begun and the next song not started yet: the song fading
                // out is all there is to pause, and it was, above. The pause is kept
                // here too, so the next comes in paused even with that song over (its
                // end, or the speakers going) before the next takes over; played on
                // again meanwhile, playing.
                if self.crossfade_go.is_some() && !matches!(cmd, Cmd::Seek(..)) {
                    let mut s = self.state.locked();
                    s.accrue_heard();
                    s.playing = matches!(cmd, Cmd::Play);
                }
            }
        }
    }

    /// Puts the song's other sound on its way to take over from the one playing,
    /// staged a moment ahead of where the song is (see `youtube::play_staged`): the
    /// music video's own (`to_video`), or the record's from YouTube. Whether it could
    /// be: not for a picture not known here, a record that a stand-in plays for, or a
    /// video neither here nor reachable.
    fn stage(&mut self, track: &Track, to_video: bool) -> bool {
        let Some(picture) = crate::video::known_picture(track).filter(|p| !p.own) else { return false };
        let (source, voice) = if to_video {
            let source = youtube::Source::Video(picture.id.clone(), None);
            if !crate::net::up() && !youtube::is_here(&source) {
                return false;
            }
            (source, Some((picture.id.clone(), picture.len_ms)))
        } else {
            // (As `load_at` has it: a song whose own copy is here plays that, not its
            // stand-in.)
            if !youtube::is_banked(track) && crate::standin::ready(track).is_some() {
                return false;
            }
            let Some(source) = self.youtube_source(track) else { return false };
            (source, None)
        };
        self.yt_count += 1;
        let number = self.yt_count;
        let choice = crate::video::choice(track);
        let (from_video, pos) = {
            let s = self.state.locked();
            (s.voiced().is_some(), s.position_ms())
        };
        let at = live_on(from_video, to_video, &picture, choice, pos) + lead_for(&source, 0);
        let (tx, notify) = (self.tx.clone(), self.notify.clone());
        let playback = youtube::play_staged(source.clone(), at, self.volume.clone(), move |ev| {
            let _ = tx.send(Cmd::Yt(number, ev));
            notify();
        });
        crate::trace(&format!("audio: {} staged at {at} ms to take over", if to_video { "the music video's own sound" } else { "the record's sound" }));
        self.staged = Some(Staged { number, playback, source, uri: track.uri.clone(), voice, from_video, picture, choice, at, tries: 0, seen: None });
        true
    }

    /// What the sound staged to take over says (see `stage`): ready where it was staged,
    /// it takes over when the song gets there; staged too late for where the song has
    /// got to, it is staged again further on, and after `STAGE_TRIES` the song starts
    /// again the plain way with it. One that fails is let go: the sound playing plays on.
    fn staged_event(&mut self, ev: youtube::Event) {
        let Some(st) = self.staged.as_mut() else { return };
        match ev {
            youtube::Event::Paused(ready) => {
                st.at = ready;
                let (live, playing) = {
                    let s = self.state.locked();
                    (st.live(&s), s.playing && !s.loading)
                };
                if !playing {
                    // Paused: it takes over at once, held where the song stands.
                    if live.abs_diff(ready) > 40 {
                        st.playback.seek(live);
                    } else {
                        self.take_over();
                    }
                } else if ready > live + 20 && ready - live < 15_000 {
                    st.seen = Some(live);
                    let (tx, number, wait) = (self.tx.clone(), st.number, ready - live);
                    tokio::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(wait as u64)).await;
                        let _ = tx.send(Cmd::RevoiceGo(number));
                    });
                } else if st.tries < STAGE_TRIES {
                    st.tries += 1;
                    let at = live + st.lead();
                    crate::trace(&format!("audio: staged too late ({ready} ms, the song at {live}): again at {at}"));
                    st.seen = None;
                    st.playback.seek(at);
                } else {
                    let (uri, to_video) = (st.uri.clone(), st.voice.is_some());
                    crate::trace("audio: the other sound couldn't be staged in time: started again with it");
                    self.staged = None;
                    let _ = self.tx.send(Cmd::Revoice(uri, to_video, live, false));
                }
            }
            youtube::Event::Failed(e) => {
                crate::trace(&format!("audio: the other sound couldn't be had ({e}): the sound playing plays on"));
                self.staged = None;
            }
            youtube::Event::Ended | youtube::Event::Cut => self.staged = None,
            youtube::Event::Playing(_) | youtube::Event::Length(_) | youtube::Event::Fault(_) => {}
        }
    }

    /// The sound staged is due to take over (see `staged_event`): it does, if the song
    /// is where it was due to be; else it is put right for where the song is now.
    fn revoice_due(&mut self, number: u64) {
        let Some(st) = self.staged.as_mut().filter(|st| st.number == number) else { return };
        let (live, playing) = {
            let s = self.state.locked();
            (st.live(&s), s.playing && !s.loading)
        };
        let seen = st.seen.replace(live);
        match due(live, seen, st.at, playing, st.tries) {
            Due::Restart => {
                let (uri, to_video) = (st.uri.clone(), st.voice.is_some());
                crate::trace("audio: the other sound kept falling behind: started again with it");
                self.staged = None;
                let _ = self.tx.send(Cmd::Revoice(uri, to_video, live, false));
            }
            Due::Restage => {
                // Paused, or moved on past it (a seek, or the sound playing ran ahead):
                // staged again where it is now, and told ready again (see `staged_event`).
                if playing {
                    st.tries += 1;
                }
                st.seen = None;
                st.playback.seek(if playing { live + st.lead() } else { live });
            }
            Due::Wait(wait) => {
                // Not there yet (the sound held up a moment): a little longer.
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_millis(wait as u64)).await;
                    let _ = tx.send(Cmd::RevoiceGo(number));
                });
            }
            Due::TakeOver => self.take_over(),
        }
    }

    /// The sound staged takes over: the one playing stops (its speakers with it) and the
    /// staged one is heard from where it was staged, as the song's sound from now on.
    /// Only now does the song run by its clock (`State::voice`), so nothing that follows
    /// the song (its lyrics, its picture) sees it anywhere else meanwhile.
    fn take_over(&mut self) {
        let Some(st) = self.staged.take() else { return };
        if self.state.locked().current().is_none_or(|t| t.uri != st.uri) {
            return;
        }
        // Never to the video's sound while it isn't watched (the window lost the focus, or Now Playing was
        // left, since it was asked): the song plays on as it is.
        if st.focus_gated() && !crate::video::is_voicing() {
            crate::trace("audio: the switch of sound let go: the video isn't being watched");
            self.state.locked().revoices += 1;
            return;
        }
        // The sound playing stops first (its speakers with it), then the staged one is
        // let go: the two are never heard at once.
        self.crossfade_cancel();
        drop(self.yt.take());
        youtube::now_playing(&st.source);
        let mut s = self.state.locked();
        st.playback.crossfade_in(None, !s.playing);
        s.voice = st.voice.map(|(id, ms)| (st.uri.clone(), id, ms));
        // (Another sound, of its own length: read from it, or once it is.)
        s.audio_len = Some((st.uri.clone(), st.playback.length_ms())).filter(|(_, ms)| *ms > 0);
        s.set_pos(st.at);
        drop(s);
        self.yt = Some((st.number, st.playback));
        crate::trace(&format!("audio: switched sound at {} ms, without a break", st.at));
        (self.notify)();
    }

    /// Starts the current queue entry.
    async fn load(&mut self) {
        self.load_at(0).await;
    }

    /// Starts the current queue entry `start_ms` into it (moved there once started: see
    /// `Cmd::Revoice`).
    async fn load_at(&mut self, start_ms: u32) {
        started_now();
        self.yt = None;
        self.crossfade_failed = None;
        self.jumped_to = None;
        self.staged = None;
        let n = self.loads.load(Ordering::SeqCst);
        // Any other start than the blend begun for this load (a skip, a jump back, the
        // song ended as usual) lets go of the song fading out and of the next got ready.
        if !self.crossfade_go.is_some_and(|(of, _)| of == n) {
            self.crossfade_cancel();
        }
        self.xf_gen += 1;
        let Some(track) = self.state.locked().current().cloned() else { return };
        // (Started by the listener themselves: see `PlayerHandle::load_chosen`.)
        self.begin(n);
        // (What was said of the song before it, passed over: see `song_failed`.)
        let notice = self.notice.as_ref().filter(|(of, _)| *of == n).map(|(_, said)| said.clone());
        if notice.is_none() {
            self.notice = None;
        }
        {
            let mut s = self.state.locked();
            s.loading = true;
            s.ended = false;
            s.error = notice;
            s.failed = false;
            s.slow = None;
            s.set_pos(start_ms);
            // (A switch of sound asked before is no longer on its way.)
            s.revoices += 1;
        }
        // A song of someone's own file, in a listening party: the same song as found
        // here plays, in its place in the queue (see `along::look_for`), once looked for.
        let mut track = track;
        if crate::along::is_private(&track.uri) {
            match crate::along::found(&track) {
                None => {
                    let (tx, loads) = (self.tx.clone(), self.loads.clone());
                    crate::pool::spawn(move || {
                        crate::along::look_for(&track);
                        if loads.load(Ordering::SeqCst) == n {
                            let _ = tx.send(Cmd::LoadCurrent(n));
                        }
                    });
                    return;
                }
                Some(Some(here)) => {
                    let mut s = self.state.locked();
                    if let Some(i) = s.index.filter(|&i| s.queue.get(i).is_some_and(|t| t.uri == track.uri)) {
                        s.queue[i] = Track { from: track.from.clone(), ..here.clone() };
                    }
                    drop(s);
                    track = here;
                }
                Some(None) => {
                    // Listening along, the party plays on, unheard here till its next
                    // song; anywhere else, the next song plays.
                    if crate::along::following().is_none() && self.state.locked().advance(false) {
                        load_current(&self.tx, &self.loads);
                        return;
                    }
                    self.fail(format!(concat!("Can't play {}: no copy of it was found on ", crate::os::this_pc!(), " or online"), track.name));
                    return;
                }
            }
        }
        // However the song comes, it either starts, fails with why, or is given up on
        // at the limit, saying why: a song never just loads for ever.
        self.expect_start(n);
        // A file of this PC's that isn't where it was, nor where its id says: the search
        // of the folders around it (tens of thousands of files, on a drive that may be
        // slow or unplugged) is made off this thread, and the song started again with
        // what it found; found or not, once.
        if self.sought != Some(n) && crate::local::is_local(&track.uri) && crate::local::entry(&track.uri).is_some() && crate::local::quick(&track.uri).is_none() {
            self.sought = Some(n);
            let (tx, uri) = (self.tx.clone(), track.uri.clone());
            crate::pool::spawn(move || {
                let found = crate::local::path(&uri).is_some();
                crate::trace(&format!("player: {uri} isn't where it was; searched for, {}", if found { "found" } else { "not found" }));
                let _ = tx.send(Cmd::LoadCurrent(n));
            });
            return;
        }
        // A song whose music video is shown with its own sound plays that.
        let voice = crate::video::voice(&track).filter(|(id, _)| crate::net::up() || youtube::is_here(&youtube::Source::Video(id.clone(), None)));
        {
            let mut s = self.state.locked();
            s.voice = voice.as_ref().map(|(id, ms)| (track.uri.clone(), id.clone(), *ms));
            s.audio_len = None;
        }
        let mut source = match voice {
            Some((id, ms)) => {
                crate::trace(&format!("audio: the music video's own sound, {id} ({ms} ms)"));
                Some(youtube::Source::Video(id, None))
            }
            None => self.youtube_source(&track),
        };
        // While YouTube limits noobify, a song that would have to come from it plays
        // its stand-in: a file here where it is. (One from SoundCloud comes through the
        // bank under the song's own name: see `ensure`.)
        let stand = source.as_ref().filter(|_| !youtube::is_banked(&track)).and_then(|_| crate::standin::ready(&track)).filter(|s| !matches!(s, crate::standin::StandIn::SoundCloud(_)));
        crate::standin::playing(&track.uri, stand.as_ref());
        if let Some(crate::standin::StandIn::Local(uri)) = &stand {
            source = crate::local::quick(uri).map(youtube::Source::File);
        }
        if let Some(stand) = &stand {
            crate::trace(&format!("audio: {} plays from its stand-in, {}", track.uri, stand.uri()));
        }
        // In a listening party a new song is got ready and held at its start, so that
        // everyone in it starts it together (see `along::hold_start`).
        // (Not one blending in from the song before, which plays already: see
        // `along::handed_over`.)
        let held = if self.crossfade_go.is_some_and(|(of, _)| of == n) {
            crate::along::handed_over(&track.uri);
            false
        } else {
            crate::along::hold_start(&track.uri)
        };
        let Some(source) = source else {
            self.crossfade_cancel();
            if self.no_spotify {
                return self.fail("Spotify is not connected".into());
            }
            // (There is nothing to find it by: a song Spotify never described.)
            return self.song_failed("Spotify didn't say what this song is, so it can't be found elsewhere".into());
        };
        // A song not here yet is asked of its service. One that came up by itself is
        // not while that service isn't answering (its breaker is open), but for the
        // one let through as its trial; one the listener started may always try.
        if !self.admit(youtube::asked_of(&source), n) {
            return;
        }
        self.play_elsewhere(&track, source, n, held);
    }

    /// Load `n` begins: whose it is (started by the listener themselves, see
    /// `PlayerHandle::load_chosen`), and nothing of the load before it is left over. A
    /// trial that was another load's song, skipped past or replaced before it said
    /// anything, is given back, counting neither way.
    fn begin(&mut self, n: u64) {
        self.listener = self.chosen.load(Ordering::SeqCst) == n;
        if let Some((provider, _, token)) = self.trial.take_if(|(_, of, _)| *of != n) {
            crate::resilience::release(provider, token);
        }
        // (A song picked by hand cancels the trial out behind a song of this PC's, and
        // wins: what it brings later changes nothing.)
        if self.listener {
            self.ahead_cancel();
        }
        (self.asking, self.fault) = (None, None);
    }

    /// The trial this player's song is, given back: it counts neither way.
    fn give_back(&mut self) {
        if let Some((provider, _, token)) = self.trial.take() {
            crate::resilience::release(provider, token);
        }
    }

    /// The trial out behind a song of this PC's, given back and no longer waited for.
    fn ahead_cancel(&mut self) {
        if let Some(ahead) = self.ahead_trial.take() {
            ahead.stop.store(true, Ordering::Relaxed);
            crate::resilience::release(ahead.provider, ahead.token);
        }
    }

    /// Whether the song of load `n`, to be asked of `asked` (none: it is here), is
    /// started. One that came up by itself is not while that service isn't answering
    /// (its breaker is open), but for the one let through as its trial: it fails at
    /// once, nothing asked, and the queue goes on (see `song_failed`). One the listener
    /// started may always try.
    fn admit(&mut self, asked: Option<crate::resilience::Provider>, n: u64) -> bool {
        self.asking = asked;
        let Some(provider) = asked.filter(|_| !self.listener && self.trial.is_none()) else { return true };
        match crate::resilience::admit(provider) {
            crate::resilience::Admit::Yes => true,
            crate::resilience::Admit::Trial(token) => {
                self.trial = Some((provider, n, token));
                true
            }
            crate::resilience::Admit::No => {
                self.crossfade_cancel();
                self.fault = Some(crate::resilience::Failure::of(provider, crate::resilience::Fault::Held));
                self.song_failed(crate::resilience::held_words(provider).to_owned());
                false
            }
        }
    }

    /// Begins the wait for the song of load `n` to start: said to be slow after `SLOW`,
    /// given up on at `LIMIT` (see `Cmd::Overdue`). Begun again, the wait before it
    /// counts for nothing.
    fn expect_start(&mut self, n: u64) {
        self.waits += 1;
        let wait = self.waits;
        self.waiting = Some(wait);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SLOW).await;
            if tx.send(Cmd::Overdue(wait, n, false)).is_ok() {
                tokio::time::sleep(LIMIT - SLOW).await;
                let _ = tx.send(Cmd::Overdue(wait, n, true));
            }
        });
    }

    /// Plays `track` (the song of load `n`) from `source`: the bank, YouTube or
    /// SoundCloud, or a file on this PC.
    fn play_elsewhere(&mut self, track: &Track, source: youtube::Source, n: u64, held: bool) {
        self.waited_on = Some((n, Some(source.clone())));
        self.started = Some((n, track.uri.clone()));
        // The song got ready to blend in (see `crossfade_begin`): it rises over the one
        // before as that fades out. Anything else starts as usual, and the song before
        // (if still fading) is let go of.
        let blend = self.crossfade_go.take().filter(|(of, _)| *of == n).map(|(_, spec)| spec);
        let ready = self.crossfade_staged.take().filter(|st| st.ready && st.uri == track.uri && st.key == youtube::key_of(&source));
        if let (Some(spec), Some(st)) = (blend, ready) {
            let wake = self.notify.clone();
            drop(crate::video::starting(track, false, move || wake()));
            youtube::now_playing(&source);
            // (Paused meanwhile, the song fading out with it: it comes in paused, and
            // both are held where they are until played on.)
            let paused = !self.state.locked().playing || self.fading_yt.as_ref().is_some_and(|(_, p)| p.paused());
            st.playback.crossfade_in(Some(spec), paused);
            self.entered = Some((track.uri.clone(), st.at.saturating_add((spec.fade_secs * 1000.0).round() as u32)));
            // (Its length, read as it was got ready: the clock runs to it from the
            // handover on, never to the catalogue's for a moment.)
            self.state.locked().heard_length(&track.uri, st.playback.length_ms());
            self.yt = Some((st.number, st.playback));
            self.ahead(track);
            return;
        }
        self.fading_yt = None;
        self.entered = None;
        // The song before is let go of before this one starts: its sound, not yet in
        // the speakers, never takes them over from this one (see `output::Deck::claim`).
        drop(self.yt.take());
        self.yt_count += 1;
        // Its music video, when shown, is on its way with the sound, which waits a
        // moment for its first pictures (see `video::starting`).
        let wake = self.notify.clone();
        let coming = crate::video::starting(track, self.state.locked().voiced().is_some(), move || wake());
        let hold = move |ready_for| !crate::video::may_start(coming(), ready_for);
        let (number, tx, notify) = (self.yt_count, self.tx.clone(), self.notify.clone());
        // (Started by the listener themselves: see `PlayerHandle::load_chosen`.)
        let listener = self.chosen.load(Ordering::SeqCst) == n;
        let playback = youtube::play(source, listener, self.volume.clone(), hold, move |ev| {
            let _ = tx.send(Cmd::Yt(number, ev));
            notify();
        });
        playback.pause(held);
        self.yt = Some((number, playback));
        self.ahead(track);
    }

    /// Lets go of the song fading out under the next and of the one got ready to blend
    /// in, and of any look-ahead for a blend: a skip, a jump, a stop.
    fn crossfade_cancel(&mut self) {
        self.fading_yt = None;
        self.crossfade_staged = None;
        self.crossfade_go = None;
        self.entered = None;
        self.xf_gen += 1;
        // (Nor is the room told of it: see `along::PartyMixCue`. A blend with the room
        // not made yet is off too: the room's next word says how it goes on.)
        self.unplan_mix();
        self.party_arm = None;
        self.party_gen += 1;
    }

    /// The room is no longer told of this player's next blend, if it was (see
    /// `along::plan_mix`): it is planned again from here, if at all.
    fn unplan_mix(&mut self) {
        if std::mem::take(&mut self.mix_planned) {
            crate::along::clear_mix();
        }
    }

    /// The song playing started (or plays on after a pause or a jump): the look-ahead
    /// for its blend into the next begins again from where it is.
    fn crossfade_plan(&mut self) {
        self.xf_gen += 1;
        // (What the room was told of it is planned again from here.)
        self.unplan_mix();
        if crossfade_ms() > 0 || self.mixing() {
            self.crossfade_check(self.xf_gen);
        }
    }

    /// Whether the song playing was queued from a playlist whose mix is on (see
    /// `transitions`): it may hand over to the next by it, crossfade or not.
    fn mixing(&self) -> bool {
        let on = |t: &Track| crate::transitions::list_of(t.from.as_deref()).is_some_and(|l| crate::transitions::mix(&l).enabled);
        // (A smart shuffle suggestion hands over to the list's next song by its mix too:
        // see `seam_between`.)
        let (cur, next) = {
            let s = self.state.locked();
            let Some(cur) = s.current().cloned() else { return false };
            let next = if s.smart() && s.suggested(&cur.uri) { s.coming(1).into_iter().next() } else { None };
            (cur, next)
        };
        on(&cur) || next.as_ref().is_some_and(on)
    }

    /// The crossfade was changed in Settings: the song playing blends into the next by
    /// it at once (turned off, nothing is got ready for it any more), rather than from
    /// the next song's start.
    fn crossfade_changed(&mut self) {
        // (Not while a blend is begun, nor one with the room's armed: the next song got
        // ready for it is that blend's, and stays.)
        if self.blend_held() {
            return;
        }
        if crossfade_ms() == 0 && !self.mixing() {
            self.crossfade_staged = None;
        }
        // The song coming next changed (shuffle, repeat, the queue): the one got ready
        // for the blend into the one before is let go of.
        let next = {
            let s = self.state.locked();
            s.hands_to().map(|t| t.uri)
        };
        if self.crossfade_staged.as_ref().is_some_and(|st| next.as_deref() != Some(st.uri.as_str())) {
            crate::trace("audio: the next song changed; the one got ready to blend in is let go of");
            self.crossfade_staged = None;
        }
        self.crossfade_plan();
    }

    /// Crossfade turned off (no playlist's Mix on either) as a blend plays: the blend is
    /// brought to its end at once (within a tenth of a second, without a step), not
    /// played out for its seconds left with the next song still gliding to its speed.
    /// One begun whose next song is still to come in comes in that short. (A blend with
    /// the room is the room's, however this listener's crossfade is set.)
    fn blend_off(&mut self) {
        if crossfade_ms() != 0 || self.mixing() || crate::along::listening_along() {
            return;
        }
        if let Some((_, spec)) = self.crossfade_go.as_mut() {
            *spec = crate::output::TransitionSpec::of(crate::transitions::TransitionMode::Fade, 100);
        } else if let (Some(_), Some((_, yt))) = (&self.fading_yt, &self.yt) {
            crate::trace("audio: crossfade turned off; the blend playing is ended");
            yt.hurry();
        }
    }

    /// A blend begun (the next song loading to come in), or one with the room armed
    /// (see `party_step`): the song got ready for it is that blend's, never let go of by
    /// the player's own look-ahead (`crossfade_check`) or a change of what comes next.
    fn blend_held(&self) -> bool {
        self.crossfade_go.is_some() || self.party_arm.is_some()
    }

    /// Auto (DJ) nearing the seam from `cur` into `next` (`source`): the next is fetched
    /// into the bank if it isn't here (it alone: nothing else is fetched or looked for
    /// on YouTube for it), and each song whose audio is here is read beside the player,
    /// once (never twice at a time); a reading that comes plans the blend again.
    fn auto_prepare(&self, cur: &Track, next: &Track, source: Option<&youtube::Source>) {
        if let Some(s) = source.filter(|s| !matches!(s, youtube::Source::File(_)) && !youtube::is_here(s)) {
            youtube::prebank(s.clone());
        }
        let playing = self.source_now(cur);
        for (track, source) in [(cur, playing.as_ref()), (next, source)] {
            let Some(source) = source else { continue };
            let Some(path) = youtube::here_path(source) else { continue };
            crate::analyze::ensure_soon(&track.uri, youtube::key_of(source), path, mix_changed);
        }
    }

    /// Looks whether the song playing blends into the next again in `ms`.
    fn crossfade_after(&self, ms: u32) {
        let (tx, look) = (self.tx.clone(), self.xf_gen);
        // (Always on the player's runtime; never a panic off it.)
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(ms as u64)).await;
            let _ = tx.send(Cmd::Crossfade(look));
        });
    }

    /// Whether (and how long) the song playing blends into the next, as it nears its
    /// end, looked at as each step comes due: nothing until a blend could begin; then
    /// the next song got ready (`CROSSFADE_PRIME_MS` ahead), and the blend begun once
    /// due and ready. Only from a song played here whose whole file is in (its real
    /// length read from it, never the catalogue's), into one whose audio is here too
    /// (or the same song again, on Repeat one), and never listening along (the room's
    /// host blends, and this player with it: see `party_mix`), with a music video, into Spotify's own stream, or between songs of an album played
    /// straight through. Not ready in time, the song plays out and the next starts as
    /// usual.
    fn crossfade_check(&mut self, look: u64) {
        if look != self.xf_gen || self.blend_held() {
            return;
        }
        let cfg = crossfade_ms();
        let Some((_, playing)) = self.yt.as_ref() else { return };
        if cfg == 0 && !self.mixing() {
            self.crossfade_staged = None;
            self.unplan_mix();
            return;
        }
        // (Its real length, once all of it is here.)
        if !playing.whole() {
            return self.crossfade_after(2_000);
        }
        let len = playing.length_ms();
        if len == 0 {
            // (Its length couldn't be read: it plays out, and isn't read again.)
            if playing.unprobable() {
                return;
            }
            playing.probe();
            return self.crossfade_after(500);
        }
        let (cur, next, pos, voiced, shuffle, repeat, slot, suggested, repeat_one) = {
            let s = self.state.locked();
            // (Paused: looked at again as it plays on.)
            if !s.playing || s.loading {
                return;
            }
            let Some(cur) = s.current().cloned() else { return };
            // (Nothing is got ready that wouldn't be started when its turn comes: a song
            // failed for good, or of a service that isn't answering. Nor while a song of
            // this PC's plays in place of the queue's: what follows it isn't known yet.)
            let next = s.hands_to().filter(|t| !s.bridging() && turn_of(t) == Turn::Now);
            // (Not `position_ms`, which stops at the catalogue's length.)
            let pos = s.pos_ms.saturating_add(s.pos_at.elapsed().as_millis().min(u32::MAX as u128) as u32);
            let slot = s.index.and_then(|i| list_slot(&s.queue, i));
            let smart = |t: &Track| s.smart() && s.suggested(&t.uri);
            let suggested = (smart(&cur), next.as_ref().is_some_and(smart));
            // (Round again to itself, the queue's one song under Repeat: all: the song
            // again, as under Repeat one.)
            let itself = s.repeat == Repeat::Track || (next.is_some() && s.coming(1).is_empty());
            (cur, next, pos, s.voiced().is_some(), s.shuffle(), s.repeat, slot, suggested, itself)
        };
        // Listening along, the room's host blends, and this player with it (see
        // `party_mix`). Hosting a party, the blend is planned that much sooner, for the
        // room to be told of it in time (see `along::PartyMixCue`).
        let party = crate::along::following().is_some();
        let hosting = !party && crate::along::started();
        // The seam made in the playlist both come from, if any (see `transitions`).
        let seam = next.as_ref().and_then(|next| seam_between(&cur, next, slot, shuffle, repeat, party, suggested));
        let lead = seam.as_ref().map_or(cfg, |e| e.out_trim_ms + e.fade_secs as u32 * 1000);
        let early = if hosting { PARTY_MIX_LEAD_MS } else { 0 };
        // Auto (DJ): looked at from `AUTO_PREP_MS` before the end, for the next song to
        // be fetched (it alone) and both read in time (see `auto_prepare`).
        let auto = auto_between(seam.as_ref(), cfg);
        let earliest = len.saturating_sub(if auto { AUTO_PREP_MS.max(lead + CROSSFADE_PRIME_MS) } else { lead + CROSSFADE_PRIME_MS } + early);
        if pos < earliest {
            // (Nothing is got ready this early. A song got ready for a blend that was
            // nearer before the crossfade or the mix was changed is let go of, its
            // decoder with it, rather than kept for a blend that isn't that one.)
            self.crossfade_staged = None;
            return self.crossfade_after(earliest - pos);
        }
        let left = len.saturating_sub(pos);
        // (What bars a blend may change before the song ends: looked at again.)
        let again = |me: &mut Self| {
            me.crossfade_staged = None;
            me.unplan_mix();
            if left > CROSSFADE_LEAST_MS {
                me.crossfade_after(1_000);
            }
        };
        let Some(next) = next else { return again(self) };
        let source = self.source_now(&next);
        let bars = CrossfadeBars {
            party,
            video: voiced || crate::video::voice(&next).is_some() || (crate::video::watching() && (crate::video::known_picture(&cur).is_some() || crate::video::known_picture(&next).is_some())),
            spotify: source.is_none(),
            not_here: !repeat_one && !source.as_ref().is_some_and(|s| matches!(s, youtube::Source::File(_)) || youtube::is_here(s)),
            album: album_runs_on(shuffle, repeat, &cur, &next),
        };
        let next_ms = if repeat_one { len } else { next.duration_ms };
        // Auto (DJ): the next song (only it) got into the bank, and both read beside the
        // player; once they are, it is planned again by their readings. Until then (or
        // never read: a stream not here in time), a smooth fade, as `seam_plan` makes of
        // Auto. A seam made by hand is never Auto: it is played as made.
        if auto && !(bars.party || bars.video || bars.spotify || bars.album) {
            self.auto_prepare(&cur, &next, source.as_ref());
        }
        let picked = auto.then(|| auto_pick(&cur.uri, &next.uri)).flatten().filter(|_| !bars.any() && len >= CROSSFADE_SHORTEST_MS);
        let plan = match picked {
            Some(d) => crate::analyze::to_seam_plan(&d, len, next_ms),
            None => seam_plan(cfg, crossfade_mode(), len, next_ms, bars, seam.as_ref()),
        };
        // (Come in by a blend itself, it plays a while alone first: see `after_entry`.)
        let entry = self.entered.as_ref().filter(|(uri, _)| *uri == cur.uri).map(|(_, ms)| *ms);
        let plan = plan.and_then(|plan| after_entry(plan, entry, len)).map(|plan| outro(plan, self.jumped_to, len));
        let (Some(source), Some(plan)) = (source, plan) else { return again(self) };
        let key = youtube::key_of(&source);
        // (Couldn't be got ready for this once: no blend, and the next starts as usual.)
        if self.stage_failed(&next.uri, &key, plan.in_ms) {
            return again(self);
        }
        let due = plan.due_ms;
        // Hosting a party, the room is told how, and when (see `along::share_at`).
        if hosting {
            crate::along::plan_seam(&cur, &next, due.saturating_sub(pos), &plan, len);
            self.mix_planned = true;
        }
        let prime = due.saturating_sub(CROSSFADE_PRIME_MS);
        if pos < prime {
            // (Nor yet, as planned now: see above.)
            self.crossfade_staged = None;
            return self.crossfade_after(prime - pos);
        }
        // (Past where a blend still fits, as after a jump to the song's last moments:
        // the song plays out and the next starts as usual, nothing got ready for it.)
        if armed(&plan, pos).is_none() {
            return again(self);
        }
        if !self.crossfade_staged.as_ref().is_some_and(|st| st.uri == next.uri && st.key == key && st.at == plan.in_ms) {
            self.yt_count += 1;
            let (number, tx, notify) = (self.yt_count, self.tx.clone(), self.notify.clone());
            // (The same song again: from the audio playing now, all of it here.)
            let same = self.yt.as_ref().map(|(_, p)| p).filter(|_| repeat_one);
            let playback = youtube::play_crossfade(source, plan.in_ms, same, self.volume.clone(), move |ev| {
                let _ = tx.send(Cmd::Yt(number, ev));
                notify();
            });
            crate::trace(&format!("audio: {} got ready to come in at {} ms, {:?} over {} ms", next.uri, plan.in_ms, plan.mode, plan.fade_ms));
            self.crossfade_staged = Some(CrossfadeStaged { number, playback, uri: next.uri.clone(), key, at: plan.in_ms, ready: false });
        }
        // (Its real length read meanwhile, for the clock to run to from the handover.)
        if let Some(st) = &self.crossfade_staged {
            st.playback.probe();
        }
        // Armed a moment early, on the very frame it is due (see `TransitionSpec::at_ms`):
        // the speakers start it there, whenever this thread or the next song's wakes.
        if pos + CROSSFADE_ARM_MS < due {
            return self.crossfade_after(due - CROSSFADE_ARM_MS - pos);
        }
        if self.crossfade_staged.as_ref().is_some_and(|st| st.ready) {
            if let Some(spec) = armed(&plan, pos) {
                self.crossfade_begin(spec, &cur.uri, &next.uri);
            }
            return;
        }
        // (Not ready yet: a moment more, while there is time for a blend.)
        if left > CROSSFADE_LEAST_MS + 100 {
            self.crossfade_after(100);
        }
    }

    /// Tries a seam of a playlist's mix out (see `PlayerHandle::preview_transition`): the
    /// song playing pauses (and stays where it is, in the queue as it was), and the two
    /// songs are got ready on speakers of their own, the first from a moment before the
    /// seam, the next from where the seam starts it. Only songs whose audio is here: a
    /// preview never asks YouTube for anything.
    fn preview_start(&mut self, ask: PreviewAsk) {
        self.preview_stop(None);
        let refuse = |why: &str| set_preview(PreviewStage::Idle, &ask.key, Some(why.to_owned()));
        if crate::along::following().is_some() || crate::along::started() {
            return refuse("Previews are off in a listening party.");
        }
        let here = |s: &youtube::Source| matches!(s, youtube::Source::File(_)) || youtube::is_here(s);
        let (Some(a), Some(b)) = (self.source_now(&ask.from).filter(here), self.source_now(&ask.to).filter(here)) else {
            return refuse("Download both songs to preview this change.");
        };
        // The songs' lengths are read from their files (as the seam is played: see
        // `State::audio_len`), beside the player, which never waits on it: the preview
        // starts once they are, unless stopped, or another asked for, meanwhile.
        self.previews += 1;
        let number = self.previews;
        self.preview_waiting = Some(ask.key.clone());
        set_preview(PreviewStage::Loading, &ask.key, None);
        (self.notify)();
        let (tx, notify) = (self.tx.clone(), self.notify.clone());
        crate::pool::spawn(move || {
            let read = (youtube::source_length(&a), youtube::source_length(&b));
            let _ = tx.send(Cmd::PreviewReady(number, Box::new(PreviewReady { ask, a, b, read })));
            notify();
        });
    }

    /// The lengths of the seam's songs were read (see `preview_start`): the song playing
    /// pauses, and the two are got ready on speakers of their own. Nothing of a preview
    /// stopped, or asked again, meanwhile (`number` no longer the last), nor in a
    /// listening party joined meanwhile.
    fn preview_ready(&mut self, number: u64, ready: PreviewReady) {
        if number != self.previews || self.preview_waiting.as_deref() != Some(ready.ask.key.as_str()) {
            return;
        }
        self.preview_waiting = None;
        let PreviewReady { ask, a, b, read } = ready;
        let refuse = |why: &str| set_preview(PreviewStage::Idle, &ask.key, Some(why.to_owned()));
        if crate::along::following().is_some() || crate::along::started() {
            refuse("Previews are off in a listening party.");
            return (self.notify)();
        }
        let (a_ms, b_ms) = preview_lengths(&ask.from, &ask.to, read);
        let Some(plan) = preview_plan(&ask.edge, a_ms, b_ms) else {
            refuse("This song's length isn't known yet.");
            return (self.notify)();
        };
        // (Paused as the listener would: played on, it goes on from where it was.)
        if self.state.locked().playing {
            let _ = self.tx.send(Cmd::Pause);
        }
        let play = |source: youtube::Source, at: u32, second: bool| {
            let (tx, notify) = (self.tx.clone(), self.notify.clone());
            youtube::play_preview(source, at, self.volume.clone(), move |ev| {
                let _ = tx.send(Cmd::PreviewYt(number, second, ev));
                notify();
            })
        };
        let (a, b) = (play(a, plan.a_from_ms, false), play(b, plan.in_ms, true));
        crate::trace(&format!("audio: previewing a seam, {:?} over {:.1} s, from {} ms into {} ms", plan.spec.mode, plan.spec.fade_secs, plan.a_from_ms, plan.in_ms));
        self.preview = Some(PreviewRun { number, key: ask.key.clone(), plan, a, b, ready: (false, false), stage: PreviewStage::Loading, step: 0, waits: 0 });
        set_preview(PreviewStage::Loading, &ask.key, None);
        (self.notify)();
    }

    /// Stops the seam being tried out, if any: both its songs fade out in a moment
    /// (`output::Deck`'s let go), and the speakers they had are closed. `note`: why, to
    /// show (it couldn't go on).
    fn preview_stop(&mut self, note: Option<String>) {
        // (One whose songs' lengths are still being read never starts once they are.)
        self.previews += 1;
        let waiting = self.preview_waiting.take();
        let run = self.preview.take();
        if run.is_none() && waiting.is_none() && note.is_none() {
            return;
        }
        let key = run.as_ref().map(|r| r.key.clone()).or(waiting).unwrap_or_else(|| preview_state().key);
        drop(run);
        set_preview(PreviewStage::Idle, &key, note);
        (self.notify)();
    }

    /// What a song of the seam tried out says: ready (the first is let go at once, on
    /// its own speakers), or failed (the preview stops). Nothing else of it counts.
    fn preview_event(&mut self, number: u64, second: bool, ev: youtube::Event) {
        let Some(run) = self.preview.as_mut().filter(|r| r.number == number) else { return };
        match ev {
            youtube::Event::Failed(e) => self.preview_stop(Some(format!("Couldn't preview this change: {e}"))),
            youtube::Event::Paused(_) if second => run.ready.1 = true,
            youtube::Event::Paused(_) if !run.ready.0 => {
                run.ready.0 = true;
                if run.stage == PreviewStage::Loading {
                    run.a.crossfade_in(None, false);
                    run.stage = PreviewStage::PlayingA;
                    let lead = run.plan.lead_ms;
                    set_preview(run.stage, &run.key.clone(), None);
                    self.preview_after(lead);
                }
            }
            _ => {}
        }
    }

    /// The seam tried out moves on in `ms` (see `preview_step`).
    fn preview_after(&mut self, ms: u32) {
        let Some(run) = self.preview.as_mut() else { return };
        run.step += 1;
        let (tx, number, step) = (self.tx.clone(), run.number, run.step);
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(ms as u64)).await;
            let _ = tx.send(Cmd::PreviewStep(number, step));
        });
    }

    /// The seam tried out moves on: at the seam the next song takes over as the seam
    /// says (waiting a moment for it, if it isn't ready yet), plays on its own a moment
    /// after the blend, and then the preview is over.
    fn preview_step(&mut self, number: u64, step: u32) {
        let Some(run) = self.preview.as_mut().filter(|r| r.number == number && r.step == step) else { return };
        let next = match run.stage {
            PreviewStage::PlayingA if !run.ready.1 => {
                run.waits += 1;
                if run.waits > 50 {
                    return self.preview_stop(Some("The next song didn't get ready in time.".to_owned()));
                }
                return self.preview_after(100);
            }
            PreviewStage::PlayingA => {
                run.b.crossfade_in(Some(run.plan.spec), false);
                let fade = (run.plan.spec.fade_secs * 1000.0).round() as u32;
                if fade > 0 { (PreviewStage::Transitioning, fade) } else { (PreviewStage::PlayingB, PREVIEW_TAIL_MS) }
            }
            PreviewStage::Transitioning => (PreviewStage::PlayingB, PREVIEW_TAIL_MS),
            PreviewStage::PlayingB => return self.preview_stop(None),
            PreviewStage::Idle | PreviewStage::Loading => return,
        };
        run.stage = next.0;
        set_preview(run.stage, &run.key.clone(), None);
        self.preview_after(next.1);
        (self.notify)();
    }

    /// Whether the song `uri`, played from `key` and to come in `at` ms in, couldn't be
    /// got ready to blend in while the song playing has played (see `crossfade_failed`):
    /// then it isn't tried again. Looked at again each tick as the blend nears, a file
    /// that can't be read had a decoder started for it every 100 ms, each to fail.
    fn stage_failed(&self, uri: &str, key: &str, at: u32) -> bool {
        self.crossfade_failed.as_ref().is_some_and(|(u, k, a)| u == uri && k == key && *a == at)
    }

    /// Begins the blend into the next song (got ready: `crossfade_staged`) as `spec`
    /// says (a hard cut: at once): the queue moves on now, the song playing becomes the one fading out (what it
    /// says from here moves nothing: see `youtube_event`), and the next is started by
    /// the load this asks for, blending in (see `play_elsewhere`).
    /// Only while the queue is as the blend was planned (`from` playing, `to` next,
    /// looked at again here with the queue held): the listener may have started
    /// another song or changed what comes next since the plan was made, and moving on
    /// then would skip the song they asked for.
    fn crossfade_begin(&mut self, spec: crate::output::TransitionSpec, from: &str, to: &str) {
        {
            let mut s = self.state.locked();
            let next = s.hands_to();
            let planned = !s.loading && s.current().is_some_and(|t| t.uri == from) && next.is_some_and(|t| t.uri == to);
            if !planned || moved_on(self.started.as_ref(), self.loads.load(Ordering::SeqCst), s.current()) || !s.advance(true) {
                return;
            }
        }
        self.fading_yt = self.yt.take();
        let n = self.loads.fetch_add(1, Ordering::SeqCst) + 1;
        self.crossfade_go = Some((n, spec));
        crate::trace(&format!("audio: handing over to the next song, {:?} over {:.1} s", spec.mode, spec.fade_secs));
        let _ = self.tx.send(Cmd::LoadCurrent(n));
    }

    /// Listening along: the room's host named how its song blends into the next (`go`;
    /// `None`: it no longer does, or never did). Made here too, at the same moment, when
    /// it can be (see `party_step`); one not begun yet is let go of for a new word. One
    /// begun already plays on: the room's next word says that song plays (see
    /// `along::carry_out`), and a pause, jump or skip of the room's is carried out as
    /// ever, the song fading out with it.
    fn party_mix(&mut self, go: Option<crate::along::PartyMixGo>) {
        self.party_gen += 1;
        // (Never in a party but listening along: a host blends by its own plan.)
        let go = go.filter(|_| crate::along::listening_along());
        // (The same blend placed again, as the host's clock is known better, keeps the
        // next song got ready for it.)
        let same = go.as_ref().is_some_and(|g| self.crossfade_staged.as_ref().is_some_and(|st| st.uri == g.to.uri && st.at == g.cue.in_ms));
        if self.party_arm.take().is_some() && self.crossfade_staged.is_some() && !same {
            crate::trace("audio: the blend with the room is off; the next song got ready for it is let go of");
            self.crossfade_staged = None;
        }
        let Some(go) = go else { return };
        crate::trace(&format!("audio: the room blends into {} in {} ms, {:?} over {} ms", go.to.uri, go.local_at - crate::along::now_ms(), go.cue.mode, go.cue.fade_ms));
        self.party_arm = Some(go);
        self.party_step(self.party_gen);
    }

    /// Looks at the blend with the room again in `ms` (see `party_step`).
    fn party_after(&self, ms: i64) {
        let (tx, look) = (self.tx.clone(), self.party_gen);
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        runtime.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(ms.clamp(0, 60_000) as u64)).await;
            let _ = tx.send(Cmd::PartyMixStep(look));
        });
    }

    /// The blend with the room, looked at as each step comes due: the next song got
    /// ready (`CROSSFADE_PRIME_MS` ahead), then begun when the room's is (see
    /// `party_begin`). Only from the room's song playing here, from audio here (never a
    /// music video's, nor Spotify's own stream), into a song whose audio is all here
    /// already (or the same song again): a listener whose next song isn't here in time
    /// never waits for it, and nobody waits for them. They play it once the room says it
    /// plays, from where it is (see `along::carry_out`). Not ready by a moment after the
    /// blend is due, it isn't made.
    fn party_step(&mut self, look: u64) {
        use crate::transitions::TransitionMode;
        if look != self.party_gen {
            return;
        }
        let Some(go) = self.party_arm.clone() else { return };
        let call_off = |me: &mut Self, why: &str| {
            crate::trace(&format!("audio: no blend with the room here: {why}"));
            me.party_arm = None;
            me.crossfade_staged = None;
        };
        // No longer listening along (left, or made the room's host: see
        // `along::take_over`): a blend of the room's is never begun, as it would put the
        // room's next song in place of the queue this player plays now.
        if !crate::along::listening_along() {
            return call_off(self, "no longer listening along");
        }
        let now = crate::along::now_ms();
        let (here, voiced) = {
            let s = self.state.locked();
            (s.playing && !s.loading && s.current().is_some_and(|t| t.uri == go.from.uri), s.voiced().is_some())
        };
        // The room's song isn't what plays here yet: the room's word of its blend comes
        // before the player is told to play its song (on coming in), or to play it on
        // (the room paused, and plays on: see `along::Listening::room_song`), and
        // nothing tells the player of the same blend twice. Looked at again while there
        // is still time for it, and let go of only once there isn't.
        if !here {
            return match party_mix_step(now, go.local_at, false) {
                PartyMixStep::Late => call_off(self, "the room's song isn't what plays here"),
                _ => self.party_after(PARTY_HERE_MS),
            };
        }
        // Playing here, and not from audio of this player's own: never.
        if voiced || self.yt.is_none() {
            return call_off(self, "the room's song isn't what plays here");
        }
        // (Whether there is still time for it at all, before anything is got ready.)
        match party_mix_step(now, go.local_at, true) {
            PartyMixStep::Late => return call_off(self, "too late for it"),
            PartyMixStep::Wait(ms) => return self.party_after(ms),
            PartyMixStep::Prime | PartyMixStep::Begin => {}
        }
        let same = go.to.uri == go.from.uri;
        let source = self.source_now(&go.to).filter(|s| same || matches!(s, youtube::Source::File(_)) || youtube::is_here(s));
        let video = crate::video::voice(&go.to).is_some() || (crate::video::watching() && (crate::video::known_picture(&go.from).is_some() || crate::video::known_picture(&go.to).is_some()));
        let Some(source) = source.filter(|_| !video) else {
            return call_off(self, if video { "a music video shows" } else { "the next song's audio isn't here yet" });
        };
        let key = youtube::key_of(&source);
        let in_ms = go.cue.in_ms;
        // (Couldn't be got ready for this once: not again every look, see `stage_failed`.)
        if self.stage_failed(&go.to.uri, &key, in_ms) {
            return call_off(self, "the next song couldn't be got ready");
        }
        if !self.crossfade_staged.as_ref().is_some_and(|st| st.uri == go.to.uri && st.key == key && st.at == in_ms) {
            self.yt_count += 1;
            let (number, tx, notify) = (self.yt_count, self.tx.clone(), self.notify.clone());
            let playing_now = self.yt.as_ref().map(|(_, p)| p).filter(|_| same);
            let playback = youtube::play_crossfade(source, in_ms, playing_now, self.volume.clone(), move |ev| {
                let _ = tx.send(Cmd::Yt(number, ev));
                notify();
            });
            crate::trace(&format!("audio: {} got ready to come in at {in_ms} ms with the room", go.to.uri));
            self.crossfade_staged = Some(CrossfadeStaged { number, playback, uri: go.to.uri.clone(), key, at: in_ms, ready: false });
        }
        // (Its real length read meanwhile, as `crossfade_check`'s is.)
        if let Some(st) = &self.crossfade_staged {
            st.playback.probe();
        }
        let ready = self.crossfade_staged.as_ref().is_some_and(|st| st.ready);
        match party_mix_step(now, go.local_at, ready) {
            PartyMixStep::Late => call_off(self, "the next song wasn't ready in time"),
            PartyMixStep::Wait(ms) => self.party_after(ms),
            PartyMixStep::Prime => self.party_after((go.local_at - now).max(0)),
            PartyMixStep::Begin => {
                // (Begun a moment late, what is left of the blend.)
                let late = (now - go.local_at).max(0) as u32;
                let fade = go.cue.fade_ms.saturating_sub(late);
                // (The host's glide, begun on time: late, each at its own speed.)
                let glide = go.cue.glide.filter(|_| late <= PARTY_GLIDE_LATE_MS);
                let spec = if go.cue.mode == TransitionMode::HardCut || fade < CROSSFADE_LEAST_MS { crate::output::TransitionSpec::of(TransitionMode::HardCut, 0) } else { crate::output::TransitionSpec::of(go.cue.mode, fade).glide(glide) };
                self.party_arm = None;
                self.party_begin(go, spec);
            }
        }
    }

    /// Begins the blend with the room into its next song (got ready:
    /// `crossfade_staged`), as `spec` says: the song blended into is the one playing
    /// here now (this player's queue is only ever the room's song), the one before
    /// fading out under it, as the room's host's does (see `crossfade_begin`).
    fn party_begin(&mut self, go: crate::along::PartyMixGo, spec: crate::output::TransitionSpec) {
        {
            let mut s = self.state.locked();
            s.queue = vec![go.to.clone()];
            s.fresh_run();
            s.mine.clear();
            s.select(0);
        }
        self.fading_yt = self.yt.take();
        let n = self.loads.fetch_add(1, Ordering::SeqCst) + 1;
        self.crossfade_go = Some((n, spec));
        crate::along::mix_fired(&go);
        crate::trace(&format!("audio: blending into {} with the room, {:?} over {:.1} s", go.to.uri, spec.mode, spec.fade_secs));
        let _ = self.tx.send(Cmd::LoadCurrent(n));
        (self.notify)();
    }

    /// Fetches the next few songs into the bank as `track` plays, so they start without
    /// a wait. Two: enough to start each next song at once, without asking YouTube for
    /// songs that may well be skipped.
    ///
    /// Only songs whose turn would be taken now: not one kept out for the session (it
    /// was asked for again every lap), nor one whose service isn't answering or holds
    /// noobify back. And none while a song of this PC's plays in place of the queue's:
    /// what the queue waits for is asked only as a breaker's trial (`trial_ahead`).
    /// (Listening along, the songs to come are the room's, and its host's to judge.)
    fn ahead(&self, track: &Track) {
        let guest = crate::along::listening_along();
        let next: Vec<Track> = if self.state.locked().bridging() { Vec::new() } else { self.coming(2).into_iter().filter(|t| guest || turn_of(t) == Turn::Now).collect() };
        youtube::ahead(self.source_now(track).as_ref(), next.iter().filter_map(|t| self.source_now(t)).collect());
        // (While YouTube refuses this computer, stand-ins for the songs to come are
        // looked for: see `State::wanted_stand_ins`.)
        self.ahead_by_the_end(track.uri.clone());
    }

    /// Sees to it that the song after `uri` is here, or on its way, as `uri` nears its
    /// end: it may not have been fetched as that one began (see `youtube::ahead`).
    fn ahead_by_the_end(&self, uri: String) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else { return };
        let state = self.state.clone();
        runtime.spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                let next = {
                    let s = state.locked();
                    if s.current().is_none_or(|t| t.uri != uri) {
                        return;
                    }
                    if !nearly_over(s.position_ms(), s.length_ms()) || s.bridging() || crate::along::listening_along() {
                        continue;
                    }
                    s.coming(1).pop()
                };
                if let Some(source) = next.filter(|t| turn_of(t) == Turn::Now).and_then(|t| youtube::source_for(&t, true)) {
                    youtube::next_up(source);
                }
                return;
            }
        });
    }

    /// The next `count` songs to play here: the queue's; or, listening along, the
    /// party's, which the room's host plays next (this player's queue holds only the
    /// song playing, the room saying each next one as it comes).
    fn coming(&self, count: usize) -> Vec<Track> {
        match crate::along::room_queue() {
            Some(party) if crate::along::following().is_some() => party.into_iter().take(count).map(|(t, _)| t).collect(),
            _ => self.state.locked().coming(count),
        }
    }

    /// What this track plays now: its music video's own sound while that is what goes
    /// with the video shown (see `video::voice`), or else its own (`youtube_source`).
    fn source_now(&self, track: &Track) -> Option<youtube::Source> {
        // (Offline, only a video's sound that is here: else the song's own.)
        match crate::video::voice(track).filter(|(id, _)| crate::net::up() || youtube::is_here(&youtube::Source::Video(id.clone(), None))) {
            Some((id, _)) => Some(youtube::Source::Video(id, None)),
            None => self.youtube_source(track),
        }
    }

    /// Where to get this track's audio: the bank, YouTube or SoundCloud (a Spotify song
    /// matched by artist and title), or a file here. `None` for a song with nothing to
    /// match it by.
    fn youtube_source(&self, track: &Track) -> Option<youtube::Source> {
        youtube::source_for(track, true)
    }

    fn youtube_event(&mut self, number: u64, ev: youtube::Event) {
        // The song fading out under the next: the queue moved on as the blend began,
        // so its end (or anything else it says) moves nothing; once over, it is let go.
        if self.fading_yt.as_ref().is_some_and(|(n, _)| *n == number) {
            if matches!(ev, youtube::Event::Ended | youtube::Event::Failed(_) | youtube::Event::Cut) {
                self.fading_yt = None;
            }
            return;
        }
        if let Some(st) = self.crossfade_staged.as_mut().filter(|st| st.number == number) {
            match ev {
                youtube::Event::Paused(_) => st.ready = true,
                youtube::Event::Failed(e) => {
                    crate::trace(&format!("audio: the next song couldn't be got ready to blend in ({e}): it starts as usual"));
                    // (And isn't got ready again: see `stage_failed`.)
                    self.crossfade_failed = self.crossfade_staged.take().map(|st| (st.uri, st.key, st.at));
                }
                _ => {}
            }
            return;
        }
        let plan = matches!(ev, youtube::Event::Playing(_)) && self.yt.as_ref().is_some_and(|(n, _)| *n == number);
        self.playing_event(number, ev);
        // (Started, or playing on after a pause or a jump: see `crossfade_plan`.)
        if plan {
            self.crossfade_plan();
        }
    }

    /// What the song playing (`yt`, by its number) says.
    fn playing_event(&mut self, number: u64, ev: youtube::Event) {
        if self.staged.as_ref().is_some_and(|st| st.number == number) {
            return self.staged_event(ev);
        }
        if self.yt.as_ref().is_none_or(|(n, _)| *n != number) {
            return; // from a video that was already replaced
        }
        let state = self.state.clone();
        let mut s = state.locked();
        match ev {
            youtube::Event::Playing(ms) => {
                s.set_playing(true, false, ms);
                s.slow = None;
                self.waiting = None;
                // Told to the breakers once a load: its service answers, and the song
                // is neither struck nor kept out any more.
                let n = self.loads.load(Ordering::SeqCst);
                if self.counted != Some(n) {
                    self.counted = Some(n);
                    let trial = self.trial.take().map(|(_, _, token)| token);
                    (self.struck, self.fault) = (None, None);
                    if let Some(uri) = s.current().map(|t| t.uri.clone()) {
                        crate::resilience::played(&uri, self.asking, trial);
                        if let Some(i) = s.index.filter(|_| !s.bridging()) {
                            s.paid(i);
                        }
                    }
                    // (No longer kept out of what is fetched ahead: see `song_failed`.)
                    if let Some((_, Some(source))) = self.waited_on.as_ref().filter(|(of, _)| *of == n) {
                        youtube::let_in(&youtube::key_of(source));
                    }
                    // A song of this PC's playing in place of the queue's: a breaker's
                    // trial is taken behind it, as soon as one is due (`trial_ahead`).
                    if s.bridging() {
                        let _ = self.tx.send(Cmd::TrialAhead(n));
                    }
                }
                // A song started from a cover comes without its length: the audio
                // itself says how long it is, as soon as enough of it is here.
                if let Some(track) = s.current().filter(|t| t.duration_ms == 0).cloned() {
                    let (state, notify) = (self.state.clone(), self.notify.clone());
                    crate::pool::spawn(move || {
                        for _ in 0..8 {
                            if let Some(ms) = youtube::length_of(&track) {
                                let mut s = state.locked();
                                s.queue.iter_mut().filter(|t| t.uri == track.uri && t.duration_ms == 0).for_each(|t| t.duration_ms = ms);
                                drop(s);
                                notify();
                                return;
                            }
                            std::thread::sleep(std::time::Duration::from_secs(2));
                        }
                    });
                }
                // An upload does not say which record it is: the catalogue does, and
                // with that the song is named as the record, its artists credited (each
                // a link to their page) and its album known; the uploader is kept.
                if let Some(track) = s.current().filter(|t| t.album_id.is_empty() && youtube::is_track(&t.uri)).cloned() {
                    let (state, notify) = (self.state.clone(), self.notify.clone());
                    crate::pool::spawn(move || {
                        let (artist, title, sure) = crate::lyrics::wanted(&track);
                        // Uploads are titled either way round.
                        let Some(found) = Some(()).filter(|_| sure).and_then(|_| crate::catalog::find(&artist, &title).or_else(|| crate::catalog::find(&title, &artist))) else { return };
                        let mut s = state.locked();
                        for t in s.queue.iter_mut().filter(|t| t.uri == track.uri && t.album_id.is_empty()) {
                            (t.album, t.album_id) = (found.album.clone(), found.album_id.clone());
                            if t.credits.is_empty() && !found.credits.is_empty() {
                                t.uploader = std::mem::replace(&mut t.artists, found.artists.clone());
                                (t.name, t.credits, t.artist_id) = (found.name.clone(), found.credits.clone(), found.artist_id.clone());
                            } else if t.artist_id.is_empty() {
                                t.artist_id = found.artist_id.clone();
                            }
                        }
                        drop(s);
                        notify();
                    });
                }
            }
            // The song's real length, read from its whole file: the song runs to it,
            // seconds longer or shorter than the catalogue's though it may be.
            youtube::Event::Length(ms) => {
                let Some(uri) = s.current().map(|t| t.uri.clone()) else { return };
                if ms > 0 {
                    s.heard_length(&uri, ms);
                    drop(s);
                    (self.notify)();
                }
            }
            youtube::Event::Paused(ms) => {
                // (Held at its start for a listening party: ready, and getting ready still
                // as far as the screen goes, till it starts. See `along::hold_start`.)
                // Paused otherwise, it is ready and no longer waited for.
                let held = s.loading && s.current().is_some_and(|t| crate::along::primed(&t.uri));
                s.slow = None;
                self.waiting = None;
                s.set_playing(false, held, ms);
            }
            youtube::Event::Ended => {
                // (Another song asked for since this one started, its load on its
                // way: this one's end, come first, moves nothing on.)
                if moved_on(self.started.as_ref(), self.loads.load(Ordering::SeqCst), s.current()) {
                    return;
                }
                // A song of this PC's that played in place of the queue's: a trial due
                // by now is taken behind the next one, never as the song after it
                // started in silence (see `trial_ahead`).
                if s.bridging() {
                    drop(s);
                    self.trial_ahead();
                    s = state.locked();
                }
                if s.advance(true) {
                    load_current(&self.tx, &self.loads);
                } else if !self.wait_out(s, None) {
                    self.state.locked().mark_ended();
                }
            }
            // (Offline, a song that couldn't start, needing the internet, is passed over
            // the same way: no fault of its own.)
            youtube::Event::Fault(failure) => self.fault = Some(failure),
            youtube::Event::Cut => {
                // (Offline says nothing of the service: a trial is given back.)
                self.give_back();
                if s.advance_past_cut() {
                    load_current(&self.tx, &self.loads);
                } else {
                    (s.playing, s.loading, s.error, s.failed, s.slow) = (false, false, Some(format!("{}: the rest of this song comes once it is back online", crate::net::OFFLINE)), true, None);
                    self.waiting = None;
                    drop(s);
                    self.yt = None;
                }
            }
            youtube::Event::Failed(_) if !crate::net::up() && s.advance_past_cut() => {
                self.fault = None;
                self.give_back();
                load_current(&self.tx, &self.loads);
            }
            // The music video's own sound, which YouTube turned out to refuse for good
            // (see `youtube::gone_now`): the song's own audio in its place, in the same
            // start, never a song failed while it could still play. (`video::voice`
            // passes that video by from now on.)
            youtube::Event::Failed(e) if s.voice.as_ref().is_some_and(|(uri, id, _)| youtube::gone_now(id) && s.current().is_some_and(|t| t.uri == *uri)) => {
                crate::trace("audio: the music video's own sound is gone for good: the song's own plays");
                // (Said once, as when its picture finds it gone: see `video::tell_gone`.)
                if let Some((_, id, _)) = s.voice.take() {
                    crate::video::tell_gone(&id, &e);
                }
                drop(s);
                self.yt = None;
                let _ = self.tx.send(Cmd::LoadCurrent(self.loads.load(Ordering::SeqCst)));
            }
            youtube::Event::Failed(e) => {
                drop(s);
                self.song_failed(e);
            }
        }
    }

    /// The song of the load now on couldn't be played, and `why`; whose doing it was is
    /// `fault` (see `resilience`), which the breakers are told.
    ///
    /// One the listener started stays as the song the first time, failed, saying why,
    /// theirs to try again or skip. Failing again with no song played between, it is
    /// moved on from after a beat (`resilience::BEAT`), saying so, and a press
    /// meanwhile wins: gone for good, it says its own reason and is kept out of what
    /// plays by itself; not answering, `resilience::MOVING_ON`. Listening along, it
    /// stays: a guest never moves by itself.
    ///
    /// One that came up by itself is passed over for the next that plays (`go_on`).
    fn song_failed(&mut self, why: String) {
        use crate::resilience::Fault;
        self.waiting = None;
        self.yt = None;
        let failure = self.fault.take().unwrap_or(crate::resilience::Failure::OWN);
        let trial = self.trial.take().map(|(_, _, token)| token);
        let n = self.loads.load(Ordering::SeqCst);
        let state = self.state.clone();
        let mut s = state.locked();
        let Some(track) = s.current().cloned() else {
            (s.playing, s.loading, s.error, s.failed, s.slow) = (false, false, Some(why), true, None);
            return;
        };
        if why == youtube::ONLY_TAKES || why == youtube::NO_SOUND_COPY {
            crate::standin::nobody_has(&track.uri);
        }
        let following = crate::along::listening_along();
        let outcome = crate::resilience::failed(&track.uri, failure, !self.listener, trial);
        // A file of this PC's that isn't there, come up by itself: kept out for the
        // session (one in a list under Repeat failed again every lap). Pressed, it is
        // the listener's to try: found again, it plays and is let back in.
        if !self.listener && failure.provider.is_none() && crate::local::is_local(&track.uri) && crate::local::quick(&track.uri).is_none() {
            crate::resilience::quarantine(&track.uri);
        }
        // (One kept out is not fetched ahead either: see `youtube::keep_out`.)
        if crate::resilience::quarantined(&track.uri)
            && let Some((_, Some(source))) = self.waited_on.as_ref().filter(|(of, _)| *of == n)
        {
            youtube::keep_out(&youtube::key_of(source));
        }
        // (Its service not answering, it waits its turn: played once it answers again.)
        let unanswered = matches!(failure.fault, Fault::Passing | Fault::Held) && failure.provider.is_some_and(crate::resilience::down);
        if unanswered && !s.bridging() && !following {
            if let Some(i) = s.index {
                s.owe(i);
            }
        }
        if self.listener {
            // "A second time": the same song, no song played between, and within
            // `resilience::SECOND_FAILURE_WITHIN_MS` of the first.
            let now = crate::resilience::now_ms();
            let second = self.struck.as_ref().is_some_and(|(uri, at)| *uri == track.uri && now.saturating_sub(*at) < crate::resilience::SECOND_FAILURE_WITHIN_MS);
            if !second {
                self.struck = Some((track.uri, now));
                stopped(&mut s, why, true);
                return;
            }
            self.struck = None;
            if failure.fault == Fault::Gone {
                crate::resilience::quarantine(&track.uri);
            }
            let words = match failure.fault {
                Fault::Passing | Fault::Held if !following && !s.coming(1).is_empty() => crate::resilience::MOVING_ON.to_owned(),
                Fault::Passing | Fault::Held => crate::resilience::NOT_RESPONDING.to_owned(),
                _ => why,
            };
            crate::trace(&format!("player: \"{}\" couldn't be played a second time ({words})", track.name));
            stopped(&mut s, words, false);
            drop(s);
            if !following {
                let tx = self.tx.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(crate::resilience::BEAT).await;
                    let _ = tx.send(Cmd::MoveOn(n));
                });
            }
            return;
        }
        if following {
            stopped(&mut s, why, true);
            return;
        }
        // (Failing one after another with nothing of a service's to hold it against,
        // this PC's own trouble (no speakers, say): not run through to the queue's end.)
        if outcome.runaway && failure.provider.is_none() {
            stopped(&mut s, why, true);
            return;
        }
        // (Never asked for, or turned away at once: not on to another held the same.)
        let held = matches!(failure.fault, Fault::Refused | Fault::Held | Fault::Offline);
        self.go_on(s, Some((track.name, why)), held);
    }

    /// The queue goes on by itself from the song now on, which couldn't be played
    /// (`passed`: its name and why, said for a moment over the next): to the next that
    /// plays; with none, the queue waiting on a service that isn't answering, to a
    /// song of this PC's meanwhile (`wait_out`); else it stays, saying why.
    ///
    /// `held`: the song was never asked for, or was turned away at once (its service
    /// limits noobify or isn't answering, this PC is offline). The next is then only
    /// one that plays now (`State::advance_held`): a queue of songs all held the same
    /// was gone round and round, each turned away in turn, without end under Repeat.
    fn go_on(&mut self, mut s: std::sync::MutexGuard<'_, State>, passed: Option<(String, String)>, held: bool) {
        if if held { s.advance_held() } else { s.advance_past_cut() } {
            drop(s);
            let n = self.loads.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some((name, why)) = passed {
                crate::trace(&format!("player: \"{name}\" couldn't be played ({why}); on to the next"));
                self.say_for_a_moment(n, skipped_words(&name, &why));
            }
            let _ = self.tx.send(Cmd::LoadCurrent(n));
            return;
        }
        let why = passed.map(|(_, why)| why);
        if !self.wait_out(s, why.clone()) {
            let mut s = self.state.locked();
            match why {
                Some(why) => stopped(&mut s, why, true),
                // (Nowhere to move on to after the beat: it stays, theirs to try again.)
                None => s.going.retired = false,
            }
        }
    }

    /// Says `said` over the song of load `n` for a moment (`NOTICE_FOR`).
    fn say_for_a_moment(&mut self, n: u64, said: String) {
        self.notice = Some((n, said.clone()));
        // Taken back after a moment, if it is still what is said.
        let (state, notify) = (self.state.clone(), self.notify.clone());
        tokio::spawn(async move {
            tokio::time::sleep(NOTICE_FOR).await;
            let mut s = state.locked();
            if !s.failed && s.error.as_deref() == Some(said.as_str()) {
                s.error = None;
                drop(s);
                notify();
            }
        });
    }

    /// Nothing of the queue's plays now. Where that is for a service that isn't
    /// answering (never while `net` says this PC is offline: that is said as offline,
    /// and has its own way on), the music doesn't stop: a song of this PC's plays
    /// meanwhile (a file here, or a saved song in the bank), the queue staying where it
    /// is, until the service's trial is due. With none on this PC, the song waits,
    /// saying so (`why`, when it failed), and is tried again by itself then (`park`).
    /// Not in a listening party or a room, either side: everyone there hears the
    /// host's queue. Whether it took over (else the caller ends or stops as before).
    fn wait_out(&mut self, s: std::sync::MutexGuard<'_, State>, why: Option<String>) -> bool {
        if !crate::net::up() || !s.stalled() || crate::along::listening_along() {
            return false;
        }
        // In a party started here, or with anyone listening along, no song of this
        // PC's plays in the queue's place: everyone there hears the host's queue. The
        // queue's song waits, saying so plainly, and is tried again by itself as its
        // breaker's trial comes due (`park`), starting again once one works.
        let hosting = crate::along::party_on();
        let (recent, n) = (s.going.bridged.clone(), self.loads.load(Ordering::SeqCst));
        // (Looked for with the state let go: the files here may be many.)
        drop(s);
        let songs = if hosting { Vec::new() } else { bridge_songs() };
        let mut s = self.state.locked();
        if self.loads.load(Ordering::SeqCst) != n {
            return true; // the listener asked for something else meanwhile
        }
        let roll = s.roll();
        match crate::resilience::bridge_pick(&songs, |t| t.uri.as_str(), &recent, roll) {
            Some(t) => {
                crate::trace(&format!("player: nothing of the queue's plays now; {} plays meanwhile", t.uri));
                s.bridge(t.clone());
                drop(s);
                youtube::notice(crate::resilience::bridge_words());
                load_current(&self.tx, &self.loads);
            }
            None => {
                let words = why.filter(|_| !hosting).unwrap_or_else(|| crate::resilience::parked_words().to_owned());
                stopped(&mut s, words, true);
                drop(s);
                self.park(n);
            }
        }
        true
    }

    /// The song of load `n` waits for a service that isn't answering, nothing else to
    /// play meanwhile: looked at again once its trial is due (`Cmd::MoveOn`).
    fn park(&mut self, n: u64) {
        let wait = crate::resilience::due_in().unwrap_or(std::time::Duration::from_secs(30)) + std::time::Duration::from_millis(250);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(wait).await;
            let _ = tx.send(Cmd::MoveOn(n));
        });
    }

    /// `Cmd::MoveOn`: the song of load `n` failed and still is the song (no press since,
    /// which would be another load): the queue goes on from it by itself.
    fn move_on(&mut self, n: u64) {
        if n != self.loads.load(Ordering::SeqCst) || crate::along::listening_along() {
            return;
        }
        let state = self.state.clone();
        let s = state.locked();
        if !s.failed {
            return;
        }
        (self.listener, self.struck) = (false, None);
        self.go_on(s, None, false);
        (self.notify)();
    }

    /// While a song of this PC's plays in place of the queue's, the trial of a service
    /// that wasn't answering is made behind it, never as a song started in silence:
    /// the first song the queue waits on whose breaker is due is fetched into the bank
    /// as that trial (one token, one unit of YouTube's hour where it is YouTube's, as
    /// a song started as the trial takes), within the time a song may take to start.
    ///
    /// Arrived, the breaker closes and the song plays, from the bank and with nothing
    /// more asked, when the song of this PC's ends (`trial_done`). Failed, the next wait
    /// is set and the songs of this PC's play on. A song picked by hand meanwhile
    /// cancels it and wins (`begin`).
    ///
    /// Not listening along, nor with a party on (no song of this PC's plays there).
    /// Nor when nothing can be fetched into the bank now (its drive is away, or it is
    /// being moved): the trial is then the song's own start, as it is with no song of
    /// this PC's to play, and may be heard as a wait while it is tried.
    fn trial_ahead(&mut self) {
        // (The bank looked at before the trial is taken: one that can't be kept would
        // spend a check of the hour's for nothing.)
        if self.ahead_trial.is_some() || crate::along::listening_along() || crate::along::party_on() || !youtube::bank_has_room() {
            return;
        }
        // (In tests, only where one says so, with its own answer for the download.)
        #[cfg(test)]
        if !TRIAL_AHEAD_HERE.with(|here| here.get()) {
            return;
        }
        let n = self.loads.load(Ordering::SeqCst);
        let state = self.state.clone();
        let mut s = state.locked();
        if !s.bridging() {
            return;
        }
        let due = s.waiting_due();
        drop(s);
        let taken = due.and_then(|(tag, track)| {
            let source = self.source_now(&track)?;
            let provider = youtube::asked_of(&source)?;
            match crate::resilience::admit(provider) {
                crate::resilience::Admit::Trial(token) => Some((tag, track, source, provider, token)),
                _ => None,
            }
        });
        let Some((tag, track, source, provider, token)) = taken else {
            // None due (or nothing left to spend on one): looked at again when one is.
            self.trial_ahead_later(n);
            return;
        };
        crate::trace(&format!("player: {} is tried behind the song playing, as {}'s trial", track.uri, provider.name()));
        let stop = Arc::new(AtomicBool::new(false));
        self.ahead_trial = Some(TrialAhead { provider, token, tag, uri: track.uri, stop: stop.clone() });
        let tx = self.tx.clone();
        crate::pool::spawn(move || {
            let came = youtube::bank_as_trial(&source, youtube::TRIAL_MOST, &stop, &|| {
                let _ = tx.send(Cmd::TrialBeat(token));
            });
            let _ = tx.send(Cmd::TrialDone(token, came));
        });
    }

    /// Whether the trial out behind a song of this PC's still has its reason: a song
    /// of this PC's plays in place of the queue's, the queue still waits on the
    /// trial's song (not cleared, not taken out), no party is on and no one is
    /// listened along with.
    fn trial_wanted(&self) -> bool {
        let Some(ahead) = self.ahead_trial.as_ref() else { return false };
        let s = self.state.locked();
        s.bridging() && s.waits_on(ahead.tag, &ahead.uri) && !crate::along::listening_along() && !crate::along::party_on()
    }

    /// `Cmd::TrialBeat`: the trial `token` is still coming, says the one fetching it,
    /// now and then; or (0) the queue was changed. Its reason gone meanwhile, it is
    /// cancelled and its token given back (`ahead_cancel`): what it brings later
    /// changes nothing. Else its token is kept, by this holder alone: one whose holder
    /// has gone is taken back after `resilience::TRIAL_MOST_MS`.
    fn trial_beat(&mut self, token: u64) {
        let Some(ahead) = self.ahead_trial.as_ref() else { return };
        if !self.trial_wanted() {
            crate::trace(&format!("player: {} is no longer waited for; its trial is given back", ahead.uri));
            self.ahead_cancel();
        } else if ahead.token == token {
            crate::resilience::keep(ahead.provider, token);
        }
    }

    /// `Cmd::BridgeNext`: Next, while a song of this PC's plays in place of the
    /// queue's and nothing of the queue's plays. On to another song of this PC's; with
    /// one only, that one from its start (Next that did nothing looked broken, and
    /// this is what Next does in a queue of one song). The trial behind it goes on:
    /// its song is still owed.
    fn bridge_next(&mut self) {
        let state = self.state.clone();
        let s = state.locked();
        if !s.bridging() {
            return;
        }
        self.wait_out(s, None);
        (self.notify)();
    }

    /// `trial_ahead` again for the load `n` once the first open breaker's trial is due,
    /// if that is still to come: once a call, and only for a wait that is one.
    fn trial_ahead_later(&mut self, n: u64) {
        let Some(wait) = crate::resilience::due_in().filter(|wait| !wait.is_zero()) else { return };
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(wait + std::time::Duration::from_millis(250)).await;
            let _ = tx.send(Cmd::TrialAhead(n));
        });
    }

    /// `Cmd::TrialDone`: what became of the trial with `token`, made behind a song of
    /// this PC's (`trial_ahead`). One cancelled since (a song picked by hand, the
    /// player gone) says nothing any more.
    fn trial_done(&mut self, token: u64, came: youtube::Tried) {
        let Some(ahead) = self.ahead_trial.take_if(|ahead| ahead.token == token) else { return };
        let n = self.loads.load(Ordering::SeqCst);
        match came {
            youtube::Tried::Came => {
                crate::resilience::answered(ahead.provider, ahead.token);
                crate::trace(&format!("player: {} came; it plays when the song playing ends", ahead.uri));
                // (Nothing playing any more, the queue's song waiting: on to it now.
                // Never while a song is paused: that one is not `failed`.)
                if self.state.locked().failed {
                    self.move_on(n);
                }
            }
            youtube::Tried::Failed(failure, why) => {
                crate::trace(&format!("player: {} didn't come as {}'s trial ({why}); the songs here play on", ahead.uri, ahead.provider.name()));
                crate::resilience::failed(&ahead.uri, failure, true, Some(ahead.token));
                // (However the board took it, the token is no longer out.)
                crate::resilience::release(ahead.provider, ahead.token);
                self.trial_ahead_later(n);
            }
            // (Nothing was learnt of the service: given back, counting neither way.)
            youtube::Tried::Unsaid(why) => {
                crate::trace(&format!("player: {}'s trial said nothing of {} ({why}); given back", ahead.uri, ahead.provider.name()));
                crate::resilience::release(ahead.provider, ahead.token);
                self.trial_ahead_later(n);
            }
        }
        (self.notify)();
    }

    /// `Cmd::EndBridge`: a party began here while a song of this PC's played in place
    /// of the queue's, or (`guest`) this noobify began listening along. The trial out
    /// behind it is cancelled and given back, and the song stops.
    ///
    /// A party: the queue's own song is the song again, the next that plays now is
    /// started, or the queue waits as a host's does (`wait_out`). A guest: nothing is
    /// started here, whatever the room plays (nothing, or paused, too): the room says
    /// what plays from now on.
    fn end_bridge(&mut self, guest: bool) {
        self.ahead_cancel();
        let state = self.state.clone();
        let mut s = state.locked();
        if s.going.bridge.take().is_none() {
            return;
        }
        crate::trace(if guest { "player: listening along now; the song played while the queue waited ends" } else { "player: a party began; the song played while the queue waited ends" });
        self.crossfade_cancel();
        self.yt = None;
        self.waiting = None;
        (s.playing, s.loading) = (false, false);
        if guest {
            drop(s);
            (self.notify)();
            return;
        }
        self.go_on(s, None, true);
        let mut s = state.locked();
        if !s.loading && !s.failed {
            let words = crate::resilience::parked_words().to_owned();
            stopped(&mut s, words, true);
        }
        drop(s);
        (self.notify)();
    }

    /// A song started: autoplay's songs to come topped up, and a batch asked for when
    /// those waiting are used up (see `State::autoplay_start`).
    async fn top_up(&mut self) {
        let (on, alone) = (autoplay_on(), alone());
        let (ask, said) = {
            let mut s = self.state.locked();
            let ask = s.autoplay_start(on, alone, clock_ms(), &crate::dig::unwanted);
            (ask, s.autoplay_said())
        };
        // (With `--trace`, to count what autoplay asks as songs play.)
        crate::trace(&format!("autoplay: song started; {said}{}", if ask.is_some() { "; asking for more" } else { "" }));
        if let Some(ask) = ask {
            self.ask_picks(ask).await;
        }
    }

    /// Asks for a batch of songs to follow `ask.seed`, in the background; its answer
    /// goes to `State::autoplay_answer`, always (nothing at all, if the asking failed),
    /// so a batch is never thought on its way for good.
    async fn ask_picks(&mut self, ask: crate::autoplay::Ask) {
        let cur = ask.seed.clone();
        // Spotify's station for its own songs; it can answer with nothing, and a song
        // of the listener's own has none, so the catalogue's neighbours carry on either
        // way (see `dig::radio`).
        // Offline (see `net`), songs on this PC alone, like this one (`dig::from_this_pc`).
        let offline = !crate::net::may(crate::net::Turn::Autoplay);
        // (Its station is read on the worker too, not in the loop: see `aside`.)
        let station = match cur.uri.starts_with("spotify:track:") && !offline {
            // (Not waited on while Spotify can't be reached; the session alone, no player:
            // see `connect_session_for_song`.)
            true => self.connect_session_for_song().await.ok().map(|session| (session, tokio::runtime::Handle::current())),
            false => None,
        };
        // YouTube's answer takes a few seconds; the player must stay responsive.
        let (state, notify, tx) = (self.state.clone(), self.notify.clone(), self.tx.clone());
        let session_intent = state.locked().list_intent_for(&cur);
        crate::pool::spawn(move || {
            let now = crate::now_secs();
            let remix_score = crate::taste::upload_class_score("upload:remix", now);
            let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if offline {
                    return crate::dig::from_this_pc(&cur);
                }
                let spotify = station.map_or_else(Vec::new, |(session, runtime)| runtime.block_on(async { tokio::time::timeout(META_WITHIN, Self::radio(&session, &cur.uri)).await }).ok().and_then(Result::ok).unwrap_or_default());
                let similar = crate::dig::similar_for(&cur, |_| spotify);
                // The listener's share of YouTube and SoundCloud uploads, tailored to session intent,
                // at no player check (see `blend`). Only uploads are gated here; official catalog
                // records from `dig::radio` (including official remixes) are never stripped.
                let mut list = crate::blend::blend_with_intent(&cur, crate::dig::radio(&cur, similar), crate::blend::Surface::Autoplay, session_intent, &|_| false);
                filter_autoplay_uploads(&mut list, session_intent, remix_score);
                list
            }))
            .unwrap_or_default();
            // (Asked before the player's state is locked: see `along::share_playing`.)
            let (on, alone) = (autoplay_on(), alone());
            let came = found.len();
            let gated = !picks_open(&ask.seed.uri);
            // Smart shuffle's: judged against the list before they are mixed in (read
            // from what is kept here only).
            let list = alone
                .then(|| {
                    let s = state.locked();
                    s.smart().then(|| (s.list_artists(), s.list_intent_for(&cur), s.list_is_upload_heavy()))
                })
                .flatten();
            let fit = list.map(|(artists, intent, upload_heavy)| crate::shuffle::judge(&found, &artists, intent, upload_heavy, now));
            let (again, said, held) = {
                let mut s = state.locked();
                s.smart.remix_score = remix_score;
                if let Some(fit) = fit {
                    s.note_fit(fit);
                }
                let again = s.autoplay_answer(&ask, found, gated, on, alone, clock_ms(), &crate::dig::unwanted);
                (again, s.autoplay_said(), s.picks.held_back())
            };
            crate::trace(&format!("autoplay: {came} songs came for {}{}; {said}", ask.seed.uri, if gated && came == 0 { " (couldn't ask: limited)" } else { "" }));
            notify();
            if let Some(again) = again {
                let _ = tx.send(Cmd::Picks(again));
            }
            if !held {
                return;
            }
            // Couldn't be asked: asked again once it can be, unless it isn't wanted by then.
            loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let (on, alone, open) = (autoplay_on(), self::alone(), picks_open(&ask.seed.uri));
                match state.locked().autoplay_retry(on, alone, open, clock_ms()) {
                    crate::autoplay::Retry::Wait => continue,
                    crate::autoplay::Retry::Gone => break,
                    crate::autoplay::Retry::Ask(again) => {
                        crate::trace(&format!("autoplay: asking again for {}, which couldn't be asked", again.seed.uri));
                        let _ = tx.send(Cmd::Picks(again));
                        break;
                    }
                }
            }
        });
    }

    /// An artist as the session describes one.
    async fn told(session: &Session, id: &str) -> Result<librespot_metadata::Artist, String> {
        let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).map_err(|e| e.to_string())?;
        librespot_metadata::Artist::get(session, &uri).await.map_err(|e| e.to_string())
    }

    /// Answers `reply` with what `ask` reads through the session, on a task of its own
    /// rather than in the loop, given as long as the asker waits for it (`META_WITHIN`).
    /// Not even connecting is waited for here (see `with_session`).
    fn aside<T: Send + 'static, F: Future<Output = Result<T, String>> + Send + 'static>(&mut self, reply: std::sync::mpsc::Sender<Result<T, String>>, ask: impl FnOnce(Session) -> F + Send + 'static) {
        self.with_session(Box::new(move |session| match session {
            Ok(session) => {
                let job = ask(session);
                tokio::spawn(async move {
                    let got = tokio::time::timeout(META_WITHIN, job).await.unwrap_or_else(|_| Err("Spotify did not answer".to_owned()));
                    let _ = reply.send(got);
                });
            }
            Err(e) => {
                let _ = reply.send(Err(e));
            }
        }));
    }

    /// An artist read through the playback session: the picture, the most played songs
    /// and every release by id (Spotify's Web API no longer gives these to apps like
    /// this one). The releases are only listed here; `albums` looks them up.
    async fn artist(session: Session, id: &str) -> Result<Artist, String> {
        use librespot_metadata::artist::ActivityPeriod;
        let artist = Self::told(&session, id).await?;
        let top: Vec<SpotifyUri> = artist.top_tracks.for_country(&session.country()).0.into_iter().take(10).collect();
        let since = artist.activity_periods.0.iter().map(|p| match p {
            ActivityPeriod::Decade(decade) => *decade,
            ActivityPeriod::Timespan { start_year, .. } => *start_year,
        });
        Ok(Artist {
            name: artist.name.clone(),
            portrait: portrait(&artist, i32::MAX),
            since: since.min(),
            groups: [listed(&artist.albums), listed(&artist.singles), listed(&artist.compilations), listed(&artist.appears_on_albums)],
            related: artist.related.0.iter().filter_map(|a| Some((a.id.to_id().ok()?, a.name.clone()))).collect(),
            top: tracks_of(&session, &top).await,
        })
    }

    /// The artists listened to alongside this one, with their pictures. `named` is
    /// what the artist's own entry lists. Spotify no longer fills that in; the
    /// artist's radio station is built from them, so the other artists on it stand
    /// in for that list.
    async fn similar(session: Session, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        let mut similar = named;
        if similar.is_empty() {
            for t in Self::radio(&session, &format!("spotify:artist:{id}")).await.unwrap_or_default() {
                if !t.artist_id.is_empty() && t.artist_id != id && !similar.iter().any(|s| s.1 == t.artists) {
                    similar.push((t.artist_id, t.artists));
                }
            }
        }
        // They come as names only; their pictures are looked up together.
        let mut jobs = tokio::task::JoinSet::new();
        for (i, (id, name)) in similar.into_iter().take(12).enumerate() {
            let session = session.clone();
            jobs.spawn(async move {
                let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).ok()?;
                let art = librespot_metadata::Artist::get(&session, &uri).await.ok().and_then(|a| portrait(&a, 400));
                Some((i, Card { id, name, sub: "Artist".into(), art, ..Default::default() }))
            });
        }
        let mut related: Vec<(usize, Card)> = jobs.join_all().await.into_iter().flatten().collect();
        related.sort_by_key(|r| r.0);
        Ok(related.into_iter().map(|r| r.1).collect())
    }

    /// These releases with their names and covers, in the order asked for. Under its
    /// name each says when it came out and what it is, as on an artist's page; with
    /// `by`, who made it instead.
    async fn albums(session: Session, ids: &[String], by: bool) -> Result<Vec<Card>, String> {
        use librespot_metadata::album::AlbumType;
        let mut jobs = tokio::task::JoinSet::new();
        for (i, id) in ids.iter().cloned().enumerate() {
            let session = session.clone();
            jobs.spawn(async move {
                let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}")).ok()?;
                let album = librespot_metadata::Album::get(&session, &uri).await.ok()?;
                let cover = album.covers.0.iter().chain(album.cover_group.0.iter()).max_by_key(|im| im.width.min(320))?;
                // Spotify files an EP as a single; its own apps call a single of four
                // songs or more an EP, and so does this.
                let what = match album.album_type {
                    AlbumType::EP => "EP",
                    AlbumType::SINGLE if album.tracks().count() >= 4 => "EP",
                    AlbumType::SINGLE => "Single",
                    AlbumType::COMPILATION => "Compilation",
                    AlbumType::ALBUM => "Album",
                    AlbumType::AUDIOBOOK => "Audiobook",
                    AlbumType::PODCAST => "Podcast",
                };
                let sub = match by {
                    true => album.artists.0.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                    false => format!("{:04} · {what}", album.date.year()),
                };
                let date = format!("{:04}-{:02}-{:02}", album.date.year(), album.date.month() as u8, album.date.day());
                let by = album.artists.0.iter().map(|a| (a.name.clone(), a.id.to_id().unwrap_or_default())).collect();
                Some((i, Card { id, name: album.name.clone(), sub, art: Some(format!("https://i.scdn.co/image/{}", cover.id.to_base16().ok()?)), date, by, added: 0, explicit: false }))
            });
        }
        let mut cards: Vec<(usize, Card)> = jobs.join_all().await.into_iter().flatten().collect();
        cards.sort_by_key(|c| c.0);
        Ok(cards.into_iter().map(|c| c.1).collect())
    }

    /// An artist's latest albums and singles (`most` of each), newest first, each
    /// saying who made it.
    async fn releases(session: Session, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let artist = Self::told(&session, id).await?;
        let ids: Vec<String> = [&artist.albums, &artist.singles].into_iter().flat_map(|group| listed(group).into_iter().take(most)).collect();
        let mut cards = Self::albums(session, &ids, true).await?;
        cards.sort_by(|a, b| b.date.cmp(&a.date));
        cards.dedup_by(|a, b| a.id == b.id);
        Ok(cards)
    }

    /// An album and its songs through the playback session, for when the Web API refuses.
    async fn album(session: Session, id: &str) -> Result<Album, String> {
        use librespot_metadata::Metadata;
        let uri = SpotifyUri::from_uri(&format!("spotify:album:{id}")).map_err(|e| e.to_string())?;
        let album = librespot_metadata::Album::get(&session, &uri).await.map_err(|e| e.to_string())?;
        let uris: Vec<SpotifyUri> = album.tracks().cloned().collect();
        let tracks = tracks_of(&session, &uris).await;
        let card = Card {
            id: id.to_owned(),
            name: album.name.clone(),
            sub: album.artists.0.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
            art: tracks.first().and_then(|t| t.art_big.clone()),
            date: format!("{:04}", album.date.year()),
            by: album.artists.0.iter().map(|a| (a.name.clone(), a.id.to_id().unwrap_or_default())).collect(),
            added: 0,
            explicit: false,
        };
        Ok(Album { card, tracks })
    }

    async fn radio(session: &Session, uri: &str) -> Result<Vec<Track>, String> {
        let bytes = session
            .spclient()
            .get_apollo_station("tracks", uri, Some(50), Vec::new(), false)
            .await
            .map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        let id = |v: &serde_json::Value| v.as_str().and_then(|u| u.rsplit(':').next()).unwrap_or_default().to_owned();
        // Covers arrive as `spotify:image:<id>`; the id's prefix selects the size.
        let image = |v: &serde_json::Value, size: &str| {
            let hex = v.as_str()?.strip_prefix("spotify:image:")?;
            Some(format!("https://i.scdn.co/image/{}", hex.replacen("ab67616d0000b273", size, 1)))
        };
        // An answer with no songs in it says what it held instead, for the log: Spotify
        // has answered so with a station of nothing.
        let listed = v["tracks"].as_array().map_or(0, Vec::len);
        if listed == 0 {
            let keys: Vec<&str> = v.as_object().map(|o| o.keys().map(String::as_str).collect()).unwrap_or_default();
            return Err(format!("Spotify's station had no songs (it held: {})", keys.join(", ")));
        }
        Ok(v["tracks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let m = &t["metadata"];
                let uri = t["uri"].as_str().filter(|u| u.starts_with("spotify:track:"))?;
                let artist = (text(&m["artist_name"]), id(&m["artist_uri"]));
                Some(Track {
                    uri: uri.to_owned(),
                    name: text(&m["title"]),
                    artists: artist.0.clone(),
                    artist_id: artist.1.clone(),
                    credits: vec![artist],
                    album: text(&m["album_title"]),
                    album_id: id(&t["album_uri"]),
                    art: image(&m["image_url"], "ab67616d00004851"),
                    art_big: image(&m["image_url"], "ab67616d00001e02"),
                    duration_ms: 0, // filled in when the track starts playing
                    uploader: String::new(),
                    channel: String::new(),
                    added_at: 0,
                    from: None,
                    // (A station doesn't say.)
                    disc: None,
                    explicit: false,
                    clean: false,
                })
            })
            .collect())
    }

}

/// Full details for a list of Spotify songs, kept in order. Each song is a request of
/// its own, so many are asked for at once.
/// The ids of an artist's releases of one kind, in Spotify's order: their own
/// newest first, the records of others they appear on best known first.
fn listed(group: &librespot_metadata::artist::AlbumGroups) -> Vec<String> {
    let mut ids: Vec<String> = group.current_releases().filter_map(|uri| uri.to_id().ok()).collect();
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    ids
}

/// An artist's own picture: the largest there is, up to `most` pixels wide.
fn portrait(artist: &librespot_metadata::Artist, most: i32) -> Option<String> {
    let pick = artist.portraits.0.iter().chain(artist.portrait_group.0.iter()).max_by_key(|im| im.width.min(most))?;
    Some(format!("https://i.scdn.co/image/{}", pick.id.to_base16().ok()?))
}

pub(crate) async fn tracks_of(session: &Session, uris: &[SpotifyUri]) -> Vec<Track> {
    tracks_or_gaps(session, uris).await.into_iter().filter(|t| !t.unloaded()).collect()
}

/// As `tracks_of`, but a song Spotify would not describe stays in its place as a
/// gap (see `Track::unloaded`), for lists that must show all they hold.
///
/// Songs looked up before come from what was kept; only the others are asked for, a
/// few at a time across all callers (see `LOOKUPS`), each given a while to answer.
/// The ones that fail are asked again twice, more slowly, before they are left as
/// gaps: a burst can be turned away for a moment, and that is no reason to lose them.
pub(crate) async fn tracks_or_gaps(session: &Session, uris: &[SpotifyUri]) -> Vec<Track> {
    let keys: Vec<String> = uris.iter().map(|u| u.to_uri().unwrap_or_default()).collect();
    let mut have: Vec<Option<Track>> = with_known(|known| keys.iter().map(|k| known.get(k).cloned()).collect());
    let mut found = Vec::new();
    for (pass, pause) in [(0, 0u64), (1, 1500), (2, 5000)] {
        let missing: Vec<usize> = (0..uris.len()).filter(|&i| have[i].is_none()).collect();
        if missing.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(pause)).await;
        let mut jobs = tokio::task::JoinSet::new();
        for i in missing {
            let (session, uri) = (session.clone(), uris[i].clone());
            jobs.spawn(async move {
                let _turn = LOOKUPS.acquire().await;
                lookup_turn().await;
                let asked = tokio::time::timeout(std::time::Duration::from_secs(15), librespot_metadata::Track::get(&session, &uri));
                (i, asked.await.ok().and_then(|t| t.ok()))
            });
        }
        for (i, t) in jobs.join_all().await {
            if let Some(t) = t {
                let track = track_from(&t);
                found.push((keys[i].clone(), track.clone()));
                have[i] = Some(track);
            }
        }
        if pass == 2 {
            let left = have.iter().filter(|t| t.is_none()).count();
            if left > 0 {
                log::warn!("spotify would not describe {left} of {} songs", uris.len());
            }
        }
    }
    keep_known(found);
    have.into_iter().zip(keys).map(|(t, uri)| t.unwrap_or(Track { uri, ..Default::default() })).collect()
}

/// How many songs are asked of Spotify at once, by everything together: the liked
/// songs being filled in behind and a playlist being opened share these, and leave
/// the playback session room for the music itself.
static LOOKUPS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(16);

/// librespot lets a session ask Spotify's servers `SPOTIFY_BUCKET` times at once, then
/// `SPOTIFY_REFILL_PER_SEC` a second (vendor/librespot-core http_client.rs), and what is
/// over is turned away at once, the music's own asks too: a song asked for then is
/// refused. Songs looked up go at `LOOKUP_PER_SEC` after a burst of `LOOKUP_BURST`, well
/// under that, so most of it (`PLAYBACK_RESERVE`) is always left for the music.
#[cfg(any(test, feature = "e2e"))]
pub(crate) const SPOTIFY_BUCKET: f64 = 300.0;
#[cfg(any(test, feature = "e2e"))]
pub(crate) const SPOTIFY_REFILL_PER_SEC: f64 = 10.0;
pub(crate) const LOOKUP_BURST: f64 = 100.0;
pub(crate) const LOOKUP_PER_SEC: f64 = 6.0;
/// The share of librespot's allowance songs looked up never take (at least 40%).
#[cfg(any(test, feature = "e2e"))]
pub(crate) const PLAYBACK_RESERVE: f64 = 0.4;

/// A token bucket: `burst` at once, `per_sec` after.
pub(crate) struct Bucket {
    burst: f64,
    per_sec: f64,
    tokens: f64,
    at: Instant,
}

impl Bucket {
    pub(crate) fn new(burst: f64, per_sec: f64, now: Instant) -> Self {
        Self { burst, per_sec, tokens: burst, at: now }
    }

    fn refill(&mut self, now: Instant) {
        let gained = now.saturating_duration_since(self.at).as_secs_f64() * self.per_sec;
        self.tokens = (self.tokens + gained).min(self.burst);
        self.at = self.at.max(now);
    }

    /// Takes one, if there is one; else how long until there is.
    pub(crate) fn take(&mut self, now: Instant) -> Result<(), std::time::Duration> {
        self.refill(now);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            Err(std::time::Duration::from_secs_f64((1.0 - self.tokens) / self.per_sec))
        }
    }

    /// How many are left now.
    #[cfg(any(test, feature = "e2e"))]
    pub(crate) fn left(&mut self, now: Instant) -> f64 {
        self.refill(now);
        self.tokens
    }
}

/// The pace songs are looked up at (see `SPOTIFY_BUCKET`).
static LOOKUP_PACE: Mutex<Option<Bucket>> = Mutex::new(None);

/// Waits until a song may be looked up: while a song is getting ready to be heard,
/// not at all (see `jobs::foreground_loading`; for at most `LIMIT`, as the player gives
/// up on it then anyway), then at `LOOKUP_PER_SEC`.
pub(crate) async fn lookup_turn() {
    let began = Instant::now();
    let step = std::time::Duration::from_millis(100);
    loop {
        // (Seen again while waiting for a turn: a song started meanwhile comes first.)
        while crate::jobs::foreground_loading() && began.elapsed() < LIMIT {
            tokio::time::sleep(step).await;
        }
        let wait = LOOKUP_PACE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| Bucket::new(LOOKUP_BURST, LOOKUP_PER_SEC, Instant::now())).take(Instant::now());
        match wait {
            Ok(()) => return,
            Err(wait) => tokio::time::sleep(wait.min(step)).await,
        }
    }
}

/// Of these songs, the Spotify ones looked up before, as they were, in order; the
/// others left out. Asks nothing.
pub(crate) fn known_tracks(uris: &[String]) -> Vec<Track> {
    with_known(|known| uris.iter().filter_map(|u| known.get(u).cloned()).collect())
}

/// Of these songs, the Spotify ones not looked up yet, each once.
pub(crate) fn unknown(uris: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    with_known(|known| uris.iter().filter(|u| u.starts_with("spotify:track:") && !known.contains_key(*u) && seen.insert(u.as_str())).cloned().collect())
}

/// A song as the playback session describes it.
fn track_from(t: &librespot_metadata::Track) -> Track {
    let image = |size: &str| {
        let hex = t.album.covers.first()?.id.to_base16().ok()?;
        Some(format!("https://i.scdn.co/image/{}", if hex.starts_with("ab67616d") { format!("{size}{}", &hex[16..]) } else { hex }))
    };
    let credits: Vec<(String, String)> = t.artists.iter().map(|a| (a.name.clone(), a.id.to_id().unwrap_or_default())).collect();
    Track {
        uri: t.id.to_uri().unwrap_or_default(),
        name: t.name.clone(),
        artists: credits.iter().map(|c| c.0.as_str()).collect::<Vec<_>>().join(", "),
        artist_id: credits.first().map(|c| c.1.clone()).unwrap_or_default(),
        album: t.album.name.clone(),
        album_id: t.album.id.to_id().unwrap_or_default(),
        art: image("ab67616d00004851"),
        art_big: image("ab67616d00001e02"),
        duration_ms: t.duration.max(0) as u32,
        disc: None,
        // (librespot's own mark, read here and nowhere else: see `Track::explicit`.)
        explicit: t.is_explicit,
        clean: !t.is_explicit,
        uploader: String::new(),
        channel: String::new(),
        added_at: 0,
        from: None,
        credits,
    }
}

/// Every Spotify song looked up so far, by uri, kept between runs: a song does not
/// change, so a playlist or the liked songs open with what is known at once, and only
/// songs new to them are asked of Spotify (a request each).
static KNOWN: Mutex<Option<std::collections::HashMap<String, Track>>> = Mutex::new(None);

/// Beside the settings, not with the pages: songs are the same whichever account is
/// signed in, so signing out keeps them.
fn known_file() -> std::path::PathBuf {
    crate::config::dir().join("spotify-songs.json")
}

fn with_known<T>(f: impl FnOnce(&mut std::collections::HashMap<String, Track>) -> T) -> T {
    let mut known = KNOWN.lock().unwrap();
    f(known.get_or_insert_with(|| std::fs::read(known_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

/// Keeps these, and writes them down a moment later (once for a burst of them).
fn keep_known(found: Vec<(String, Track)>) {
    if found.is_empty() {
        return;
    }
    with_known(|known| {
        // (Far more than any library holds; past it the list starts over.)
        if known.len() > 200_000 {
            known.clear();
        }
        known.extend(found);
    });
    // Written at most every ten seconds, from a copy: a big library's list takes a
    // moment to write, and lookups must not wait on it.
    static WRITING: AtomicBool = AtomicBool::new(false);
    if !WRITING.swap(true, Ordering::SeqCst) {
        crate::pool::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(10));
            WRITING.store(false, Ordering::SeqCst);
            let copy = with_known(|known| known.clone());
            if let Ok(json) = serde_json::to_vec(&copy) {
                let _ = crate::config::save(known_file(), json);
            }
        });
    }
}

/// The player the keys drive, and how to wake the window after one.
static HOTKEY_PLAYER: Mutex<Option<(PlayerHandle, Box<dyn Fn() + Send>)>> = Mutex::new(None);
/// The thread holding the keys, to tell when Settings change.
#[cfg(windows)]
static HOTKEY_THREAD: AtomicU32 = AtomicU32::new(0);
/// The shortcuts that work anywhere whose keys another program already holds; None
/// while the keys are being taken again after a change.
pub static TAKEN: Mutex<Option<Vec<crate::keys::Anywhere>>> = Mutex::new(Some(Vec::new()));
/// Settings are waiting for new keys: the shortcuts that work anywhere are let go
/// meanwhile, so the keys pressed reach the window.
static HELD_BACK: AtomicBool = AtomicBool::new(false);
/// A shortcut outside noobify changed the volume, for the window to take up.
pub static VOLUME_NUDGED: AtomicBool = AtomicBool::new(false);

/// Counts changes to the key settings, for the media panel to follow them.
static KEYS_GEN: AtomicU64 = AtomicU64::new(0);
/// noobify is in Windows' media panel, which then brings it the media keys.
static PANEL: AtomicBool = AtomicBool::new(false);

pub fn keys_gen() -> u64 {
    KEYS_GEN.load(Ordering::Relaxed)
}

/// In the media panel or out of it: in it, Windows brings the media keys (to the
/// player used last), so noobify stops holding them itself.
pub fn set_panel(on: bool) {
    PANEL.store(on, Ordering::Relaxed);
    retake();
}

/// Carries out a button from the media panel on the current player.
pub fn drive(act: impl FnOnce(&PlayerHandle)) {
    if let Some((player, woke)) = HOTKEY_PLAYER.locked().as_ref() {
        crate::companion_audio::here(|| act(player));
        woke();
    }
}

/// The gain for a volume slider at `v` (0 to 1), the same for every source. Squared, as
/// before, the bottom third was all but silent (10% was 40 dB down); to the power 1.5
/// it is 30 dB down there and 9 dB at half, closer to how Spotify's slider feels.
pub fn loudness(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.5)
}

/// How long one song blends into the next (s; 0: off), as Settings → Playback says
/// (`Config::crossfade_secs`).
static CROSSFADE_SECS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The longest crossfade Settings offers (s).
pub const CROSSFADE_MAX_SECS: u8 = 12;

/// Songs blend into the next over `secs` from now on (0: they don't).
pub fn set_crossfade(secs: u8) {
    let secs = secs.min(CROSSFADE_MAX_SECS);
    let before = CROSSFADE_SECS.swap(secs, Ordering::Relaxed);
    crossfade_tell(CROSSFADE_TELL.lock().unwrap().as_ref(), before, secs);
}

/// Where the player takes its commands (see `set_crossfade`), once started.
static CROSSFADE_TELL: Mutex<Option<CmdTx>> = Mutex::new(None);

/// Tells the player (`tx`, once started) the crossfade changed, `before` to `now` (s),
/// so the song playing blends by it at once; not when it didn't.
fn crossfade_tell(tx: Option<&CmdTx>, before: u8, now: u8) {
    if before != now
        && let Some(tx) = tx
    {
        let _ = tx.send(Cmd::CrossfadeChanged);
    }
}

/// The crossfade asked for (ms; 0: off).
pub fn crossfade_ms() -> u32 {
    #[cfg(test)]
    if let Some(secs) = CROSSFADE_HERE.with(|c| c.get()) {
        return secs as u32 * 1000;
    }
    CROSSFADE_SECS.load(Ordering::Relaxed) as u32 * 1000
}

#[cfg(test)]
thread_local! {
    /// Settings' crossfade as a test on this thread has it (none: as set), so tests of
    /// it don't change it under others running beside them.
    pub(crate) static CROSSFADE_HERE: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
}

/// How songs blend under Settings' crossfade (`Config::crossfade_mode`), as
/// `TransitionMode::ALL`'s place: Fade unless set. Never a hard cut (Crossfade Off is one).
static CROSSFADE_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The ways Settings' crossfade may blend, as Settings → Playback lists them.
pub const CROSSFADE_MODES: [crate::transitions::TransitionMode; 5] = {
    use crate::transitions::TransitionMode;
    [TransitionMode::Fade, TransitionMode::BassSwap, TransitionMode::Overlap, TransitionMode::Rise, TransitionMode::Auto]
};

/// A way Settings' crossfade may blend by: a hard cut (or anything else it can't) is a fade.
pub fn crossfade_mode_of(mode: crate::transitions::TransitionMode) -> crate::transitions::TransitionMode {
    if CROSSFADE_MODES.contains(&mode) { mode } else { crate::transitions::TransitionMode::Fade }
}

/// Songs blend by `mode` under Settings' crossfade from now on: the blend coming, if
/// any, is planned again by it at once (as for `set_crossfade`).
pub fn set_crossfade_mode(mode: crate::transitions::TransitionMode) {
    let before = CROSSFADE_MODE.swap(crossfade_mode_at(mode), Ordering::Relaxed);
    crossfade_tell(CROSSFADE_TELL.lock().unwrap().as_ref(), before, crossfade_mode_at(mode));
}

/// Where `mode` is kept among `CROSSFADE_MODES` (a fade's place for one it can't blend by).
fn crossfade_mode_at(mode: crate::transitions::TransitionMode) -> u8 {
    CROSSFADE_MODES.iter().position(|m| *m == crossfade_mode_of(mode)).unwrap_or(0) as u8
}

/// How songs blend under Settings' crossfade.
pub fn crossfade_mode() -> crate::transitions::TransitionMode {
    CROSSFADE_MODES.get(CROSSFADE_MODE.load(Ordering::Relaxed) as usize).copied().unwrap_or_default()
}

/// Songs shorter than this never blend (ms).
const CROSSFADE_SHORTEST_MS: u32 = 15_000;

/// How long before its blend the next song is armed to take over, on the frame the
/// blend is due (see `armed`), ms: time for its thread to wake and take the speakers.
const CROSSFADE_ARM_MS: u32 = 200;

/// Listening along, how late a blend with the room may begin and still glide (ms).
const PARTY_GLIDE_LATE_MS: u32 = 40;

/// Auto (DJ): how long before the song playing ends the next is fetched into the bank
/// (it alone, if it isn't here yet) and both are read, for their seam (ms).
const AUTO_PREP_MS: u32 = 30_000;

/// The hand-over by `plan`, looked at `pos` into the song playing: armed on its very
/// frame while that is still to come; else begun now, as late as it is (see `late`).
/// `plan`, for a song the listener jumped in past where its seam leaves it (`sought`:
/// into the end the seam trims off). They asked to hear that part, so it is played: the
/// song is left at its own end (`len`) instead, by the seam's blend there (each song at
/// its own speed) or its cut, rather than cut off a moment after the jump (see
/// `SeamPlan::late`). Any other plan, and a jump to before that, as it is.
pub(crate) fn outro(plan: SeamPlan, sought: Option<u32>, len: u32) -> SeamPlan {
    if !plan.trims || plan.end_ms >= len || !sought.is_some_and(|ms| ms > plan.end_ms) {
        return plan;
    }
    SeamPlan { due_ms: len.saturating_sub(plan.fade_ms), end_ms: len, trims: false, tempo_glide: None, ..plan }
}

pub(crate) fn armed(plan: &SeamPlan, pos: u32) -> Option<crate::output::TransitionSpec> {
    if pos < plan.due_ms {
        plan.late(plan.due_ms).map(|spec| spec.starting_at(Some(plan.due_ms)))
    } else {
        plan.late(pos)
    }
}

/// Flow shuffle, as Settings → Playback says (`Config::flow_shuffle`): on unless turned off.
static FLOW_SHUFFLE: AtomicBool = AtomicBool::new(true);

/// Flow shuffle on or off from now on (see `flow_active`): for the next order dealt.
pub fn set_flow_shuffle(on: bool) {
    FLOW_SHUFFLE.store(on, Ordering::Relaxed);
}

/// Whether Flow shuffle is on in Settings.
pub fn flow_shuffle() -> bool {
    FLOW_SHUFFLE.load(Ordering::Relaxed)
}

/// Whether a shuffled order is leaned on the songs' tempos, keys and energy (see
/// `State::flow`): Flow shuffle on (`on`), and the songs blending by Auto (DJ), as
/// `auto_between` would have it: by the list's own way (`list`: the list's Mix, as its
/// seams shuffled resolve), or with none, Settings' crossfade while on (`cfg_ms`).
pub(crate) fn flow_active(on: bool, cfg_ms: u32, cfg_mode: crate::transitions::TransitionMode, list: Option<&crate::transitions::TransitionEdge>) -> bool {
    use crate::transitions::TransitionMode;
    on && match list {
        Some(e) => e.mode == TransitionMode::Auto,
        None => cfg_ms > 0 && cfg_mode == TransitionMode::Auto,
    }
}

/// Whether the song playing hands over to the next by Auto (DJ): the seam's way (the
/// list's own, as a seam made by hand never is), or with none, Settings' crossfade's
/// while it is on (`cfg_ms`).
pub(crate) fn auto_between(seam: Option<&crate::transitions::TransitionEdge>, cfg_ms: u32) -> bool {
    use crate::transitions::TransitionMode;
    match seam {
        Some(e) => e.mode == TransitionMode::Auto,
        None => cfg_ms > 0 && crossfade_mode() == TransitionMode::Auto,
    }
}

/// What Auto (DJ) picks between the songs `from` and `to`, once both are read (see
/// `analyze::of_uri`).
pub(crate) fn auto_pick(from: &str, to: &str) -> Option<crate::analyze::AutoDecision> {
    let (a, b) = (crate::analyze::of_uri(from)?, crate::analyze::of_uri(to)?);
    Some(crate::analyze::auto_plan(&a, &b))
}

/// As a playlist's seam shows it (see `views::seam_pill`): `auto_pick`.
pub fn auto_seam(from: &str, to: &str) -> Option<crate::analyze::AutoDecision> {
    auto_pick(from, to)
}

/// How long before its blend the next song is got ready (its decoder started and its
/// first sound read: see `youtube::play_crossfade`), ms.
const CROSSFADE_PRIME_MS: u32 = 1_500;

/// Hosting a party, how much sooner than its own look-ahead a blend is planned, for the
/// room to be told of it in time to get ready and blend with it (ms; see
/// `along::PartyMixCue`).
const PARTY_MIX_LEAD_MS: u32 = 12_000;

/// How long until a blend with the room is looked at again, its song not what plays here
/// yet (see `Engine::party_step`), ms.
const PARTY_HERE_MS: i64 = 100;

/// What comes of a blend with the room due at `local_at` (ms since 1970 on this clock)
/// at `now`, the next song `ready` or not (see `Engine::party_step`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PartyMixStep {
    /// Too soon to get the next song ready: looked at again in this long (ms).
    Wait(i64),
    /// Time to get the next song ready, to begin when due.
    Prime,
    /// Due, and ready: begun now.
    Begin,
    /// Past the moment, and the grace after it (see `along::MIX_GRACE_MS`): not made.
    Late,
}

pub(crate) fn party_mix_step(now: i64, local_at: i64, ready: bool) -> PartyMixStep {
    if now > local_at + crate::along::MIX_GRACE_MS {
        return PartyMixStep::Late;
    }
    let prime_at = local_at - CROSSFADE_PRIME_MS as i64;
    if now < prime_at {
        PartyMixStep::Wait(prime_at - now)
    } else if now < local_at {
        PartyMixStep::Prime
    } else if ready {
        PartyMixStep::Begin
    } else {
        PartyMixStep::Wait(100)
    }
}

/// A blend shorter than this, found late (the next song not ready in time), isn't
/// begun: the song plays out and the next starts as usual (ms).
pub(crate) const CROSSFADE_LEAST_MS: u32 = 1_000;

/// How long the song playing (`cur_ms` long) blends into the next (`next_ms` long; 0:
/// not known) for the crossfade asked for (`cfg_ms`): never more than a third of
/// either, and not at all for a song under 15 s, or under twice the crossfade, or where
/// that leaves a blend too short to be made (`CROSSFADE_LEAST_MS`, see `SeamPlan::late`:
/// planned all the same, the next song was got ready for nothing, and a room told of it
/// cut to the next song where its host played the first out).
pub(crate) fn effective_crossfade_ms(cfg_ms: u32, cur_ms: u32, next_ms: u32) -> u32 {
    if cfg_ms == 0 || cur_ms < CROSSFADE_SHORTEST_MS || cur_ms < cfg_ms.saturating_mul(2) {
        return 0;
    }
    let mut ms = cfg_ms.min(cur_ms / 3);
    if next_ms > 0 {
        ms = ms.min(next_ms / 3);
    }
    if ms < CROSSFADE_LEAST_MS { 0 } else { ms }
}

/// Whether `next` follows `cur` on the same album played straight through, where the
/// two run on without a break (a live record, a DJ mix, a concept album): never
/// blended. Shuffled, on Repeat one, or from a playlist, they blend as any songs do.
pub(crate) fn album_runs_on(shuffle: bool, repeat: Repeat, cur: &Track, next: &Track) -> bool {
    !shuffle && repeat != Repeat::Track && cur.from.as_ref().is_some_and(|f| f.kind == crate::Kind::Album) && !cur.album_id.is_empty() && cur.album_id == next.album_id
}

/// What stops a song from blending into the next, as found when the blend is due.
#[derive(Clone, Copy, Default)]
pub(crate) struct CrossfadeBars {
    /// Listening along in a party: the room's host blends, and this player only with
    /// it, by its word (see `Engine::party_mix`), never by its own plan.
    pub party: bool,
    /// A music video shows (or plays its own sound) for either song: its pictures
    /// keep to its sound, which switches with the song.
    pub video: bool,
    /// The next song has no sound to blend in (a Spotify song with nothing to find it
    /// by): it can only fail as its turn comes.
    pub spotify: bool,
    /// The next song's audio isn't all here: it isn't fetched for a blend.
    pub not_here: bool,
    /// The two run on as one (see `album_runs_on`).
    pub album: bool,
}

impl CrossfadeBars {
    fn any(&self) -> bool {
        self.party || self.video || self.spotify || self.not_here || self.album
    }
}

/// How long the song playing blends into the next (ms; 0: it doesn't), all told.
pub(crate) fn crossfade_for(cfg_ms: u32, cur_ms: u32, next_ms: u32, bars: CrossfadeBars) -> u32 {
    if bars.any() { 0 } else { effective_crossfade_ms(cfg_ms, cur_ms, next_ms) }
}

/// When and how the song playing hands over to the next (see `seam_plan`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SeamPlan {
    pub mode: crate::transitions::TransitionMode,
    /// How long the two blend (ms; none for a hard cut).
    pub fade_ms: u32,
    /// Where in the song playing the hand-over begins (ms).
    pub due_ms: u32,
    /// Where the song playing is left (its length, less what its seam trims off).
    pub end_ms: u32,
    /// Where the next song starts (ms).
    pub in_ms: u32,
    /// The seam leaves the song early or starts the next in.
    pub trims: bool,
    /// Beat-locked: the next song glides in at this many times its speed (see
    /// `output::TransitionSpec::tempo_glide`). Then the blend spans the first song's
    /// beats from `due_ms` to `end_ms`, and sounds `fade_ms`.
    pub tempo_glide: Option<f32>,
}

impl SeamPlan {
    /// The hand-over begun at `pos` (due, or found late): what is left of the blend
    /// before the song is left, a cut where the seam is one or a blend no longer fits
    /// in a song left early all the same; none when a blend no longer fits at all (the
    /// song plays out, and the next starts as usual).
    pub(crate) fn late(&self, pos: u32) -> Option<crate::output::TransitionSpec> {
        use crate::transitions::TransitionMode;
        let cut = crate::output::TransitionSpec::of(TransitionMode::HardCut, 0);
        if self.mode == TransitionMode::HardCut {
            return Some(cut);
        }
        // (A glide begun on time, beat on beat, whole; late, its beats are lost: each
        // song plays at its own speed for what is left.)
        if self.tempo_glide.is_some() && pos <= self.due_ms {
            return Some(crate::output::TransitionSpec::of(self.mode, self.fade_ms).glide(self.tempo_glide));
        }
        let fade = self.fade_ms.min(self.end_ms.saturating_sub(pos));
        if fade >= CROSSFADE_LEAST_MS {
            Some(crate::output::TransitionSpec::of(self.mode, fade))
        } else if self.trims {
            Some(cut)
        } else {
            None
        }
    }
}

/// How the song playing (`cur_ms` long) hands over to the next (`next_ms` long; 0: not
/// known): by the seam of the playlist both came from (`seam`, see `transitions`), or
/// else by Settings' crossfade (`cfg_ms`, blending by `cfg_mode`). A seam hands over even with the crossfade off;
/// what it trims off either song is kept to half of it, so a short song is never
/// skipped at once, and its blend to a third of what is left of either. Nothing while
/// anything bars it (see `CrossfadeBars`).
pub(crate) fn seam_plan(cfg_ms: u32, cfg_mode: crate::transitions::TransitionMode, cur_ms: u32, next_ms: u32, bars: CrossfadeBars, seam: Option<&crate::transitions::TransitionEdge>) -> Option<SeamPlan> {
    use crate::transitions::TransitionMode;
    let Some(e) = seam.cloned().map(crate::transitions::TransitionEdge::sane) else {
        let fade = crossfade_for(cfg_ms, cur_ms, next_ms, bars);
        return (fade > 0).then_some(SeamPlan { mode: crossfade_mode_of(cfg_mode).heard(), fade_ms: fade, due_ms: cur_ms - fade, end_ms: cur_ms, in_ms: 0, trims: false, tempo_glide: None });
    };
    if bars.any() {
        return None;
    }
    if cur_ms < CROSSFADE_SHORTEST_MS {
        return None;
    }
    let end = cur_ms - e.out_trim_ms.min(cur_ms / 2);
    let in_ms = if next_ms > 0 { e.in_offset_ms.min(next_ms / 2) } else { e.in_offset_ms };
    let mut fade = if e.mode == TransitionMode::HardCut { 0 } else { (e.fade_secs as u32 * 1000).min(end / 3) };
    if next_ms > 0 {
        fade = fade.min((next_ms - in_ms) / 3);
    }
    // (Too short to be made, see `late`: no blend, here as there.)
    if fade < CROSSFADE_LEAST_MS {
        fade = 0;
    }
    // (A blend of no length is a cut: made only where the seam asks for one, or trims.)
    if fade == 0 && e.mode != TransitionMode::HardCut && end == cur_ms && in_ms == 0 {
        return None;
    }
    let mode = if fade == 0 { TransitionMode::HardCut } else { e.mode };
    Some(SeamPlan { mode: mode.heard(), fade_ms: fade, due_ms: end - fade, end_ms: end, in_ms, trims: end < cur_ms || in_ms > 0, tempo_glide: None })
}

/// Whether the queue has moved on from the song a load started (`started`: the load's
/// number and the song): another load asked for since (`loads`: the last asked for),
/// or another song now the queue's (`current`). Then a load is on its way for the song
/// the listener asked for, and what the song still playing says or plans (its end, a
/// blend into what came next) must not move the queue on again, past that song.
fn moved_on(started: Option<&(u64, String)>, loads: u64, current: Option<&Track>) -> bool {
    started.is_some_and(|(n, uri)| *n != loads || current.is_none_or(|t| t.uri != *uri))
}

/// How long a song that came in by a blend plays alone, at the least, before its own
/// hand-over to the next begins (ms).
pub(crate) const CROSSFADE_SOLO_MS: u32 = 5_000;

/// `plan`, the hand-over out of the song playing (`cur_ms` long), kept clear of how that
/// song came in: by a blend itself, started in and alone from `entry_ms` (none: started
/// as usual). Each seam's trims are kept to its own two songs, so over three in a row
/// the second may be left (the next seam's trim) before where it was started (the
/// seam before's): its hand-over was due before it began, and made at once, a cut
/// in the middle of the blend into it. It is put off until the song has played
/// `CROSSFADE_SOLO_MS` alone, leaving it that much later (its beats no longer where a
/// glide was timed by: each at its own speed); with no room left for it before the
/// song ends, there is none (the song plays out, and the next starts as usual).
pub(crate) fn after_entry(plan: SeamPlan, entry_ms: Option<u32>, cur_ms: u32) -> Option<SeamPlan> {
    let Some(entry) = entry_ms else { return Some(plan) };
    let least = entry.saturating_add(CROSSFADE_SOLO_MS);
    if plan.due_ms >= least {
        return Some(plan);
    }
    let end = least.saturating_add(plan.fade_ms);
    (end <= cur_ms).then_some(SeamPlan { due_ms: least, end_ms: end, trims: end < cur_ms || plan.in_ms > 0, tempo_glide: None, ..plan })
}

/// The seam between the song playing and the next made in the playlist both were queued
/// from (see `transitions`): played straight through, the seam made by hand or else the
/// list's own way; shuffled, the list's own way only (seams made by hand are for two
/// songs one after the other), also between the list's songs and smart shuffle's
/// suggestions mixed in among them (`smart`: whether the song playing, and the next,
/// is one). Never on Repeat one, nor listening along in a party (`party`), where the
/// room's host's own seams are made, the room told of each (see `along::PartyMixCue`).
/// `slot`: where the song playing is in the list (see `list_slot`).
pub(crate) fn seam_between(cur: &Track, next: &Track, slot: Option<usize>, shuffle: bool, repeat: Repeat, party: bool, smart: (bool, bool)) -> Option<crate::transitions::TransitionEdge> {
    use crate::transitions::list_of;
    if repeat == Repeat::Track || party {
        return None;
    }
    let (from, to) = (list_of(cur.from.as_deref()), list_of(next.from.as_deref()));
    if !shuffle {
        let list = from?;
        if to.as_deref() != Some(list.as_str()) {
            return None;
        }
        return crate::transitions::resolve(&list, &cur.uri, &next.uri, slot);
    }
    let list = match (from, to) {
        (Some(a), Some(b)) if a == b => a,
        (Some(list), None) if smart.1 && next.from.is_none() => list,
        (None, Some(list)) if smart.0 && cur.from.is_none() => list,
        _ => return None,
    };
    crate::transitions::resolve_default(&list, &cur.uri, &next.uri)
}

/// Where the song at `index` of the queue is in the list it was queued from: how many
/// of that list's songs come before it, in the run of them it is in (a list played is
/// queued whole, as shown: see `arrange::queue`).
pub(crate) fn list_slot(queue: &[Track], index: usize) -> Option<usize> {
    let of = |t: &Track| crate::transitions::list_of(t.from.as_deref());
    let list = of(queue.get(index)?)?;
    let start = queue[..index].iter().rposition(|t| of(t).as_deref() != Some(list.as_str())).map_or(0, |at| at + 1);
    Some(index - start)
}

/// A playlist's mix changed (see `transitions`): the song playing hands over by it.
pub fn mix_changed() {
    if let Some(tx) = CROSSFADE_TELL.lock().unwrap().as_ref() {
        let _ = tx.send(Cmd::MixChanged);
    }
}

/// How long the first song plays before the seam in a preview, and the next after the
/// blend (ms).
pub const PREVIEW_LEAD_MS: u32 = 4_000;
pub const PREVIEW_TAIL_MS: u32 = 4_000;

/// A seam to try out (see `PlayerHandle::preview_transition`): which (`key`, as the page
/// knows it), between which two songs, made how.
pub struct PreviewAsk {
    pub key: String,
    pub from: Track,
    pub to: Track,
    pub edge: crate::transitions::TransitionEdge,
}

/// How far a seam being tried out has got.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewStage {
    #[default]
    Idle,
    /// Both songs being got ready.
    Loading,
    /// The first song plays up to the seam.
    PlayingA,
    /// The two blend.
    Transitioning,
    /// The next song plays a moment on its own.
    PlayingB,
}

/// The seam tried out, as the page shows it: how far it has got, which seam (its key),
/// and why it couldn't be, if it couldn't.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PreviewState {
    pub stage: PreviewStage,
    pub key: String,
    pub note: Option<String>,
}

static PREVIEW: Mutex<PreviewState> = Mutex::new(PreviewState { stage: PreviewStage::Idle, key: String::new(), note: None });

/// The seam being tried out, if any (see `PlayerHandle::preview_transition`).
pub fn preview_state() -> PreviewState {
    PREVIEW.lock().unwrap().clone()
}

fn set_preview(stage: PreviewStage, key: &str, note: Option<String>) {
    *PREVIEW.lock().unwrap() = PreviewState { stage, key: key.to_owned(), note };
}

/// How a seam is tried out: the first song from where it plays `lead_ms` before the
/// hand-over, then the hand-over itself, into the next from where the seam starts it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PreviewPlan {
    pub a_from_ms: u32,
    pub lead_ms: u32,
    pub spec: crate::output::TransitionSpec,
    pub in_ms: u32,
}

/// How long the two songs of a seam tried out are (ms): their audio's own length, as
/// `read` from their files (what the seam is played by, see `State::audio_len`), else
/// the catalogue's.
pub(crate) fn preview_lengths(from: &Track, to: &Track, read: (Option<u32>, Option<u32>)) -> (u32, u32) {
    let of = |t: &Track, ms: Option<u32>| ms.filter(|ms| *ms > 0).unwrap_or(t.duration_ms);
    (of(from, read.0), of(to, read.1))
}

/// A seam to try out, both its songs' audio here (`a`, `b`), and their lengths as read
/// from it beside the player (see `Engine::preview_start`).
pub struct PreviewReady {
    pub ask: PreviewAsk,
    pub a: youtube::Source,
    pub b: youtube::Source,
    pub read: (Option<u32>, Option<u32>),
}

/// The preview of `edge` between songs `a_ms` and `b_ms` long, as the seam would be
/// played (a seam that wouldn't hand over at all is heard as the two run on, at the
/// first's end); none when the first's length isn't known.
pub(crate) fn preview_plan(edge: &crate::transitions::TransitionEdge, a_ms: u32, b_ms: u32) -> Option<PreviewPlan> {
    use crate::transitions::TransitionMode;
    if a_ms == 0 {
        return None;
    }
    let plan = seam_plan(0, TransitionMode::Fade, a_ms, b_ms, CrossfadeBars::default(), Some(edge)).unwrap_or(SeamPlan { mode: TransitionMode::HardCut, fade_ms: 0, due_ms: a_ms, end_ms: a_ms, in_ms: 0, trims: false, tempo_glide: None });
    let a_from_ms = plan.due_ms.saturating_sub(PREVIEW_LEAD_MS);
    Some(PreviewPlan { a_from_ms, lead_ms: plan.due_ms - a_from_ms, spec: crate::output::TransitionSpec::of(plan.mode, plan.fade_ms), in_ms: plan.in_ms })
}

/// A seam being tried out (see `Engine::preview_start`): both songs on speakers of
/// their own (`output::Lane::Preview`), never in the queue, and nothing of them heard
/// as played (no stats, no scrobbles, no skips).
struct PreviewRun {
    number: u64,
    key: String,
    plan: PreviewPlan,
    a: youtube::Playback,
    b: youtube::Playback,
    /// Each song's first sound is read (the first's, then the next's).
    ready: (bool, bool),
    stage: PreviewStage,
    /// The step it waits for (see `Cmd::PreviewStep`): any other is from before.
    step: u32,
    /// Steps waited for the next song to get ready.
    waits: u32,
}

/// Settings changed which keys noobify holds: take them again, at once.
pub fn hotkeys_changed() {
    KEYS_GEN.fetch_add(1, Ordering::Relaxed);
    *TAKEN.lock().unwrap() = None;
    retake();
}

/// Let go of the shortcuts that work anywhere while Settings wait for new keys, and
/// take them again after.
pub fn hold_back(on: bool) {
    HELD_BACK.store(on, Ordering::Relaxed);
    retake();
}

fn retake() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_APP};
        let thread = HOTKEY_THREAD.load(Ordering::Relaxed);
        if thread != 0 {
            PostThreadMessageW(thread, WM_APP, 0, 0);
        }
    }
    #[cfg(not(windows))]
    crate::hotkeys::retake();
}

/// Why the shortcuts that work anywhere can't work on this computer, or only partly,
/// for Settings to say. (Windows always has them.)
pub fn anywhere_note() -> Option<&'static str> {
    #[cfg(not(windows))]
    return crate::hotkeys::why_not();
    #[cfg(windows)]
    None
}

/// What `hotkeys` is to hold now (macOS, Linux): whether Settings wait for new keys
/// (then nothing is held), and each shortcut that is switched on, as (its place in
/// `keys::GLOBAL`, what it does, its keys, whether it goes on while held).
#[cfg(not(windows))]
pub(crate) fn anywhere_wanted() -> (bool, Vec<(usize, crate::keys::Anywhere, crate::keys::Combo, bool)>) {
    let cfg = crate::config::load();
    let keys = if cfg.global_keys { crate::keys::GLOBAL.iter().enumerate().map(|(n, g)| (n, g.act, cfg.anywhere_keys.combo(g.act), g.repeat)).collect() } else { Vec::new() };
    (HELD_BACK.load(Ordering::Relaxed), keys)
}

/// Which of them another program already holds (macOS, Linux).
#[cfg(not(windows))]
pub(crate) fn anywhere_taken(taken: Vec<crate::keys::Anywhere>) {
    *TAKEN.lock().unwrap() = Some(taken);
}

/// Carries out a shortcut that works anywhere, pressed just now (macOS, Linux).
#[cfg(not(windows))]
pub(crate) fn anywhere_pressed(act: crate::keys::Anywhere) {
    use crate::keys::Anywhere;
    // (The overlay's do what they do with nothing playing too.)
    if crate::overlay::pressed(act) {
        return;
    }
    let held = HOTKEY_PLAYER.locked();
    let Some((player, woke)) = held.as_ref() else { return };
    let volume = |step: f32| {
        player.set_volume(player.volume() + step);
        VOLUME_NUDGED.store(true, Ordering::Relaxed);
    };
    crate::companion_audio::here(|| match act {
        Anywhere::PlayPause => player.toggle(),
        Anywhere::Next => player.next(),
        Anywhere::Prev => player.prev(),
        Anywhere::Louder => volume(0.05),
        Anywhere::Quieter => volume(-0.05),
        Anywhere::Overlay | Anywhere::ClickThrough | Anywhere::OverlayLayout => {}
    });
    woke();
}

/// Holds the media keys and `keys::GLOBAL` as Settings say, and carries them out.
#[cfg(windows)]
fn hotkeys() {
    use crate::keys::{Anywhere, GLOBAL};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_APP, WM_HOTKEY};
    const MEDIA: [u16; 4] = [VK_MEDIA_PLAY_PAUSE, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP];
    // Hot keys belong to the thread that registers them, which then waits for them.
    let take = || unsafe {
        for id in 1..=(MEDIA.len() + GLOBAL.len()) as i32 {
            UnregisterHotKey(std::ptr::null_mut(), id);
        }
        let cfg = crate::config::load();
        if cfg.media_keys && !PANEL.load(Ordering::Relaxed) {
            for (n, key) in MEDIA.iter().enumerate() {
                RegisterHotKey(std::ptr::null_mut(), n as i32 + 1, 0, *key as u32);
            }
        }
        if HELD_BACK.load(Ordering::Relaxed) {
            return; // what is taken stays as it was found last
        }
        let mut taken = Vec::new();
        if cfg.global_keys {
            for (n, g) in GLOBAL.iter().enumerate() {
                let keys = cfg.anywhere_keys.combo(g.act);
                let mods = keys.mods() | if g.repeat { 0 } else { MOD_NOREPEAT };
                if RegisterHotKey(std::ptr::null_mut(), (MEDIA.len() + n) as i32 + 1, mods, keys.vk as u32) == 0 {
                    taken.push(g.act);
                }
            }
        }
        *TAKEN.lock().unwrap() = Some(taken);
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // The thread's message queue, made before anyone is told where to post.
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        HOTKEY_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        crate::companion_audio::by_hand_here();
        take();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_APP {
                take();
                continue;
            }
            if msg.message != WM_HOTKEY {
                continue;
            }
            if msg.wParam.checked_sub(MEDIA.len() + 1).and_then(|n| GLOBAL.get(n)).is_some_and(|g| crate::overlay::pressed(g.act)) {
                continue;
            }
            let held = HOTKEY_PLAYER.locked();
            let Some((player, woke)) = held.as_ref() else { continue };
            let volume = |step: f32| {
                player.set_volume(player.volume() + step);
                VOLUME_NUDGED.store(true, Ordering::Relaxed);
            };
            match msg.wParam {
                1 => player.toggle(),
                2 => player.next(),
                3 => player.prev(),
                4 => {
                    if player.state.locked().playing {
                        player.toggle();
                    }
                }
                id => match GLOBAL.get(id - MEDIA.len() - 1).map(|g| g.act) {
                    Some(Anywhere::PlayPause) => player.toggle(),
                    Some(Anywhere::Next) => player.next(),
                    Some(Anywhere::Prev) => player.prev(),
                    Some(Anywhere::Louder) => volume(0.05),
                    Some(Anywhere::Quieter) => volume(-0.05),
                    Some(Anywhere::Overlay | Anywhere::ClickThrough | Anywhere::OverlayLayout) | None => {}
                },
            }
            woke();
        }
    }
}

/// When the last songs were started (picked, skipped to, or come to in turn).
static STARTS: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());

fn started_now() {
    let mut s = STARTS.lock().unwrap();
    s.retain(|t| t.elapsed() < std::time::Duration::from_secs(600));
    s.push(Instant::now());
}

/// How many songs were started in the last `within`: changing songs quickly is what
/// "skipping" means to the listener, unlike pages opened (which ask YouTube too).
pub fn starts_within(within: std::time::Duration) -> usize {
    STARTS.lock().unwrap().iter().filter(|t| t.elapsed() < within).count()
}

/// Gates YouTube/SoundCloud uploads in an autoplay batch against the session's `intent`
/// and `"upload:remix"` taste score without ever stripping official non-upload catalog
/// records (including official catalog remixes) from `dig::radio`.
fn filter_autoplay_uploads(list: &mut Vec<Track>, intent: crate::blend::Intent, remix_score: f32) {
    list.retain(|t| {
        if !crate::blend::is_upload(t) {
            return true;
        }
        let cls = crate::blend::title_class(t).unwrap_or(crate::blend::UploadClass::UndergroundOriginal);
        crate::blend::class_allowed(cls, intent, remix_score)
    });
}

#[cfg(test)]
pub(crate) use steady_ten::silent;

#[cfg(test)]
mod tests {
    use super::*;

    /// The next song is fetched without fail in the last 45 s of this one, and not for a
    /// song whose length isn't known yet.
    #[test]
    fn the_next_song_is_fetched_for_sure_as_this_one_ends() {
        assert!(!nearly_over(0, 200_000) && !nearly_over(154_999, 200_000));
        assert!(nearly_over(155_000, 200_000) && nearly_over(200_500, 200_000) && nearly_over(0, 30_000));
        assert!(!nearly_over(0, 0));
    }

    /// librespot plays nothing here: its playback crate is not in the build, and no
    /// source file reaches for its player, its sink or its audio (the gate for the
    /// playback that went: only the session, metadata, protocol and sign-in remain).
    /// (The words looked for are put together here, so this test doesn't find itself.)
    #[test]
    fn librespot_plays_no_sound_here() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let banned = [["librespot", "_playback"].concat(), ["librespot", "-playback"].concat(), ["Spotify", "Sink"].concat(), ["audio", "_backend"].concat(), ["spotify", "_streams"].concat()];
        assert!(!manifest.contains(&banned[1]), "Cargo.toml still has {}", banned[1]);
        // Every Rust file under src, in folders too.
        let (mut seen, mut dirs, mut files) = (Vec::new(), vec![root.join("src")], 0);
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files += 1;
                    let text = std::fs::read_to_string(&path).unwrap();
                    seen.extend(banned.iter().filter(|b| text.contains(b.as_str())).map(|b| format!("{}: {b}", path.display())));
                }
            }
        }
        assert!(files > 100 && seen.is_empty(), "{files} files: {seen:?}");
        // (The rest of librespot stays, for the library, playlists, lyrics and sign-in.)
        for kept in ["librespot-core", "librespot-metadata", "librespot-protocol", "librespot-oauth"] {
            assert!(manifest.contains(kept), "{kept}");
        }
    }

    /// A staged sound whose song stands still on its clock (in a video's intro, a
    /// scene, a cut) takes over at once rather than waiting on for ever; one whose song
    /// moves on waits for it.
    #[test]
    fn a_staged_sound_takes_over_when_the_song_stands_still() {
        // First time due, not there yet: wait.
        assert_eq!(due(0, None, 700, true, 0), Due::Wait(700));
        // Due again and the song hasn't moved on that clock: at once.
        assert_eq!(due(0, Some(0), 700, true, 0), Due::TakeOver);
        assert_eq!(due(25_000, Some(25_000), 25_700, true, 1), Due::TakeOver);
        // It moved on but isn't there yet (the sound held up a moment): a little longer.
        assert_eq!(due(600, Some(0), 700, true, 0), Due::Wait(100));
        // There: takes over.
        assert_eq!(due(690, Some(0), 700, true, 0), Due::TakeOver);
        // Past it: staged again, and after the tries started again with it.
        assert_eq!(due(800, Some(0), 700, true, 0), Due::Restage);
        assert_eq!(due(800, Some(0), 700, true, STAGE_TRIES), Due::Restart);
        // Paused: staged again where it stands, never taken as stood still.
        assert_eq!(due(0, Some(0), 700, false, 0), Due::Restage);
    }

    pub(super) fn state(n: usize) -> State {
        State {
            queue: (0..n).map(|i| Track { uri: format!("t{i}"), ..Default::default() }).collect(),
            index: Some(0),
            playing: false,
            loading: false,
            shuffle: false,
            repeat: Repeat::Off,
            error: None,
            failed: false,
            slow: None,
            versions: Default::default(),
            ended: false,
            pos_ms: 0,
            pos_at: Instant::now(),
            heard_ms: 0,
            order: Vec::new(),
            at: 0,
            rng: 0x9e3779b97f4a7c15,
            auto: Default::default(),
            picks: Default::default(),
            mine: Default::default(),
            voice: None,
            audio_len: None,
            revoices: 0,
            smart: Default::default(),
            hints: Default::default(),
            once: Default::default(),
            lapped: false,
            going: Default::default(),
        }
    }

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), ..Default::default() }
    }

    /// A version on its way is said of the song it was chosen for, and of no other.
    #[test]
    fn a_version_on_its_way_is_said_of_its_song_alone() {
        let mut s = state(2);
        assert_eq!(s.version_coming(), None);
        s.version_asked("t0", true);
        assert!(s.version_coming().is_some() && !s.loading, "the song here plays on");
        s.index = Some(1);
        assert_eq!(s.version_coming(), None);
    }

    /// Two songs of a queue, both whole here (`whole`) or neither, and an engine on the
    /// first with where it says that a version's work is over.
    fn rematching(names: [&str; 2], whole: bool) -> (Engine, Lanes, Arc<Mutex<State>>, [Track; 2], std::sync::mpsc::Receiver<()>) {
        crate::store::test_profile();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let _ = std::fs::create_dir_all(youtube::bank_dir());
        let tracks = names.map(|id| Track { uri: format!("spotify:track:{id}"), name: "Glass".into(), artists: "Nova Kade".into(), duration_ms: 200_000, ..Default::default() });
        for track in &tracks {
            let base = youtube::bank_dir().join(youtube::bank_key(&track.uri).unwrap());
            for ext in ["audio", "ok", "id", "pick", "stale", "swap", "swapok", "swapid"] {
                let _ = std::fs::remove_file(base.with_extension(ext));
            }
            if whole {
                std::fs::write(base.with_extension("audio"), "the old version").unwrap();
                std::fs::write(base.with_extension("ok"), "").unwrap();
            }
        }
        let (mut engine, _, lanes, state) = test_engine();
        *state.locked() = with_queue(tracks.to_vec());
        state.locked().index = Some(0);
        let (over, done) = std::sync::mpsc::channel();
        let over = Mutex::new(over);
        engine.notify = Arc::new(move || {
            let _ = over.locked().send(());
        });
        (engine, lanes, state, tracks, done)
    }

    /// A version chosen for a song in the queue comes while one for the song on is still
    /// on its way: that one is still said to be, and still says why if it can't come.
    #[test]
    fn a_queued_songs_version_says_nothing_of_the_one_playing() {
        let _turn = crate::limits::tests::lock();
        let _song = crate::jobs::SONG_WAIT_TEST.locked();
        let (mut engine, _lanes, state, [on, queued], done) = rematching(["rematchOnNow000000001", "rematchQueued00000001"], true);
        // (The first is still coming when the second has come; then nothing of it does.)
        youtube::FAKE_PAGES.locked().extend([("rmSlowGone1".to_owned(), youtube::slowly(&["wait 3"])), ("rmQuickOne1".to_owned(), "echo the new version".to_owned())]);
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(engine.command(Cmd::Rematch(on, Some("rmSlowGone1".into()))));
        rt.block_on(engine.command(Cmd::Rematch(queued.clone(), Some("rmQuickOne1".into()))));
        let over = || done.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        over();
        let base = youtube::bank_dir().join(youtube::bank_key(&queued.uri).unwrap());
        assert_eq!(std::fs::read_to_string(base.with_extension("audio")).unwrap().trim(), "the new version", "the queued song's came first");
        assert!(state.locked().version_coming().is_some(), "the song on is still getting its version");
        over();
        assert!(state.locked().version_coming().is_none());
        assert!(state.locked().error.is_some(), "why the song on didn't get its version");
    }

    /// Skipped away from while its version was on its way, a song starts nothing again:
    /// the one skipped to plays on.
    #[test]
    fn a_version_come_never_restarts_the_song_skipped_to() {
        let _turn = crate::limits::tests::lock();
        let _song = crate::jobs::SONG_WAIT_TEST.locked();
        for skipped in [true, false] {
            let (mut engine, mut lanes, state, [on, _], done) = rematching(["rematchSkipped0000001", "rematchSkippedTo00001"], false);
            // (Its old version's search holds the choice up for a moment.)
            youtube::fetching_for_test(&youtube::bank_key(&on.uri).unwrap(), true);
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(engine.command(Cmd::Rematch(on, Some("rmSkipped01".into()))));
            state.locked().index = Some(usize::from(skipped));
            done.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
            assert_eq!(matches!(lanes.try_recv(), Ok(Cmd::LoadCurrent(_))), !skipped, "skipped: {skipped}");
        }
    }

    /// Of two versions chosen for one song only the last has news.
    #[test]
    fn of_two_versions_of_a_song_the_last_alone_has_news() {
        let mut s = state(2);
        let (a, b) = (s.version_asked("t0", true), s.version_asked("t0", true));
        assert!(!s.version_came("t0", a, Err("gone".into())));
        assert!(s.error.is_none() && s.version_coming().is_some());
        // (Nor is a queued song's failure said over what is said of the song on.)
        let queued = s.version_asked("t1", true);
        s.error = Some("the song on".into());
        assert!(s.version_came("t1", queued, Err("queued".into())));
        assert_eq!(s.error.as_deref(), Some("the song on"));
        assert!(s.version_came("t0", b, Ok(())) && s.version_coming().is_none());
    }

    /// Play on a song that couldn't be played tries it again: nothing is loaded to play
    /// on from, so a plain Play would do nothing. Paused, it plays on.
    #[test]
    fn play_on_a_song_that_failed_tries_it_again() {
        let (tx, mut rx) = lanes();
        let state = Arc::new(Mutex::new(State { failed: true, error: Some("couldn't".into()), ..state(2) }));
        let handle = PlayerHandle { state: state.clone(), tx, loads: Default::default(), chosen: Default::default(), volume: Default::default() };
        handle.toggle();
        assert!(matches!(rx.try_recv(), Ok(Cmd::LoadCurrent(_))));
        state.locked().failed = false;
        handle.toggle();
        assert!(matches!(rx.try_recv(), Ok(Cmd::Play)));
    }

    /// A Spotify song, signed in or out, comes from its copy in the bank or YouTube,
    /// matched by artist and title under the key it is saved by: Spotify itself never
    /// streams it. A song Spotify couldn't describe has nothing to match it by.
    #[test]
    fn a_spotify_song_plays_from_its_saved_copy_or_youtube() {
        let track = Track { uri: "spotify:track:4uLU6hMCjMI75M1A2tKUQC".into(), name: "Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        let (engine, ..) = test_engine();
        let source = engine.youtube_source(&track);
        assert!(matches!(&source, Some(youtube::Source::Match(q, 200, ..)) if q == "Artist - Song"), "matched on YouTube");
        assert_eq!(source.as_ref().map(youtube::key_of), youtube::bank_key(&track.uri), "under the key its saved copy has");
        let unnamed = Track { uri: track.uri.clone(), ..Default::default() };
        assert!(engine.youtube_source(&unnamed).is_none(), "nothing to match it by");
    }

    fn up_next(s: &State) -> Vec<String> {
        s.coming(20).into_iter().map(|t| t.uri).collect()
    }

    #[test]
    fn autoplay_waits_only_on_the_services_its_batch_asks() {
        use crate::limits::{SOUNDCLOUD, YOUTUBE_MEDIA as YOUTUBE};
        let from = |uri: &str| own_picks_from(uri).map(|l| l as *const _);
        assert_eq!(from("youtube:dQw4w9WgXcQ"), Some(&YOUTUBE as *const _));
        assert_eq!(from("soundcloud:123"), Some(&SOUNDCLOUD as *const _));
        // Spotify's station is asked through the playback session, not the Web API's
        // gate; records and the listener's own songs have only the catalogue's picks.
        for uri in ["spotify:track:abc", "spotify:local:a:b:c:1", "deezer:42", "discogs:7", "local:00000000000000aa"] {
            assert_eq!(from(uri), None, "{uri}");
        }
    }

    #[test]
    fn a_list_played_in_a_party_follows_what_anyone_queued_and_replaces_the_last_list() {
        for shuffle in [false, true] {
            let mut s = state(4);
            s.set_shuffle(shuffle);
            s.queue_mine(song("q1"));
            s.queue_mine(song("q2"));
            assert_eq!(up_next(&s)[..2], ["q1", "q2"]);
            // Played from its second song: that one now; the songs queued; then the rest
            // of the list (the last list's to come gone).
            s.play_list(vec![song("a0"), song("a1"), song("a2"), song("a3")], 1);
            assert_eq!(s.current().map(|t| t.uri.as_str()), Some("a1"));
            let next = up_next(&s);
            assert_eq!(next[..2], ["q1", "q2"], "shuffle {shuffle}");
            let mut rest = next[2..].to_vec();
            rest.sort();
            assert_eq!(rest, if shuffle { vec!["a0", "a2", "a3"] } else { vec!["a2", "a3"] });
            assert_eq!(s.mine_ahead(), 2);
            // Another list after it: the queued songs still first; this list's rest gone.
            s.play_list(vec![song("b0"), song("b1")], 0);
            assert_eq!(up_next(&s), ["q1", "q2", "b1"]);
            // A song queued after that goes after the others queued, before the list.
            s.queue_mine(song("q3"));
            assert_eq!(up_next(&s), ["q1", "q2", "q3", "b1"]);
            // Picking a song that was queued: it plays now, and isn't twice in the queue.
            s.play_list(vec![song("q2")], 0);
            assert_eq!(up_next(&s), ["q1", "q3"]);
        }
    }

    #[test]
    fn a_party_taken_over_plays_on_with_its_queue_in_its_order() {
        let mut s = state(5);
        s.set_shuffle(true);
        s.index = Some(3);
        s.mine.insert("t4".into());
        s.playing = true;
        let party: Vec<Track> = ["p1", "p2", "p3"].iter().map(|u| Track { uri: (*u).into(), ..Default::default() }).collect();
        let cur = s.current().cloned().unwrap();
        s.carry_on(cur, party);
        // The song playing plays on (not started again), and the party's songs come next,
        // in the party's order, shuffle or not.
        assert_eq!(s.current().unwrap().uri, "t3");
        assert!(s.playing && !s.loading);
        let coming: Vec<String> = s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect();
        assert_eq!(coming, ["p1", "p2", "p3"]);
        assert!(s.advance(true));
        assert_eq!(s.current().unwrap().uri, "p1");
    }

    #[test]
    fn a_new_song_starts_at_nought_and_loading_before_the_engine_gets_to_it() {
        let mut s = state(3);
        s.queue.iter_mut().for_each(|t| t.duration_ms = 200_000);
        (s.playing, s.pos_ms) = (true, 150_000);
        assert!(s.advance(false));
        assert_eq!(s.current().unwrap().uri, "t1");
        assert!(s.loading);
        assert_eq!(s.position_ms(), 0);
        s.loading = false;
        s.set_pos(120_000);
        s.back();
        assert_eq!((s.current().unwrap().uri.as_str(), s.loading, s.position_ms()), ("t0", true, 0));
        s.loading = false;
        s.set_pos(90_000);
        s.go_to(2);
        assert_eq!((s.current().unwrap().uri.as_str(), s.loading, s.position_ms()), ("t2", true, 0));
    }

    #[test]
    fn dragging_moves_a_song_among_those_to_come() {
        for shuffle in [false, true] {
            let mut s = state(6);
            s.set_shuffle(shuffle);
            let names = |s: &State| s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect::<Vec<_>>();
            let before = names(&s);
            s.move_upcoming(0, 3);
            let mut want = before.clone();
            let moved = want.remove(0);
            want.insert(3, moved);
            assert_eq!(names(&s), want, "shuffle {shuffle}");
            assert_eq!(s.current().unwrap().uri, "t0");
        }
    }

    /// The listener's own queue plays right after the song playing, in the order it was
    /// added, ahead of the rest of the playlist; the playlist carries on after it.
    #[test]
    fn own_queue_goes_before_the_rest_of_the_playlist() {
        let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        for shuffle in [false, true] {
            let mut s = state(6);
            s.set_shuffle(shuffle);
            let rest: Vec<String> = s.coming(5).into_iter().map(|t| t.uri).collect();
            s.queue_mine(song("a"));
            s.queue_mine(song("b"));
            // Play next goes first, and counts as their own: c still goes after b.
            s.insert_next(song("x"));
            s.mine.insert("x".into());
            s.queue_mine(song("c"));
            let order: Vec<String> = s.coming(9).into_iter().map(|t| t.uri).collect();
            assert_eq!(order[..4], ["x", "a", "b", "c"], "shuffle {shuffle}");
            assert_eq!(order[4..], rest[..], "the playlist carries on after, shuffle {shuffle}");
            assert_eq!(s.mine_ahead(), 4);
            // Each leaves the listener's queue as it plays; one added then goes after the rest.
            s.advance(false);
            assert_eq!(s.current().unwrap().uri, "x");
            s.queue_mine(song("d"));
            let order: Vec<String> = s.coming(4).into_iter().map(|t| t.uri).collect();
            assert_eq!(order, ["a", "b", "c", "d"], "shuffle {shuffle}");
        }
    }

    #[test]
    fn picked_songs_make_way_for_the_listeners() {
        for shuffle in [false, true] {
            // One song playing, then ten the player picked by itself.
            let mut s = state(1);
            s.set_shuffle(shuffle);
            let picked: Vec<Track> = (0..10).map(|i| Track { uri: format!("auto{i}"), ..Default::default() }).collect();
            s.auto.extend(picked.iter().map(|t| t.uri.clone()));
            s.append(picked);
            assert!(s.auto_only());
            // Queueing a song of one's own: the picked ones go, the song playing stays.
            s.drop_auto();
            s.append(vec![Track { uri: "mine".into(), ..Default::default() }]);
            let coming: Vec<String> = s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect();
            assert_eq!(coming, ["mine"], "shuffle {shuffle}");
            assert_eq!(s.current().unwrap().uri, "t0");
            assert!(!s.auto_only());
        }
    }

    /// A skip at the very start of a song (paused, so not counted as heard or skipped).
    fn skip(s: &mut State) -> bool {
        s.advance(false)
    }

    /// A song the listener clicked is still theirs when it is started again by the
    /// engine: found elsewhere after Spotify wouldn't hand it over, or as the version
    /// they picked under "Wrong version?". Failing then, it keeps its error and the
    /// queue doesn't move on. One that came up by itself is still passed over.
    #[test]
    fn a_clicked_song_started_again_is_still_the_listeners() {
        let (tx, mut rx) = lanes();
        let (loads, chosen) = (AtomicU64::new(0), AtomicU64::new(0));
        // (As `Engine::load` reads it: the listener's when `chosen` is this load.)
        let listeners = |rx: &mut Lanes| {
            let Ok(Cmd::LoadCurrent(n)) = rx.try_recv() else { panic!("not started again") };
            assert_eq!(n, loads.load(Ordering::SeqCst));
            chosen.load(Ordering::SeqCst) == n
        };
        // Clicked (see `PlayerHandle::load_chosen`): load 1, chosen.
        loads.store(1, Ordering::SeqCst);
        chosen.store(1, Ordering::SeqCst);
        // Spotify won't hand it over: started again elsewhere, still the listener's.
        load_again(&tx, &loads, &chosen, true);
        let listener = listeners(&mut rx);
        assert!(listener, "the fallback of a clicked song forgot it was clicked");
        // A version picked by hand (`Cmd::Rematch`) is the listener's whatever the
        // song was before: failing, it keeps its error too (see `Engine::song_failed`).
        load_current(&tx, &loads);
        assert!(!listeners(&mut rx), "the queue's own next song");
        load_again(&tx, &loads, &chosen, true);
        assert!(listeners(&mut rx));
        // One that came up by itself, found elsewhere, is still passed over if that fails.
        load_current(&tx, &loads);
        let _ = rx.try_recv();
        load_again(&tx, &loads, &chosen, false);
        assert!(!listeners(&mut rx));
    }


    // ---- Playing on when a service stops answering (see `resilience`).

    use crate::resilience::{Failure, Fault, Provider};

    /// A player driven as its loop drives it, the services answering as a test says.
    struct Rig {
        engine: Engine,
        lanes: Lanes,
        state: Arc<Mutex<State>>,
        number: u64,
        /// Every song asked of a service, in order.
        asked: Vec<(String, Provider)>,
        /// Every song that played, in order.
        played: Vec<String>,
        _rt: tokio::runtime::Runtime,
        _gates: Gates,
    }

    thread_local! {
        static GATES_HELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// The services' shared gates (see `limits::tests::lock`), this test's while it
    /// has a `Rig`: what a song's turn is reads them, and another test closing one
    /// meanwhile would change it. (A test with two rigs holds them once.)
    struct Gates(Option<std::sync::MutexGuard<'static, ()>>);

    impl Gates {
        fn take() -> Gates {
            let first = GATES_HELD.with(|held| {
                held.set(held.get() + 1);
                held.get() == 1
            });
            let guard = first.then(crate::limits::tests::lock);
            if first {
                crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
                crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
            }
            Gates(guard)
        }
    }

    impl Drop for Gates {
        fn drop(&mut self) {
            GATES_HELD.with(|held| held.set(held.get() - 1));
            if self.0.is_some() {
                crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
                crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
            }
        }
    }

    fn tune(uri: &str) -> Track {
        Track { uri: uri.into(), name: uri.into(), duration_ms: 180_000, album_id: "album".into(), ..Default::default() }
    }

    impl Rig {
        fn new(queue: Vec<Track>) -> Rig {
            let gates = Gates::take();
            crate::resilience::testing::fresh();
            BRIDGE_SONGS.with(|b| b.borrow_mut().clear());
            // (Neither in a party nor listening along, whatever the tests beside it do.)
            crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
            crate::along::HOSTING_HERE.with(|h| h.set(Some(false)));
            TRIAL_AHEAD_HERE.with(|here| here.set(false));
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let (engine, _tx, lanes, state) = test_engine();
            *state.locked() = State { index: Some(0), ..with_queue(queue) };
            // (No load is the listener's until they press: see `press`.)
            engine.chosen.store(u64::MAX, Ordering::SeqCst);
            Rig { engine, lanes, state, number: 0, asked: Vec::new(), played: Vec::new(), _rt: rt, _gates: gates }
        }

        fn now(&self) -> String {
            self.state.locked().current().map(|t| t.uri.clone()).unwrap_or_default()
        }

        /// The listener presses the song now (or Retry): a load of their own.
        fn press(&mut self) {
            let n = self.engine.loads.fetch_add(1, Ordering::SeqCst) + 1;
            self.engine.chosen.store(n, Ordering::SeqCst);
        }

        /// The song now is started, as `Engine::load_at` starts it: whether it was (one
        /// not let through has failed already), and whether a service was asked for it.
        fn start(&mut self) -> Option<Option<Provider>> {
            let _in = self._rt.enter();
            let n = self.engine.loads.load(Ordering::SeqCst);
            self.engine.begin(n);
            let track = self.state.locked().current().cloned()?;
            // (As `youtube::asked_of`: its service, unless its audio is here.)
            let asked = needs(&track).filter(|_| !youtube::is_banked(&track));
            if !self.engine.admit(asked, n) {
                return None;
            }
            self.number += 1;
            self.engine.yt = Some((self.number, youtube::Playback::idle_for_tests()));
            if let Some(provider) = asked {
                self.asked.push((track.uri, provider));
            }
            Some(asked)
        }

        fn plays(&mut self) {
            let _in = self._rt.enter();
            self.played.push(self.now());
            self.engine.youtube_event(self.number, youtube::Event::Playing(0));
        }

        fn ends(&mut self) {
            let _in = self._rt.enter();
            self.engine.youtube_event(self.number, youtube::Event::Ended);
        }

        fn fails(&mut self, failure: Failure) {
            let _in = self._rt.enter();
            self.engine.youtube_event(self.number, youtube::Event::Fault(failure));
            self.engine.youtube_event(self.number, youtube::Event::Failed(format!("{:?}", failure.fault)));
        }

        /// What the player sent itself, taken up: whether another song is to start.
        fn pump(&mut self) -> bool {
            let _in = self._rt.enter();
            let mut load = false;
            while let Ok(cmd) = self.lanes.try_recv() {
                match cmd {
                    Cmd::LoadCurrent(n) => load |= n == self.engine.loads.load(Ordering::SeqCst),
                    Cmd::MoveOn(n) => self.engine.move_on(n),
                    _ => {}
                }
            }
            load
        }

        /// Lets the beat pass (`resilience::BEAT`), and what it sent be taken up.
        fn beat(&mut self) -> bool {
            self._rt.block_on(async { tokio::time::sleep(crate::resilience::BEAT * 4).await });
            self.pump()
        }

        /// The wait for a trial is over, or the beat (`Cmd::MoveOn` for the load now on).
        fn move_on(&mut self) {
            let _in = self._rt.enter();
            let n = self.engine.loads.load(Ordering::SeqCst);
            self.engine.move_on(n);
        }

        /// Plays on by itself for `songs` starts, each song three minutes long; the
        /// services answer by `service` (the song, its service, and the time).
        fn run(&mut self, songs: usize, service: &dyn Fn(&str, Provider, u64) -> Result<(), Fault>) {
            for _ in 0..songs {
                let uri = self.now();
                match self.start() {
                    Some(asked) => match asked.map(|p| (p, service(&uri, p, crate::resilience::testing::now()))) {
                        Some((p, Err(fault))) => self.fails(Failure::of(p, fault)),
                        _ => {
                            self.plays();
                            crate::resilience::testing::pass(180_000);
                            self.ends();
                        }
                    },
                    None => {}
                }
                if !self.pump() {
                    break;
                }
            }
        }

        fn asks_of(&self, provider: Provider) -> usize {
            self.asked.iter().filter(|(_, p)| *p == provider).count()
        }

        /// The player's own loop, for real: the song now is started through
        /// `Engine::load_at`, and everything the player and the song's download send is
        /// taken up through `Engine::command`, until nothing more comes and no song is
        /// on its way, or `most` songs have been started. How many were. (Nothing is
        /// asked of any service: a test closes its gate, or gives it a fake answer.)
        fn real(&mut self, most: usize) -> usize {
            let mut starts = 0;
            let mut next = Some(Cmd::LoadCurrent(self.engine.loads.load(Ordering::SeqCst)));
            let (begun, mut quiet) = (Instant::now(), Instant::now());
            while begun.elapsed() < std::time::Duration::from_secs(20) {
                let cmd = match next.take().or_else(|| self.lanes.try_recv().ok()) {
                    Some(cmd) => cmd,
                    None => {
                        if !self.state.locked().loading && quiet.elapsed() > std::time::Duration::from_millis(400) {
                            break;
                        }
                        self._rt.block_on(async { tokio::time::sleep(std::time::Duration::from_millis(10)).await });
                        continue;
                    }
                };
                quiet = Instant::now();
                if matches!(cmd, Cmd::LoadCurrent(n) if n == self.engine.loads.load(Ordering::SeqCst)) {
                    starts += 1;
                    if starts > most {
                        break;
                    }
                }
                self._rt.block_on(self.engine.command(cmd));
            }
            starts
        }

        /// What the player sent itself is taken up through `Engine::command` (but a
        /// song's start, which is said back: a test starts it as it likes), until
        /// `until` or five seconds have gone.
        fn take_up(&mut self, until: &dyn Fn(&Rig) -> bool) -> bool {
            let begun = Instant::now();
            let mut load = false;
            while begun.elapsed() < std::time::Duration::from_secs(5) {
                match self.lanes.try_recv() {
                    Ok(Cmd::LoadCurrent(n)) => load |= n == self.engine.loads.load(Ordering::SeqCst),
                    Ok(cmd) => self._rt.block_on(self.engine.command(cmd)),
                    Err(_) if until(self) => break,
                    Err(_) => self._rt.block_on(async { tokio::time::sleep(std::time::Duration::from_millis(10)).await }),
                }
            }
            load
        }

        /// SoundCloud's breaker open (three of its songs failed), `after` on.
        fn open_breaker(&self, provider: Provider, after: u64) {
            for i in 0..crate::resilience::TRIP {
                crate::resilience::failed(&format!("{}:opens{i}", provider.name()), Failure::of(provider, Fault::Passing), true, None);
            }
            assert!(crate::resilience::down(provider));
            crate::resilience::testing::pass(after);
        }
    }

    fn always_down(_: &str, _: Provider, _: u64) -> Result<(), Fault> {
        Err(Fault::Passing)
    }

    /// (a) Ten SoundCloud songs in a row failing in a mixed queue: three are asked,
    /// SoundCloud's breaker opens, the rest are passed over unasked, and the queue goes
    /// on with YouTube's songs and the files here. (It stopped at the third failure.)
    #[test]
    fn ten_soundcloud_failures_open_its_breaker_and_the_queue_plays_on() {
        let (_keep, files) = Locals::new("res-a", 2);
        let mut queue: Vec<Track> = (0..10).map(|i| tune(&format!("soundcloud:{i}"))).collect();
        queue.extend([tune("yt:a"), files[0].clone(), tune("yt:b"), files[1].clone()]);
        let mut rig = Rig::new(queue);
        rig.run(40, &|_, provider, _| if provider == Provider::SoundCloud { Err(Fault::Passing) } else { Ok(()) });
        // (Three opened it; after that only its trial, a wait apart: the song first owed.)
        let sound: Vec<&str> = rig.asked.iter().filter(|(_, p)| *p == Provider::SoundCloud).map(|(uri, _)| uri.as_str()).collect();
        assert_eq!(sound[..3], ["soundcloud:0", "soundcloud:1", "soundcloud:2"]);
        assert!(sound[3..].iter().all(|uri| *uri == "soundcloud:2") && sound.len() == 3 + crate::resilience::testing::taken_of(Provider::SoundCloud), "{sound:?}");
        assert!(sound.len() <= 3 + 4, "{sound:?}");
        assert!(crate::resilience::down(Provider::SoundCloud) && !crate::resilience::down(Provider::YouTube));
        assert_eq!(rig.played[..4], ["yt:a".to_owned(), files[0].uri.clone(), "yt:b".to_owned(), files[1].uri.clone()]);
        // None of the ten is lost: the one that opened the breaker and those passed
        // over wait, in order, for SoundCloud to answer (the first two failed before
        // anything was known of it, as any song fails).
        let owed: Vec<String> = rig.state.locked().going.owed.iter().map(|(_, uri)| uri.clone()).collect();
        assert_eq!(owed, (2..10).map(|i| format!("soundcloud:{i}")).collect::<Vec<_>>());
        assert!(!rig.state.locked().queue.iter().any(|t| crate::resilience::quarantined(&t.uri)));
    }

    /// (b) Everything down: songs of this PC's play meanwhile, the queue staying where
    /// it is; YouTube is asked no more than its trials, each a unit of the hour's
    /// allowance; and once it answers, the songs passed over play in order and the
    /// queue goes on.
    #[test]
    fn with_everything_down_songs_here_play_until_a_trial_shows_it_is_back() {
        let (_keep, files) = Locals::new("res-b", 3);
        let queue: Vec<Track> = (0..5).map(|i| tune(&format!("yt:{i}"))).chain((0..3).map(|i| tune(&format!("soundcloud:{i}")))).collect();
        let mut rig = Rig::new(queue);
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        let began = crate::resilience::testing::now();
        // An hour of nothing answering.
        for _ in 0..400 {
            if crate::resilience::testing::now() >= began + 3_600_000 {
                break;
            }
            rig.run(1, &always_down);
        }
        assert!(crate::resilience::testing::now() >= began + 3_600_000, "it stopped: {:?} after {:?}", rig.state.locked().error, rig.asked);
        let (yt, sc) = (rig.asks_of(Provider::YouTube), rig.asks_of(Provider::SoundCloud));
        let trials = crate::resilience::testing::taken();
        // The three that opened it, then a trial a wait: 30 s, 1, 2, 5, 10, 15, 15 min.
        assert_eq!(yt, crate::resilience::TRIP + trials, "{:?}", rig.asked);
        assert!((5..=8).contains(&trials), "{trials} trials in an hour");
        assert!(sc <= crate::resilience::TRIP + 8, "{sc} asks of SoundCloud");
        // The music never stopped, and it was this PC's songs that played.
        assert!(rig.played.len() >= 15 && rig.played.iter().all(|uri| files.iter().any(|f| f.uri == *uri)), "{:?}", rig.played);
        {
            let s = rig.state.locked();
            assert!(!s.failed && s.bridging());
            assert!(s.queue.len() == 8 && !s.queue.iter().any(|t| files.iter().any(|f| f.uri == t.uri)), "a song played while waiting got into the queue");
        }
        // With nothing left of the hour's allowance past the twenty kept back, YouTube
        // isn't asked at all; the songs here play on.
        crate::resilience::testing::set_budget(0);
        let before = rig.asks_of(Provider::YouTube);
        for _ in 0..12 {
            rig.run(1, &always_down);
        }
        assert_eq!(rig.asks_of(Provider::YouTube), before);
        // It answers again: the next trial plays, and the queue is taken up where it
        // was, nothing lost and nothing twice.
        crate::resilience::testing::set_budget(usize::MAX);
        let from = rig.played.len();
        rig.run(60, &|_, _, _| Ok(()));
        let after: Vec<&str> = rig.played[from..].iter().map(String::as_str).filter(|uri| !files.iter().any(|f| f.uri == *uri)).collect();
        // (Each once, YouTube's in the order they were passed over; SoundCloud's as soon
        // as its own trial is due. Those that failed before anything was known of the
        // services failed as any song does: behind, and not gone back to.)
        let mut each = after.clone();
        each.sort_unstable();
        assert_eq!(each, ["soundcloud:2", "yt:2", "yt:3", "yt:4"], "{after:?}");
        let videos: Vec<&str> = after.iter().copied().filter(|uri| uri.starts_with("yt:")).collect();
        assert_eq!(videos, ["yt:2", "yt:3", "yt:4"]);
        assert!(!crate::resilience::down(Provider::YouTube) && !crate::resilience::down(Provider::SoundCloud));
        let s = rig.state.locked();
        assert!(!s.bridging() && s.going.owed.is_empty() && s.ended, "the queue ran to its end");
    }

    /// With no song on this PC to play meanwhile, the song waits, saying so, and is
    /// tried again by itself when the trial is due.
    #[test]
    fn with_nothing_here_to_play_the_song_waits_and_is_tried_again_by_itself() {
        let mut rig = Rig::new((0..4).map(|i| tune(&format!("yt:{i}"))).collect());
        rig.run(10, &always_down);
        assert_eq!(rig.asks_of(Provider::YouTube), crate::resilience::TRIP);
        {
            let s = rig.state.locked();
            assert!(s.failed && s.can_retry() && !s.playing && s.index == Some(2), "{:?}", s.error);
        }
        // (Before the trial is due nothing is asked.)
        rig.move_on();
        assert!(!rig.pump() && rig.asks_of(Provider::YouTube) == crate::resilience::TRIP);
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0]);
        rig.move_on();
        assert!(rig.pump());
        rig.run(10, &|_, _, _| Ok(()));
        assert_eq!(rig.played, ["yt:2", "yt:3"]);
    }

    /// (c) A song the listener started stays the first time it fails, with Retry. The
    /// second time says so, moves on after the beat, and never asks a third time.
    #[test]
    fn a_hand_started_song_stays_once_then_says_so_and_moves_on() {
        let (_keep, files) = Locals::new("res-c", 1);
        let mut rig = Rig::new(vec![tune("yt:mine"), files[0].clone()]);
        rig.press();
        assert!(rig.start().is_some());
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        {
            let s = rig.state.locked();
            assert!(s.failed && s.can_retry() && s.index == Some(0));
            assert_eq!(s.error.as_deref(), Some("Passing"), "the reason itself");
        }
        assert!(!rig.beat(), "it moved on by itself");
        assert_eq!(rig.state.locked().index, Some(0));
        // Retry: the same again.
        rig.press();
        assert!(rig.start().is_some());
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        {
            let s = rig.state.locked();
            assert!(s.failed && !s.can_retry(), "Retry stayed");
            assert_eq!(s.error.as_deref(), Some("Not responding right now \u{2014} moving to next song"));
            assert_eq!(s.index, Some(0), "before the beat");
        }
        assert!(rig.beat());
        assert_eq!(rig.now(), files[0].uri);
        assert_eq!(rig.asked.len(), 2, "{:?}", rig.asked);
        assert!(!crate::resilience::quarantined("yt:mine") && !crate::resilience::down(Provider::YouTube));
    }

    /// Gone for good the second time: its own reason, kept out from then on, and on
    /// after the beat all the same. With no next song it stays, saying so.
    #[test]
    fn a_hand_started_song_gone_twice_gives_its_reason_and_one_with_no_next_stays() {
        let (_keep, files) = Locals::new("res-c2", 1);
        let mut rig = Rig::new(vec![tune("yt:gone"), files[0].clone()]);
        for _ in 0..2 {
            rig.press();
            rig.start();
            rig.fails(Failure::of(Provider::YouTube, Fault::Gone));
        }
        {
            let s = rig.state.locked();
            assert!(s.failed && !s.can_retry());
            assert_eq!(s.error.as_deref(), Some("Gone"));
        }
        assert!(crate::resilience::quarantined("yt:gone"));
        assert!(rig.beat());
        assert_eq!(rig.now(), files[0].uri);
        // No next song.
        let mut rig = Rig::new(vec![tune("yt:only")]);
        for _ in 0..2 {
            rig.press();
            rig.start();
            rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        }
        assert_eq!(rig.state.locked().error.as_deref(), Some("Not responding right now"));
        assert!(!rig.beat());
        let s = rig.state.locked();
        assert!(s.failed && s.index == Some(0));
    }

    /// A press during the beat wins: the move the beat was to make is another load's.
    #[test]
    fn a_press_during_the_beat_wins() {
        let (_keep, files) = Locals::new("res-beat", 3);
        let mut rig = Rig::new(vec![tune("yt:mine"), files[0].clone(), files[1].clone(), files[2].clone()]);
        for _ in 0..2 {
            rig.press();
            rig.start();
            rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        }
        // A jump to the last song, before the beat is over.
        {
            let mut s = rig.state.locked();
            s.go_to(3);
        }
        rig.press();
        assert!(!rig.beat(), "the beat moved the queue after a press");
        assert_eq!(rig.now(), files[2].uri);
        // (And a song played between starts the count again: failing after, it stays.)
        let mut rig = Rig::new(vec![tune("yt:mine"), files[0].clone()]);
        rig.press();
        rig.start();
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        rig.press();
        rig.start();
        rig.plays();
        rig.press();
        rig.start();
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        assert!(rig.state.locked().can_retry());
    }

    /// (d) A song that failed for good never comes back by itself: not round again
    /// under Repeat, not in shuffle's next rounds, not as the same song again.
    #[test]
    fn a_song_kept_out_never_comes_back_in_shuffle_or_repeat() {
        let (_keep, files) = Locals::new("res-d", 3);
        for shuffle in [false, true] {
            let mut queue = files.clone();
            queue.insert(1, tune("yt:dead"));
            let mut rig = Rig::new(queue);
            {
                let mut s = rig.state.locked();
                s.repeat = Repeat::All;
                if shuffle {
                    s.shuffle = true;
                    s.deal();
                }
            }
            rig.run(60, &|_, _, _| Err(Fault::Gone));
            assert_eq!(rig.asked.len(), 1, "shuffle {shuffle}: {:?}", rig.asked);
            assert!(rig.played.len() >= 50 && !rig.played.iter().any(|u| u == "yt:dead"));
            assert!(crate::resilience::quarantined("yt:dead") && !crate::resilience::down(Provider::YouTube), "one bad song opened a breaker");
        }
        // Repeat one never plays a failed song again by itself.
        let mut rig = Rig::new(vec![tune("yt:dead")]);
        rig.state.locked().repeat = Repeat::Track;
        rig.run(10, &|_, _, _| Err(Fault::Gone));
        assert_eq!(rig.asked.len(), 1);
        assert!(rig.state.locked().failed);
        // The listener pressing it may always try it; playing, it is let out again.
        rig.press();
        assert!(rig.start().is_some());
        rig.plays();
        assert!(!crate::resilience::quarantined("yt:dead"));
    }

    /// The second door: one SoundCloud song whose pieces never come, SoundCloud
    /// playing the others. It is asked twice, then kept out for the session.
    #[test]
    fn a_song_that_keeps_failing_while_its_service_plays_others_is_kept_out() {
        let mut rig = Rig::new(vec![tune("soundcloud:fine"), tune("soundcloud:broken"), tune("soundcloud:good")]);
        rig.state.locked().repeat = Repeat::All;
        rig.run(40, &|uri, _, _| if uri == "soundcloud:broken" { Err(Fault::Passing) } else { Ok(()) });
        assert_eq!(rig.asked.iter().filter(|(uri, _)| uri == "soundcloud:broken").count(), 2);
        assert!(crate::resilience::quarantined("soundcloud:broken") && !crate::resilience::down(Provider::SoundCloud));
        assert!(rig.played.len() >= 30);
    }

    /// A long list of dead songs coming up by themselves is not asked for one after
    /// another to its end: after `resilience::RUNAWAY` the service is left alone as if
    /// it weren't answering, and songs here play.
    #[test]
    fn a_long_list_of_dead_songs_stops_being_asked_for() {
        let (_keep, files) = Locals::new("res-run", 2);
        let mut rig = Rig::new((0..60).map(|i| tune(&format!("yt:dead{i}"))).collect());
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        // Until a song here plays, the first eight and no more.
        for _ in 0..12 {
            if !rig.played.is_empty() {
                break;
            }
            rig.run(1, &|_, _, _| Err(Fault::Gone));
        }
        assert_eq!(rig.asks_of(Provider::YouTube), crate::resilience::RUNAWAY as usize, "{:?}", rig.asked);
        assert!(files.iter().any(|f| f.uri == rig.played[0]));
        // From then on it is asked once a wait, as its trial: an hour of it.
        let began = crate::resilience::testing::now();
        for _ in 0..400 {
            if crate::resilience::testing::now() >= began + 3_600_000 {
                break;
            }
            rig.run(1, &|_, _, _| Err(Fault::Gone));
        }
        let trials = crate::resilience::testing::taken();
        assert_eq!(rig.asks_of(Provider::YouTube), crate::resilience::RUNAWAY as usize + trials);
        assert!((4..=8).contains(&trials), "{trials} trials in an hour");
        assert!(rig.played.len() >= 15, "the music stopped");
    }

    /// Two windows: a service found not answering by one is not asked by the other's
    /// songs coming up by themselves, and the one trial is one between them.
    #[test]
    fn two_players_share_the_breakers_and_the_one_trial() {
        let mut one = Rig::new((0..5).map(|i| tune(&format!("yt:{i}"))).collect());
        one.run(10, &always_down);
        assert!(crate::resilience::down(Provider::YouTube));
        // (The other window's player: its own engine and queue, the same board.)
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut other, _tx, _lanes, state) = test_engine();
        other.chosen.store(u64::MAX, Ordering::SeqCst);
        *state.locked() = with_queue(vec![tune("yt:other"), tune("yt:other2")]);
        state.locked().index = Some(0);
        other.begin(0);
        assert!(!other.admit(Some(Provider::YouTube), 0), "asked while it isn't answering");
        // Due: the first to come takes the trial, the other waits.
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0]);
        other.begin(0);
        assert!(other.admit(Some(Provider::YouTube), 0) && other.trial.is_some());
        let before = one.asked.len();
        one.move_on();
        assert!(!one.pump() && one.asked.len() == before, "a second trial beside the first");
        // The window closes with its trial out: given back, the first's to take, once
        // the least between two trials has gone by (not at once: each takes a check).
        drop(other);
        one.move_on();
        assert!(!one.pump() && one.asked.len() == before, "a trial given back was due again at once");
        crate::resilience::testing::pass(crate::resilience::TRIAL_FLOOR_MS);
        one.move_on();
        assert!(one.pump());
        assert!(one.start().is_some() && one.engine.trial.is_some());
        // Skipped past before it says anything: given back again, counting neither way.
        one.press();
        one.engine.begin(one.engine.loads.load(Ordering::SeqCst));
        assert!(one.engine.trial.is_none());
        assert_eq!(crate::resilience::admit(Provider::YouTube), crate::resilience::Admit::No);
        crate::resilience::testing::pass(crate::resilience::TRIAL_FLOOR_MS);
        assert!(matches!(crate::resilience::admit(Provider::YouTube), crate::resilience::Admit::Trial(_)));
        assert_eq!(crate::resilience::testing::taken(), 3);
    }


    // ---- Waits, trials and songs kept out, through the player's real paths.

    /// A queue of one service's songs, that service holding noobify back (its own
    /// limit), under Repeat: all. Each song was turned away at once and the next of
    /// the same service started, round and round without end; with its breaker open
    /// and due, each was even let through as a trial first. Now nothing is let
    /// through as a trial while the service limits noobify, and a song turned away
    /// leads only to one that plays now: with none, the queue stops, saying why.
    /// Through `load_at`, the download's own refusal and `song_failed`.
    #[test]
    fn a_queue_of_a_held_services_songs_is_not_gone_round_and_round() {
        for breaker_due in [true, false] {
            let mut rig = Rig::new((0..4).map(|i| tune(&format!("soundcloud:99170{i}"))).collect());
            rig.state.locked().repeat = Repeat::All;
            if breaker_due {
                rig.open_breaker(Provider::SoundCloud, crate::resilience::BACKOFF_MS[0]);
            }
            crate::limits::tests::hold(&crate::limits::SOUNDCLOUD);
            *youtube::FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
            let starts = rig.real(40);
            *youtube::FAKE_DOWNLOAD.lock().unwrap() = None;
            assert!(starts <= 2, "breaker due {breaker_due}: {starts} songs started, one after another, of a service holding noobify back");
            let s = rig.state.locked();
            assert!(s.failed && !s.loading && s.error.is_some(), "it stops, saying why");
            assert_eq!(crate::resilience::testing::taken_of(Provider::SoundCloud), 0, "a trial let through while SoundCloud limits noobify");
        }
    }

    /// The breaker's side of the same: its trial is never let through while the service limits
    /// noobify; the wait is set again instead, and what is spent is nothing.
    #[test]
    fn no_trial_is_let_through_while_its_service_limits_noobify() {
        let rig = Rig::new(vec![tune("soundcloud:1")]);
        for (provider, gate) in [(Provider::SoundCloud, &crate::limits::SOUNDCLOUD), (Provider::YouTube, &crate::limits::YOUTUBE_MEDIA)] {
            rig.open_breaker(provider, crate::resilience::BACKOFF_MS[0]);
            crate::limits::tests::hold(gate);
            assert_eq!(crate::resilience::admit(provider), crate::resilience::Admit::No);
            assert!(crate::resilience::down(provider), "due again at once");
            crate::limits::tests::open(gate);
            crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] * 2);
            assert!(matches!(crate::resilience::admit(provider), crate::resilience::Admit::Trial(_)));
        }
        assert_eq!((crate::resilience::testing::taken(), crate::resilience::testing::taken_of(Provider::SoundCloud)), (1, 1));
    }

    /// A song of this PC's playing while the queue waits is never handed to a room:
    /// not with Discord's status alone (no party started), where it was. And a party
    /// that begins while one plays asks the player to end it. Through `share_from`,
    /// which is `share_playing` but for where the player and the settings come from.
    #[test]
    fn a_song_played_while_the_queue_waits_is_never_handed_to_a_room() {
        let (_keep, files) = Locals::new("res-share", 1);
        let state = Mutex::new(State { index: Some(0), ..with_queue(vec![tune("yt:a"), tune("yt:b")]) });
        (state.locked().loading, state.locked().playing) = (false, true);
        let handed = std::cell::RefCell::new(Vec::new());
        let hand = |now: Option<(&Track, u32, bool)>, _: &[Track], _: Option<Option<i64>>| handed.borrow_mut().push(now.map(|(t, ..)| t.uri.clone()));
        assert!(!crate::along::share_from(&state, false, true, true, &hand));
        assert_eq!(*handed.borrow(), [Some("yt:a".to_owned())]);
        state.locked().bridge(files[0].clone());
        (state.locked().loading, state.locked().playing) = (false, true);
        // Discord's status on, no party: no song goes to the room, and Discord is told
        // there is none (it showed the song before for as long as this lasted).
        assert!(!crate::along::share_from(&state, false, true, true, &hand));
        assert_eq!(*handed.borrow(), [Some("yt:a".to_owned()), None]);
        // A party on (it began meanwhile): nothing at all, and the player is to end it.
        assert!(crate::along::share_from(&state, true, false, true, &hand));
        assert!(crate::along::share_from(&state, true, true, true, &hand));
        assert_eq!(handed.borrow().len(), 2, "handed to the room: {:?}", handed.borrow());
        // Back on the queue's own song, it is shared as ever.
        state.locked().select(1);
        (state.locked().loading, state.locked().playing) = (false, true);
        assert!(!crate::along::share_from(&state, true, false, true, &hand));
        assert_eq!(handed.borrow().last(), Some(&Some("yt:b".to_owned())));
    }

    /// A host whose services are all down: no song of this PC's plays in the
    /// queue's place (everyone hears the host's queue). The queue's song waits, saying
    /// so plainly, is tried again as the breaker's trial comes due, and the music
    /// starts again by itself once one works. And a party begun while a song of this
    /// PC's plays ends it.
    #[test]
    fn a_host_waits_saying_so_and_starts_again_by_itself() {
        let (_keep, files) = Locals::new("res-host", 2);
        let mut rig = Rig::new((0..5).map(|i| tune(&format!("yt:{i}"))).collect());
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        crate::along::HOSTING_HERE.with(|h| h.set(Some(true)));
        rig.run(10, &always_down);
        {
            let s = rig.state.locked();
            assert!(!s.bridging(), "a song from a file here played in a party");
            assert!(s.failed && s.error.as_deref() == Some(crate::resilience::parked_words()), "{:?}", s.error);
        }
        assert_eq!(rig.asks_of(Provider::YouTube), crate::resilience::TRIP);
        // The trial comes due: tried again by itself, and it plays.
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] + 6_000);
        rig.move_on();
        assert!(rig.pump());
        assert_eq!(rig.start(), Some(Some(Provider::YouTube)));
        rig.plays();
        assert!(!rig.state.locked().failed && rig.state.locked().playing && !crate::resilience::down(Provider::YouTube));
        // Not hosting, a song of this PC's plays meanwhile; a party beginning ends it.
        let mut rig = Rig::new((0..5).map(|i| tune(&format!("yt:{i}"))).collect());
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        rig.run(10, &always_down);
        assert!(rig.state.locked().bridging());
        crate::along::HOSTING_HERE.with(|h| h.set(Some(true)));
        {
            let _in = rig._rt.enter();
            rig.engine.end_bridge(false);
        }
        let s = rig.state.locked();
        assert!(!s.bridging() && s.failed && !s.playing && s.error.as_deref() == Some(crate::resilience::parked_words()));
        assert!(s.current().is_some_and(|t| t.uri.starts_with("yt:")));
    }

    /// A guest never moves by itself: a song that can't be played stays, with why, and
    /// no trial is made behind anything. Its second failure by hand stays too.
    #[test]
    fn a_guest_never_moves_by_itself() {
        let (_keep, files) = Locals::new("res-guest", 1);
        let mut rig = Rig::new(vec![tune("yt:0"), tune("yt:1"), tune("yt:2")]);
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        for _ in 0..4 {
            assert!(rig.start().is_some());
            rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
            assert!(!rig.pump() && !rig.beat(), "a guest's player moved on by itself");
            let s = rig.state.locked();
            assert!(s.failed && s.index == Some(0) && !s.bridging());
        }
        rig.press();
        rig.start();
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        rig.press();
        rig.start();
        rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        assert!(!rig.beat() && rig.state.locked().index == Some(0));
        let _in = rig._rt.enter();
        TRIAL_AHEAD_HERE.with(|here| here.set(true));
        rig.open_breaker(Provider::SoundCloud, crate::resilience::BACKOFF_MS[0]);
        rig.state.locked().bridge(files[0].clone());
        rig.engine.trial_ahead();
        assert!(rig.engine.ahead_trial.is_none());
    }

    /// One file missing from a list of this PC's under Repeat: all. It failed once
    /// a lap, no song of this PC's playing ever ended the run of failures, and after
    /// eight laps the music stopped. Now any song that plays ends the run, and the
    /// missing file is kept out for the session: asked for once, and not offered again.
    /// A list of nothing but missing files still stops, saying why.
    #[test]
    fn a_missing_file_is_kept_out_and_the_music_goes_on() {
        let (_keep, files) = Locals::new("res-missing", 3);
        let gone = files[1].uri.clone();
        std::fs::remove_file(crate::local::entry(&gone).unwrap().path).unwrap();
        let mut rig = Rig::new(files.clone());
        rig.state.locked().repeat = Repeat::All;
        let mut tried = 0;
        for lap in 0..40 {
            let uri = rig.now();
            assert!(rig.start().is_some());
            if uri == gone {
                tried += 1;
                rig.fails(Failure::OWN);
            } else {
                rig.plays();
                rig.ends();
            }
            assert!(rig.pump(), "the music stopped at song {lap}: {:?}", rig.state.locked().error);
        }
        assert_eq!(tried, 1, "a file that isn't there was tried again every lap");
        assert!(crate::resilience::quarantined(&gone) && !playable_now(&files[1]) && turn_of(&files[1]) == Turn::Never);
        // Pressed, it is the listener's to try, and found again it is let back in.
        // Nothing but missing files: each is tried once, and it stops, saying why.
        let (_keep, files) = Locals::new("res-allmissing", 3);
        for t in &files {
            std::fs::remove_file(crate::local::entry(&t.uri).unwrap().path).unwrap();
        }
        let mut rig = Rig::new(files.clone());
        rig.state.locked().repeat = Repeat::All;
        let mut tried = 0;
        loop {
            assert!(rig.start().is_some() && tried < 10);
            tried += 1;
            rig.fails(Failure::OWN);
            rig.engine.youtube_event(rig.number, youtube::Event::Failed("This file isn't where it was".into()));
            if !rig.pump() {
                break;
            }
        }
        assert_eq!(tried, 3);
        let s = rig.state.locked();
        assert!(s.failed && !s.playing && s.error.as_deref().is_some_and(|e| !e.is_empty()));
    }

    /// With the hour's real checks (`youtube::player_check`, twenty kept back for
    /// the songs played): a trial of YouTube takes exactly one, a trial given back is
    /// not due again at once (so takes no second), and with twenty left none is taken
    /// and no trial is let through.
    #[test]
    fn a_trial_takes_one_of_the_hours_checks_and_none_of_the_last_twenty() {
        let mut rig = Rig::new((0..6).map(|i| tune(&format!("yt:{i}"))).collect());
        youtube::with_fresh_checks(|| {
            crate::resilience::testing::real_budget();
            rig.open_breaker(Provider::YouTube, crate::resilience::BACKOFF_MS[0]);
            let used = youtube::checks_used();
            assert_eq!(rig.start(), Some(Some(Provider::YouTube)));
            assert!(rig.engine.trial.is_some());
            assert_eq!(youtube::checks_used(), used + 1, "one check for the trial");
            // Skipped past: given back, and not due again at once.
            rig.press();
            rig.engine.begin(rig.engine.loads.load(Ordering::SeqCst));
            rig.engine.chosen.store(u64::MAX, Ordering::SeqCst);
            rig.engine.begin(rig.engine.loads.load(Ordering::SeqCst));
            assert!(rig.start().is_none(), "a trial given back was let through again at once");
            assert_eq!(youtube::checks_used(), used + 1);
            // Only the last twenty left: nothing is taken, and no trial is let through.
            while youtube::player_check(youtube::CHECKS_KEPT_FOR_SONGS).is_some() {}
            let used = youtube::checks_used();
            assert_eq!(youtube::checks_left_for(youtube::Spend::Playing("yt:9")).min(youtube::CHECKS_KEPT_FOR_SONGS), youtube::CHECKS_A_SONG.min(youtube::CHECKS_KEPT_FOR_SONGS), "the last twenty are there for the songs played");
            crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[5] * 2);
            assert!(crate::resilience::due(Provider::YouTube));
            rig.pump();
            assert!(rig.start().is_none(), "a trial was let through on one of the last twenty");
            assert_eq!(youtube::checks_used(), used);
            assert!(crate::resilience::down(Provider::YouTube));
        });
    }

    /// What is fetched ahead: only songs whose turn would be taken now. One kept
    /// out for the session was asked for again every lap; one whose service isn't
    /// answering too. And nothing at all while a song of this PC's plays in place of
    /// the queue's. Through `Engine::ahead` and `youtube::ahead`.
    #[test]
    fn a_song_kept_out_or_waiting_is_not_fetched_ahead() {
        let (_keep, files) = Locals::new("res-ahead", 4);
        let rig = Rig::new(files.clone());
        let key = |t: &Track| youtube::key_of(&youtube::source_for(t, true).unwrap());
        rig.engine.ahead(&files[0]);
        assert!(youtube::fetched_ahead(&key(&files[1])) && youtube::fetched_ahead(&key(&files[2])));
        crate::resilience::quarantine(&files[1].uri);
        rig.engine.ahead(&files[0]);
        assert!(!youtube::fetched_ahead(&key(&files[1])), "a song kept out was fetched ahead");
        assert!(youtube::fetched_ahead(&key(&files[2])));
        // A song of this PC's playing in place of the queue's: nothing of the queue's.
        rig.state.locked().bridge(files[3].clone());
        rig.engine.ahead(&files[3]);
        assert!(!youtube::fetched_ahead(&key(&files[2])) && !youtube::fetched_ahead(&key(&files[1])));
        youtube::ahead(None, Vec::new());
    }

    /// A song owed is one entry of the queue, and where the queue goes on from
    /// after it is another: neither is "the first song of that name". With a song in
    /// the queue twice, the queue went back to the first of the two and played on
    /// from there again.
    #[test]
    fn a_song_owed_and_where_the_queue_goes_on_are_entries_not_names() {
        let mut rig = Rig::new(vec![tune("yt:a"), tune("soundcloud:x"), tune("yt:a"), tune("yt:b")]);
        rig.open_breaker(Provider::SoundCloud, 0);
        let mut went = Vec::new();
        for step in 0..4 {
            assert!(rig.start().is_some(), "{step}");
            rig.plays();
            went.push(rig.state.locked().index.unwrap());
            if step == 1 {
                // SoundCloud answers again while the second "yt:a" plays.
                crate::resilience::played("soundcloud:other", Some(Provider::SoundCloud), None);
            }
            rig.ends();
            if !rig.pump() {
                break;
            }
        }
        assert_eq!(went, [0, 2, 1, 3], "the queue went back");
        assert!(rig.state.locked().ended);
    }

    /// An entry keeps who it is through what is put in and taken out around it,
    /// and through shuffle; Clear lets go of what was owed and of where the queue was
    /// to go back to; and the listener going Back lets go of that too.
    #[test]
    fn an_entry_owed_survives_edits_and_is_let_go_of_by_clear_and_back() {
        let rig = Rig::new(vec![tune("yt:a"), tune("soundcloud:x"), tune("yt:b"), tune("soundcloud:x"), tune("yt:c")]);
        rig.open_breaker(Provider::SoundCloud, 0);
        let mut s = rig.state.locked();
        // Passed over: the second "soundcloud:x", at 3.
        s.index = Some(2);
        s.owe(3);
        s.insert_next(tune("yt:new"));
        s.take_out(0);
        s.set_shuffle(true);
        s.set_shuffle(false);
        crate::resilience::played("soundcloud:other", Some(Provider::SoundCloud), None);
        assert_eq!(s.queue.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["soundcloud:x", "yt:b", "yt:new", "soundcloud:x", "yt:c"]);
        assert_eq!(s.owed_due(), Some(3), "the entry owed was taken for the other of its name");
        // It plays, the queue to go back to where it was; Back is the listener's own move.
        let cur = s.index;
        assert!(s.advance(true) && s.index == Some(3) && s.going.detour.is_some());
        s.back();
        assert!(s.going.detour.is_none(), "Back left where the queue was to go back to");
        // Clear: nothing cleared is owed, or gone back to.
        s.index = cur;
        s.owe(3);
        s.going.detour = s.going.tags.first().copied().zip(Some("soundcloud:x".to_owned()));
        s.clear_upcoming();
        assert!(s.going.owed.is_empty() && s.going.detour.is_none(), "Clear left a song owed");
        assert_eq!(s.going.tags.len(), s.queue.len());
        // (A queue changed by what keeps no tags owes nothing, and goes nowhere back.)
        s.owe(0);
        s.queue.push(tune("yt:late"));
        assert_eq!(s.owed_due(), None);
        assert!(s.going.owed.is_empty() && s.going.tags.len() == s.queue.len());
    }

    /// The small ones. Space or Play in the beat after a second failure doesn't bring
    /// the song back: it is being moved on from. And a song that failed long ago is not
    /// failing "a second time": it stays, theirs to try again.
    #[test]
    fn a_retired_song_is_not_brought_back_and_an_old_failure_is_not_the_first_of_two() {
        let mut rig = Rig::new(vec![tune("yt:0"), tune("yt:1")]);
        let handle = PlayerHandle { state: rig.state.clone(), tx: rig.engine.tx.clone(), loads: rig.engine.loads.clone(), chosen: rig.engine.chosen.clone(), volume: Default::default() };
        let fail = |rig: &mut Rig| {
            rig.press();
            assert!(rig.start().is_some());
            rig.fails(Failure::of(Provider::YouTube, Fault::Passing));
        };
        fail(&mut rig);
        assert!(rig.state.locked().can_retry());
        // Hours on, the same song fails again: a first failure again.
        crate::resilience::testing::pass(crate::resilience::SECOND_FAILURE_WITHIN_MS);
        fail(&mut rig);
        assert!(rig.state.locked().can_retry(), "two failures hours apart were taken as the second");
        assert_ne!(rig.state.locked().error.as_deref(), Some(crate::resilience::MOVING_ON));
        // Soon after: the second, said so, and moving on after the beat.
        crate::resilience::testing::pass(crate::resilience::SECOND_FAILURE_WITHIN_MS - 1);
        fail(&mut rig);
        assert!(!rig.state.locked().can_retry() && rig.state.locked().error.as_deref() == Some(crate::resilience::MOVING_ON));
        let loads = rig.engine.loads.load(Ordering::SeqCst);
        handle.toggle();
        handle.retry();
        assert_eq!(rig.engine.loads.load(Ordering::SeqCst), loads, "Play in the beat brought a retired song back");
        assert!(rig.beat() && rig.now() == "yt:1");
        // With nowhere to move on to, it stays, and may be tried again.
        let mut rig = Rig::new(vec![tune("yt:only")]);
        fail(&mut rig);
        fail(&mut rig);
        assert!(!rig.state.locked().can_retry());
        assert!(!rig.beat());
        assert!(rig.state.locked().can_retry());
    }

    /// Autoplay and a radio never bring a kept-out song back: put into the queue again
    /// (as autoplay's pick, or in a radio's list), it is passed over when its turn
    /// comes by itself, in order and shuffled, and is not fetched ahead.
    #[test]
    fn autoplay_and_radio_never_bring_back_a_song_kept_out() {
        let (_keep, files) = Locals::new("res-auto", 3);
        for shuffle in [false, true] {
            let mut rig = Rig::new(vec![files[0].clone()]);
            crate::resilience::quarantine("yt:dead");
            {
                let mut s = rig.state.locked();
                s.repeat = Repeat::All;
                // Autoplay picks it again, and a radio's songs come with it among them.
                s.append(vec![tune("yt:dead")]);
                s.auto.insert("yt:dead".into());
                s.append(vec![files[1].clone(), tune("yt:dead"), files[2].clone()]);
                if shuffle {
                    s.set_shuffle(true);
                }
            }
            rig.run(30, &|_, _, _| Ok(()));
            assert!(rig.played.len() >= 25 && !rig.played.iter().any(|u| u == "yt:dead"), "shuffle {shuffle}");
            assert!(rig.asked.is_empty());
            assert!(!rig.engine.coming(8).is_empty());
            rig.engine.ahead(&files[0]);
            assert!(!youtube::fetched_ahead("yt:dead") && !youtube::fetched_ahead("dead"));
            youtube::ahead(None, Vec::new());
        }
    }

    /// No silence during a trial. While a song of this PC's plays in place of the
    /// queue's, the trial's song is fetched into the bank behind it: one trial, one
    /// unit of the allowance. Arrived, the breaker closes and the song plays when the
    /// song of this PC's ends, from the bank, with nothing more asked. Through
    /// `trial_ahead`, the real download (a fake yt-dlp) and `trial_done`.
    #[test]
    fn a_trial_is_made_behind_a_song_of_this_pcs_never_as_silence() {
        let (_keep, files) = Locals::new("res-b8", 2);
        let mut rig = Rig::new(vec![tune("youtube:b8trialAAA1"), tune("youtube:b8trialBBB1"), tune("youtube:b8trialCCC1"), tune("youtube:b8trialDDD1")]);
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        let asked = |page: &str| youtube::FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == page).count();
        youtube::FAKE_PAGES.lock().unwrap().push(("b8trialCCC1".into(), "echo some audio of the song".into()));
        // (Anything else asked for is answered here too, with nothing: never for real.)
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        TRIAL_AHEAD_HERE.with(|here| here.set(true));
        rig.run(crate::resilience::TRIP, &always_down);
        // (The song the queue waits on: the third, at which YouTube's breaker opened.)
        assert!(rig.state.locked().bridging() && rig.asks_of(Provider::YouTube) == crate::resilience::TRIP);
        // The song of this PC's plays; the trial comes due behind it.
        assert_eq!(rig.start(), Some(None));
        rig.plays();
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] + 6_000);
        let bridge = rig.now();
        rig.take_up(&|rig| rig.engine.ahead_trial.is_some() || asked("b8trialCCC1") > 0);
        rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        assert!(rig.engine.ahead_trial.is_none(), "the trial never ended");
        assert!(!crate::resilience::down(Provider::YouTube), "it came, and the breaker stayed open");
        assert_eq!((asked("b8trialCCC1"), crate::resilience::testing::taken()), (1, 1));
        // The song of this PC's plays on to its end: no cut, no silence.
        assert!(rig.now() == bridge && rig.state.locked().playing && rig.state.locked().bridging());
        rig.ends();
        assert!(rig.pump());
        assert_eq!(rig.now(), "youtube:b8trialCCC1");
        // From the bank: nothing asked of YouTube, no second trial, no second request.
        assert_eq!(rig.start(), Some(None), "asked for again");
        rig.plays();
        assert_eq!((asked("b8trialCCC1"), crate::resilience::testing::taken()), (1, 1));
        youtube::FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "b8trialCCC1");
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = None;
    }

    /// The trial behind a song of this PC's fails: the next, longer wait is set and
    /// the songs of this PC's play on. A song picked by hand cancels one that is out,
    /// and what it brings later changes nothing.
    #[test]
    fn a_trial_behind_a_song_that_fails_or_is_cancelled_leaves_the_music_playing() {
        let (_keep, files) = Locals::new("res-b8f", 2);
        let mut rig = Rig::new(vec![tune("youtube:b8failAAAA1"), tune("youtube:b8failBBBB1"), tune("youtube:b8failCCCC1"), tune("youtube:b8failDDDD1")]);
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        youtube::FAKE_PAGES.lock().unwrap().push(("b8failCCCC1".into(), "exit 1".into()));
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        TRIAL_AHEAD_HERE.with(|here| here.set(true));
        rig.run(crate::resilience::TRIP, &always_down);
        assert!(rig.state.locked().bridging());
        assert_eq!(rig.start(), Some(None));
        rig.plays();
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] + 6_000);
        let bridge = rig.now();
        rig.take_up(&|rig| rig.engine.ahead_trial.is_some());
        assert!(rig.engine.ahead_trial.is_some() && crate::resilience::testing::taken() == 1);
        rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        assert!(rig.engine.ahead_trial.is_none(), "the trial never ended");
        assert!(crate::resilience::down(Provider::YouTube));
        let wait = crate::resilience::due_in().unwrap();
        assert!(wait > std::time::Duration::from_millis(crate::resilience::BACKOFF_MS[0] + 6_000), "the next wait is no longer: {wait:?}");
        assert!(rig.now() == bridge && rig.state.locked().playing, "the song from a file here stopped");
        assert_eq!(crate::resilience::testing::taken(), 1);
        // The next trial, out for a while; the listener picks a song meanwhile.
        youtube::FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "b8failCCCC1");
        youtube::FAKE_PAGES.lock().unwrap().push(("b8failCCCC1".into(), youtube::slowly(&["wait 3", "exit 1"])));
        crate::resilience::testing::pass(wait.as_millis() as u64 + 1);
        {
            let _in = rig._rt.enter();
            rig.engine.trial_ahead();
        }
        assert!(rig.engine.ahead_trial.is_some() && crate::resilience::testing::taken() == 2);
        rig.state.locked().go_to(0);
        rig.press();
        rig.engine.begin(rig.engine.loads.load(Ordering::SeqCst));
        assert!(rig.engine.ahead_trial.is_none() && rig.now() == "youtube:b8failAAAA1" && rig.engine.listener);
        let due = crate::resilience::due_in();
        rig.take_up(&|_| false);
        assert_eq!(crate::resilience::due_in(), due, "a cancelled trial's late word changed the breaker");
        youtube::FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "b8failCCCC1");
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = None;
    }

    /// Up to where a trial is out behind a song from a file here: a queue of four of
    /// YouTube's songs (their ids begin with `tag`), its breaker opened at the third,
    /// which the queue waits on; `locals` files here to play meanwhile; and `page`,
    /// what the fake download answers for that third song. With the rig: the files'
    /// keeper, the files, and the third song's id.
    fn trial_out(tag: &str, locals: usize, page: &str) -> (Rig, Locals, Vec<Track>, String) {
        let (keep, files) = Locals::new(tag, locals);
        let ids: Vec<String> = ["AAA1", "BBB1", "CCC1", "DDD1"].iter().map(|end| format!("{tag}{end}")).collect();
        let mut rig = Rig::new(ids.iter().map(|id| tune(&format!("youtube:{id}"))).collect());
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        youtube::FAKE_PAGES.lock().unwrap().push((ids[2].clone(), page.to_owned()));
        // (Anything else asked for is answered here too, with nothing: never for real.
        // And the download's own guard is not what these are about.)
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        *youtube::GUARD_WAITS.lock().unwrap() = Some((std::time::Duration::from_secs(30), std::time::Duration::from_secs(30)));
        TRIAL_AHEAD_HERE.with(|here| here.set(true));
        rig.run(crate::resilience::TRIP, &always_down);
        assert!(rig.state.locked().bridging());
        assert_eq!(rig.start(), Some(None));
        rig.plays();
        crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] + 6_000);
        rig.take_up(&|rig| rig.engine.ahead_trial.is_some());
        assert!(rig.engine.ahead_trial.is_some() && crate::resilience::testing::taken() == 1, "no trial was taken");
        (rig, keep, files, ids[2].clone())
    }

    fn trial_over(id: &str) {
        youtube::FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != id);
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = None;
        *youtube::GUARD_WAITS.lock().unwrap() = None;
        youtube::FAKE_NO_ROOM.with(|no| no.set(false));
    }

    impl Rig {
        fn handle(&self) -> PlayerHandle {
            PlayerHandle { state: self.state.clone(), tx: self.engine.tx.clone(), loads: self.engine.loads.clone(), chosen: self.engine.chosen.clone(), volume: Default::default() }
        }

        /// `take_up`, for `ms`.
        fn take_up_for(&mut self, ms: u64) -> bool {
            let begun = Instant::now();
            self.take_up(&|_| begun.elapsed() >= std::time::Duration::from_millis(ms))
        }

        /// The trial out is given back and gone, and what it says later changes
        /// nothing: the breaker is as it is now when its download has long ended.
        fn trial_given_back(&mut self, id: &str) {
            assert!(self.engine.ahead_trial.is_none(), "the trial is still out");
            assert!(crate::resilience::down(Provider::YouTube) && !crate::resilience::due(Provider::YouTube), "given back, it is due again at once");
            let due = crate::resilience::due_in();
            assert!(due.is_some_and(|wait| wait <= std::time::Duration::from_millis(crate::resilience::TRIAL_FLOOR_MS)), "{due:?}");
            self.take_up_for(4500);
            assert_eq!(crate::resilience::due_in(), due, "its late word changed the breaker");
            assert_eq!(crate::resilience::testing::taken(), 1);
            // (Asked once at most: cancelled at once, it may not have been asked yet.)
            let asked = youtube::FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == id).count();
            assert!(asked <= 1, "asked {asked} times");
        }
    }

    /// The trial behind a song from a file here outlived its reason. A party begun
    /// meanwhile (through `along::share_from` and `PlayerHandle::end_bridge`) cancels it
    /// and gives its token back; what it brings later changes nothing.
    #[test]
    fn a_party_begun_cancels_the_trial_behind_a_song_from_a_file() {
        let (mut rig, _keep, _files, id) = trial_out("b2party", 2, &youtube::slowly(&["wait 3", "exit 1"]));
        crate::along::HOSTING_HERE.with(|h| h.set(Some(true)));
        assert!(crate::along::share_from(&rig.state, true, false, true, &|_, _, _| panic!("shared")));
        rig.handle().end_bridge();
        rig.take_up(&|rig| !rig.state.locked().bridging());
        assert!(!rig.state.locked().bridging() && !rig.state.locked().playing);
        rig.trial_given_back(&id);
        trial_over(&id);
    }

    /// Joining someone as a guest (`along::follow_as`) ends the song from a file here
    /// and cancels the trial behind it, with the room saying nothing yet (paused, or
    /// empty): nothing is started here, and nothing moves by itself.
    #[test]
    fn joining_as_a_guest_ends_the_song_from_a_file_and_its_trial() {
        let (mut rig, _keep, _files, id) = trial_out("b2guest", 2, &youtube::slowly(&["wait 3", "exit 1"]));
        let room = crate::along::Room { door: "d".repeat(22), token: "t".repeat(22) };
        crate::along::follow_as(room, false, Some(rig.handle()));
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        let started = rig.take_up(&|rig| !rig.state.locked().bridging());
        {
            let s = rig.state.locked();
            assert!(!s.bridging() && !s.playing && !s.loading && !started, "a guest's player went on by itself");
        }
        assert!(rig.engine.yt.is_none(), "the song from a file here plays on");
        rig.trial_given_back(&id);
        assert!(!rig.pump() && !rig.state.locked().playing);
        trial_over(&id);
    }

    /// Next, while a song from a file here plays and nothing of the queue's does, goes
    /// to another one (it did nothing), the trial going on behind it: its song is
    /// still owed. With one file only, that one starts again.
    #[test]
    fn next_goes_to_another_song_from_a_file_and_the_trial_goes_on() {
        let (mut rig, _keep, _files, id) = trial_out("b2nexts", 2, &youtube::slowly(&["wait 3", "exit 1"]));
        let was = rig.now();
        rig.handle().next();
        assert!(rig.take_up(&|rig| rig.now() != was), "Next did nothing");
        assert!(rig.now() != was && rig.state.locked().bridging() && crate::local::is_local(&rig.now()), "{}", rig.now());
        assert!(rig.engine.ahead_trial.is_some() && !rig.engine.listener, "the trial was cancelled by Next");
        assert_eq!(crate::resilience::testing::taken(), 1);
        rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        trial_over(&id);
        // One file only: it starts again.
        let (mut rig, _keep, files, id) = trial_out("b2nexto", 1, &youtube::slowly(&["wait 3", "exit 1"]));
        let loads = rig.engine.loads.load(Ordering::SeqCst);
        rig.handle().next();
        assert!(rig.take_up(&|rig| rig.engine.loads.load(Ordering::SeqCst) != loads), "Next did nothing with one file");
        assert!(rig.now() == files[0].uri && rig.state.locked().bridging() && rig.engine.ahead_trial.is_some());
        rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        trial_over(&id);
    }

    /// The song the trial is fetched for cleared from the queue (Clear upcoming), or
    /// taken out of it: the trial is cancelled and given back.
    #[test]
    fn a_trial_for_a_song_cleared_or_taken_out_is_cancelled() {
        for clear in [true, false] {
            let (mut rig, _keep, _files, id) = trial_out(if clear { "b2clear" } else { "b2taken" }, 2, &youtube::slowly(&["wait 3", "exit 1"]));
            // (The queue's own song is the first again; the third is owed, and to come.)
            rig.state.locked().index = Some(0);
            assert!(rig.engine.trial_wanted());
            if clear {
                let gone = rig.handle().clear_upcoming();
                assert!(gone.songs.iter().any(|t| t.uri.ends_with(&id)));
            } else {
                rig.handle().remove(2);
                assert!(!rig.state.locked().queue.iter().any(|t| t.uri.ends_with(&id)));
            }
            rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
            rig.trial_given_back(&id);
            assert!(rig.state.locked().bridging() && rig.state.locked().playing, "the song from a file here stopped");
            trial_over(&id);
        }
    }

    /// The window closed (the player let go of) with a trial out: its download is
    /// stopped, and its token given back.
    #[test]
    fn a_player_let_go_of_stops_its_trial() {
        // (The services' gates held past the rig: what is faked for it is this test's.)
        let _gates = Gates::take();
        let late = std::env::temp_dir().join(format!("nb-player-trial-late-{}", std::process::id()));
        let _ = std::fs::remove_file(&late);
        let (rig, _keep, _files, id) = trial_out("b2close", 1, &youtube::slowly(&["wait 2", &format!("echo late > \"{}\"", late.display())]));
        drop(rig);
        assert!(crate::resilience::down(Provider::YouTube) && !crate::resilience::due(Provider::YouTube));
        std::thread::sleep(std::time::Duration::from_secs(4));
        assert!(!late.exists(), "its download ran on after the player was gone");
        trial_over(&id);
    }

    /// Paused by the listener while the trial is out: the trial may finish, and the
    /// breaker closes, but nothing starts by itself. The song from a file here stays
    /// paused where it is.
    #[test]
    fn a_trial_that_comes_while_paused_starts_nothing() {
        let (mut rig, _keep, _files, id) = trial_out("b2pause", 2, &youtube::slowly(&["wait 1", "echo some audio of the song"]));
        let was = rig.now();
        // (Pause as the listener presses it; the sound, here a stand-in, says it is.)
        rig.handle().toggle();
        rig.take_up_for(100);
        {
            let _in = rig._rt.enter();
            rig.engine.youtube_event(rig.number, youtube::Event::Paused(0));
        }
        assert!(!rig.state.locked().playing);
        let started = rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        assert!(rig.engine.ahead_trial.is_none() && !crate::resilience::down(Provider::YouTube), "the trial did not finish");
        let started = started | rig.take_up_for(600);
        let s = rig.state.locked();
        assert!(!started && !s.playing && !s.loading && s.bridging(), "playback started by itself while paused");
        drop(s);
        assert_eq!(rig.now(), was);
        trial_over(&id);
    }

    /// A full or stopped bank is looked at before the trial is taken: no token, none
    /// of the hour's checks, nothing asked. With room again, the trial is taken.
    #[test]
    fn a_bank_with_no_room_takes_no_trial_and_spends_no_check() {
        let (_keep, files) = Locals::new("b2room", 1);
        let mut rig = Rig::new(["AAA1", "BBB1", "CCC1", "DDD1"].iter().map(|end| tune(&format!("youtube:b2roomy{end}"))).collect());
        BRIDGE_SONGS.with(|b| *b.borrow_mut() = files.clone());
        youtube::FAKE_PAGES.lock().unwrap().push(("b2roomyCCC1".into(), "echo some audio of the song".into()));
        *youtube::FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        TRIAL_AHEAD_HERE.with(|here| here.set(true));
        rig.run(crate::resilience::TRIP, &always_down);
        assert_eq!(rig.start(), Some(None));
        youtube::FAKE_NO_ROOM.with(|no| no.set(true));
        youtube::with_fresh_checks(|| {
            crate::resilience::testing::real_budget();
            rig.plays();
            crate::resilience::testing::pass(crate::resilience::BACKOFF_MS[0] + 6_000);
            let used = youtube::checks_used();
            rig.take_up_for(600);
            {
                let _in = rig._rt.enter();
                rig.engine.trial_ahead();
            }
            assert!(rig.engine.ahead_trial.is_none(), "a trial was taken for a bank with no room");
            assert_eq!(youtube::checks_used(), used, "a check was spent");
            assert!(crate::resilience::due(Provider::YouTube), "the trial is no longer due");
            let asked = youtube::FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == "b2roomyCCC1").count();
            assert_eq!(asked, 0);
            // Room again: taken, with its one check.
            youtube::FAKE_NO_ROOM.with(|no| no.set(false));
            {
                let _in = rig._rt.enter();
                rig.engine.trial_ahead();
            }
            assert!(rig.engine.ahead_trial.is_some());
            assert_eq!(youtube::checks_used(), used + 1);
            rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
            assert!(!crate::resilience::down(Provider::YouTube));
        });
        trial_over("b2roomyCCC1");
    }

    /// A song coming slowly keeps its trial: the player, its holder, keeps the token
    /// for as long as the download says it is coming, well past the time a trial may
    /// otherwise be out, and the breaker closes when the whole file is in the bank.
    #[test]
    fn a_slow_trial_keeps_its_token_until_the_whole_song_is_here() {
        let (mut rig, _keep, _files, id) = trial_out("b1slows", 2, &youtube::slowly(&["echo the first of it", "wait 1", "echo more of it", "wait 1", "echo more of it", "wait 1", "echo the last of it"]));
        // (Each second here is fifty on the breakers' clock: well over the ninety a
        // trial may be out with nothing said, while the song is still coming.)
        for _ in 0..2 {
            rig.take_up_for(1100);
            crate::resilience::testing::pass(50_000);
        }
        assert!(rig.engine.ahead_trial.is_some(), "the song came too soon for this to show anything");
        rig.take_up(&|rig| rig.engine.ahead_trial.is_none());
        assert!(rig.engine.ahead_trial.is_none(), "the trial never ended");
        assert!(!crate::resilience::down(Provider::YouTube), "the whole song came, and the breaker stayed open");
        assert_eq!(crate::resilience::testing::taken(), 1);
        let asked = youtube::FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == id).count();
        assert_eq!(asked, 1);
        trial_over(&id);
    }

    /// A song of this PC's playing while the queue waits is the song now, never one of
    /// the queue's: not what a party or a saved queue is given, and not what Repeat one
    /// plays again.
    #[test]
    fn a_song_played_while_the_queue_waits_is_never_one_of_the_queues() {
        let (_keep, files) = Locals::new("res-bridge", 1);
        let mut s = with_queue(vec![tune("yt:a"), tune("yt:b")]);
        s.index = Some(0);
        s.repeat = Repeat::Track;
        s.bridge(files[0].clone());
        assert_eq!(s.current().map(|t| t.uri.as_str()), Some(files[0].uri.as_str()));
        assert!(s.queue.len() == 2 && s.index == Some(0) && s.bridging());
        // The listener picking a song of the queue's ends it.
        s.go_to(1);
        assert!(!s.bridging() && s.current().is_some_and(|t| t.uri == "yt:b"));
    }

    #[test]
    fn what_is_said_of_a_song_passed_over() {
        assert_eq!(skipped_words("Some Song", "This video is private"), "Skipped \"Some Song\": This video is private");
        assert_eq!(skipped_words("", "This video is private"), "Skipped a song: This video is private");
    }

    /// With Spotify unreachable (down, or its sign-in expired), it isn't waited on again
    /// for every read in a row.
    #[test]
    fn with_spotify_unreachable_it_is_left_alone_for_a_while() {
        // The back-off: not tried again at once, tried once it has passed.
        use std::time::Duration;
        let (mut down, at) = (SpotifyDown::default(), Instant::now());
        assert!(down.holds(at).is_none(), "never failed");
        down.failed(at, "no answer".into());
        assert_eq!(down.holds(at + Duration::from_secs(1)), Some("no answer"));
        assert!(down.holds(at + SPOTIFY_BACKOFF - Duration::from_secs(1)).is_some(), "left alone meanwhile");
        assert!(down.holds(at + SPOTIFY_BACKOFF).is_none(), "tried again");
        assert!(SPOTIFY_BACKOFF <= Duration::from_secs(300), "a short back-off");
    }

    /// Spotify failing again and again is left alone longer each time, 2, 4, then 8
    /// minutes and no longer; connecting, or this PC coming back online, starts over.
    #[test]
    fn the_spotify_back_off_grows_to_its_cap_and_starts_over() {
        use std::time::Duration;
        let (mut down, at) = (SpotifyDown::default(), Instant::now());
        let mut waits = Vec::new();
        for _ in 0..5 {
            down.failed(at, "no answer".into());
            waits.push(down.wait().as_secs());
            assert!(down.holds(at + down.wait() - Duration::from_secs(1)).is_some() && down.holds(at + down.wait()).is_none());
        }
        assert_eq!(waits, [120, 240, 480, 480, 480]);
        assert_eq!(SPOTIFY_BACKOFF_MOST.as_secs(), 480);
        // Connected (see `Engine::connected`): nothing held, and the next failure is the first.
        down.clear();
        assert!(down.holds(at).is_none());
        down.failed(at, "no answer".into());
        assert_eq!(down.wait().as_secs(), 120);
        // Back online (`Cmd::Connect` clears it): the next read tries Spotify at once.
        down.failed(at, "no answer".into());
        assert!(down.holds(at + Duration::from_secs(5)).is_some());
        down.clear();
        assert!(down.holds(at + Duration::from_secs(5)).is_none() && down.failures == 0);
    }

    /// librespot's own allowance (300 asks, 10 more a second, the rest turned away at
    /// once, the music's own asks too), simulated: 2,000 songs looked up through
    /// `LOOKUP_PACE`'s pace, each ask taken from it, never leave it under
    /// `PLAYBACK_RESERVE`, and a song's own ask, made at any moment, always gets through.
    /// Paced as before (16 at once, ~150 ms each, no pace at all), it ran dry within
    /// seconds and the song was refused.
    #[test]
    fn two_thousand_songs_looked_up_never_spend_the_musics_share_of_spotifys_allowance() {
        let start = Instant::now();
        let ms = |n: u64| start + std::time::Duration::from_millis(n);
        // Old: 16 at once, 150 ms each, ~107 asks a second with no pace.
        let mut shared = Bucket::new(SPOTIFY_BUCKET, SPOTIFY_REFILL_PER_SEC, start);
        let (mut t, mut dry) = (0u64, false);
        for n in 0..2000u64 {
            t = n / 16 * 150;
            if shared.take(ms(t)).is_err() {
                dry = true;
                break;
            }
        }
        assert!(dry && t < 5_000, "unpaced, the allowance ran dry within seconds (at {t} ms)");
        // New: each ask waits its turn at the pace, then takes from the allowance; a
        // song's own probe every 250 ms, and the least ever left, kept.
        let mut shared = Bucket::new(SPOTIFY_BUCKET, SPOTIFY_REFILL_PER_SEC, start);
        let mut pace = Bucket::new(LOOKUP_BURST, LOOKUP_PER_SEC, start);
        let (mut t, mut least, mut probes, mut next_probe) = (0u64, SPOTIFY_BUCKET, 0, 0u64);
        let mut asked = 0;
        while asked < 2000 {
            while next_probe <= t {
                assert!(shared.take(ms(next_probe)).is_ok(), "the song's own ask was turned away at {next_probe} ms");
                probes += 1;
                next_probe += 250;
            }
            match pace.take(ms(t)) {
                Ok(()) => {
                    assert!(shared.take(ms(t)).is_ok(), "a song looked up was turned away at {t} ms");
                    asked += 1;
                    least = least.min(shared.left(ms(t)));
                }
                Err(wait) => t += wait.as_millis().max(1) as u64,
            }
        }
        assert!(least >= SPOTIFY_BUCKET * PLAYBACK_RESERVE, "only {least} of {SPOTIFY_BUCKET} left for the music");
        assert!(probes > 1000, "the probe ran throughout ({probes})");
        // A song getting ready holds the looking up back altogether.
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let song = crate::jobs::song_waited();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let held = rt.block_on(async { tokio::time::timeout(std::time::Duration::from_millis(400), lookup_turn()).await.is_err() });
        assert!(held, "a song looked up while a song was getting ready");
        drop(song);
        let went = rt.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(2), lookup_turn()).await.is_ok() });
        assert!(went, "still held once the song was ready");
    }

    /// A blend lasts the crossfade asked for, never more than a third of either song,
    /// and none at all into or out of a song under 15 s or under twice the crossfade.
    #[test]
    fn a_crossfade_is_clamped_to_the_songs_and_off_for_short_ones() {
        assert_eq!(effective_crossfade_ms(0, 200_000, 200_000), 0, "off");
        assert_eq!(effective_crossfade_ms(6_000, 200_000, 200_000), 6_000);
        assert_eq!(effective_crossfade_ms(12_000, 200_000, 0), 12_000, "the next's length not known");
        assert_eq!(effective_crossfade_ms(12_000, 30_000, 200_000), 10_000, "a third of the song playing");
        assert_eq!(effective_crossfade_ms(12_000, 200_000, 18_000), 6_000, "a third of the next");
        assert_eq!(effective_crossfade_ms(12_000, 14_999, 200_000), 0, "under 15 s");
        assert_eq!(effective_crossfade_ms(12_000, 23_999, 200_000), 0, "under twice the crossfade");
        assert_eq!(effective_crossfade_ms(12_000, 24_000, 200_000), 8_000);
        // Repeat one: the song into itself, both its own length.
        assert_eq!(effective_crossfade_ms(12_000, 60_000, 60_000), 12_000);
        // (The setting itself, 0 to 12 s, is the process's: not changed by a test.)
        assert_eq!(CROSSFADE_MAX_SECS, 12);
    }

    /// Songs of one album played straight through run on without a blend; shuffled, on
    /// Repeat one, from a playlist, or from another album, they blend.
    #[test]
    fn an_album_played_in_order_stays_gapless_and_the_rest_blend() {
        let from = |kind: crate::Kind| Some(Arc::new(crate::jump::Source { kind, card: Card { id: "list".into(), ..Default::default() } }));
        let song = |uri: &str, album: &str, kind: crate::Kind| Track { uri: uri.into(), album_id: album.into(), from: from(kind), duration_ms: 200_000, ..Default::default() };
        let (a, b) = (song("a", "al1", crate::Kind::Album), song("b", "al1", crate::Kind::Album));
        assert!(album_runs_on(false, Repeat::Off, &a, &b));
        assert!(album_runs_on(false, Repeat::All, &a, &b));
        assert!(!album_runs_on(true, Repeat::Off, &a, &b), "shuffled");
        assert!(!album_runs_on(false, Repeat::Track, &a, &a), "Repeat one");
        let (p, q) = (song("a", "al1", crate::Kind::Playlist), song("b", "al1", crate::Kind::Playlist));
        assert!(!album_runs_on(false, Repeat::Off, &p, &q), "a playlist");
        assert!(!album_runs_on(false, Repeat::Off, &a, &song("c", "al2", crate::Kind::Album)), "another album");
        let none = |uri: &str| Track { uri: uri.into(), from: from(crate::Kind::Album), ..Default::default() };
        assert!(!album_runs_on(false, Repeat::Off, &none("x"), &none("y")), "no album known");
        // All told: the album bars it; so does a party, a music video, Spotify's own
        // stream, or a next song not here. Repeat one blends.
        assert_eq!(crossfade_for(6_000, 200_000, 200_000, CrossfadeBars { album: album_runs_on(false, Repeat::Off, &a, &b), ..Default::default() }), 0);
        assert_eq!(crossfade_for(6_000, 200_000, 200_000, CrossfadeBars { album: album_runs_on(false, Repeat::Track, &a, &a), ..Default::default() }), 6_000);
        for bars in [CrossfadeBars { party: true, ..Default::default() }, CrossfadeBars { video: true, ..Default::default() }, CrossfadeBars { spotify: true, ..Default::default() }, CrossfadeBars { not_here: true, ..Default::default() }] {
            assert_eq!(crossfade_for(6_000, 200_000, 200_000, bars), 0);
        }
        assert_eq!(crossfade_for(6_000, 200_000, 200_000, CrossfadeBars::default()), 6_000);
    }

    /// The song fading out under the next moved the queue on as the blend began: its
    /// end (or anything else it says) never moves it on again; it is let go once over.
    /// The song playing still moves it on as usual.
    #[test]
    fn a_song_fading_out_never_moves_the_queue_on_again() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, mut lanes, state) = test_engine();
        state.locked().index = Some(1);
        engine.fading_yt = Some((7, youtube::Playback::idle_for_tests()));
        engine.yt = Some((8, youtube::Playback::idle_for_tests()));
        let loads = engine.loads.load(Ordering::SeqCst);
        for ev in [youtube::Event::Playing(190_000), youtube::Event::Paused(190_000)] {
            engine.youtube_event(7, ev);
            assert!(engine.fading_yt.is_some());
        }
        engine.youtube_event(7, youtube::Event::Ended);
        assert!(engine.fading_yt.is_none(), "not let go once over");
        engine.youtube_event(7, youtube::Event::Ended);
        engine.youtube_event(7, youtube::Event::Cut);
        assert_eq!(state.locked().index, Some(1), "moved on by the song fading out");
        assert_eq!(engine.loads.load(Ordering::SeqCst), loads);
        assert!(sent_to_self(&mut lanes, |c| matches!(c, Cmd::LoadCurrent(_))).is_none(), "a song loaded for the song fading out");
        // (Failed or cut off, it is let go of the same way.)
        engine.fading_yt = Some((9, youtube::Playback::idle_for_tests()));
        engine.youtube_event(9, youtube::Event::Failed("gone".into()));
        assert!(engine.fading_yt.is_none() && state.locked().index == Some(1));
        // The song playing ends: on to the next.
        engine.youtube_event(8, youtube::Event::Ended);
        assert_eq!(state.locked().index, Some(2));
    }

    /// A song that starts with its music video's own sound, the video turning out to
    /// be gone for good (an age check): the song's own audio is started in its place,
    /// in the same start (the same load, the song not passed over nor failed). Any
    /// other failure is the song's, as before.
    #[test]
    fn a_song_whose_music_videos_sound_is_gone_plays_its_own() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, mut lanes, state) = test_engine();
        let uri = state.locked().current().unwrap().uri.clone();
        let loads = engine.loads.load(Ordering::SeqCst);
        crate::youtube::mark_gone("voicegone01");
        state.locked().voice = Some((uri.clone(), "voicegone01".into(), 200_000));
        engine.yt = Some((8, youtube::Playback::idle_for_tests()));
        engine.youtube_event(8, youtube::Event::Failed("YouTube keeps this video behind an age check".into()));
        let Some(Cmd::LoadCurrent(n)) = sent_to_self(&mut lanes, |c| matches!(c, Cmd::LoadCurrent(_))) else { panic!("the song's own audio wasn't started") };
        assert_eq!((n, engine.loads.load(Ordering::SeqCst)), (loads, loads), "started as another load");
        let s = state.locked();
        assert!(!s.failed && s.error.is_none() && s.voice.is_none() && s.current().is_some_and(|t| t.uri == uri));
        drop(s);
        // Said once, kept with its video: its picture won't show.
        assert_eq!(crate::video::notices_for(Some("voicegone01")), ["YouTube keeps this video behind an age check. The song plays on without its music video"]);
        // Its video not gone (YouTube slow, say): the song's failure, as before.
        state.locked().voice = Some((uri, "voicenotgone".into(), 200_000));
        engine.yt = Some((9, youtube::Playback::idle_for_tests()));
        engine.listener = true;
        engine.youtube_event(9, youtube::Event::Failed("YouTube didn't send this song in time".into()));
        assert!(state.locked().failed);
    }

    /// The next song got ready to blend in: said ready by its first sound read, let go
    /// of if it fails; nothing it says moves the queue or the song playing.
    #[test]
    fn the_next_song_got_ready_to_blend_in_only_says_it_is_ready() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = test_engine();
        engine.crossfade_staged = Some(CrossfadeStaged { number: 4, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 0, ready: false });
        engine.youtube_event(4, youtube::Event::Ended);
        engine.youtube_event(4, youtube::Event::Playing(0));
        assert_eq!(state.locked().index, Some(0));
        assert!(!state.locked().playing);
        engine.youtube_event(4, youtube::Event::Paused(0));
        assert!(engine.crossfade_staged.as_ref().is_some_and(|st| st.ready));
        engine.youtube_event(4, youtube::Event::Failed("unreadable".into()));
        assert!(engine.crossfade_staged.is_none());
    }

    /// A pause as the blend hands over to the next song holds both: the song fading
    /// out, still the one heard, is paused at once, and the next comes in paused. Played
    /// on, both go on. Not paused, the next comes in playing.
    #[test]
    fn a_pause_as_the_blend_hands_over_holds_both_songs() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().playing = true;
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        rt.block_on(engine.command(Cmd::Pause));
        assert!(engine.fading_yt.as_ref().is_some_and(|(_, p)| p.paused()), "the song heard played on, paused");
        let track = Track { uri: "t1".into(), ..Default::default() };
        engine.play_elsewhere(&track, youtube::Source::File("C:/blend/t1.flac".into()), n, false);
        assert!(engine.yt.as_ref().is_some_and(|(number, p)| *number == 2 && p.paused()), "the next came in playing");
        rt.block_on(engine.command(Cmd::Play));
        assert!(engine.fading_yt.as_ref().is_some_and(|(_, p)| !p.paused()) && engine.yt.as_ref().is_some_and(|(_, p)| !p.paused()));
        // Not paused: it comes in playing.
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().playing = true;
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        engine.play_elsewhere(&track, youtube::Source::File("C:/blend/t1.flac".into()), n, false);
        assert!(engine.yt.as_ref().is_some_and(|(_, p)| !p.paused()));
    }

    /// Paused as the blend hands over, the song fading out over (its end reached, or let
    /// go of with the speakers) before the next has taken over: the next still comes in
    /// paused, never aloud by itself. Played on again meanwhile, it comes in playing.
    #[test]
    fn pause_during_crossfade_go_preserved_even_if_fading_yt_ends_early() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let track = Track { uri: "t1".into(), ..Default::default() };
        for (what, again) in [("ended", false), ("cut", false), ("failed", false), ("ended", true)] {
            let over = match what {
                "ended" => youtube::Event::Ended,
                "cut" => youtube::Event::Cut,
                _ => youtube::Event::Failed("gone".into()),
            };
            let (mut engine, _tx, _lanes, state) = test_engine();
            state.locked().playing = true;
            let n = engine.loads.load(Ordering::SeqCst);
            blending(&mut engine, n);
            rt.block_on(engine.command(Cmd::Pause));
            engine.youtube_event(1, over);
            assert!(engine.fading_yt.is_none());
            if again {
                rt.block_on(engine.command(Cmd::Play));
            }
            engine.play_elsewhere(&track, youtube::Source::File("C:/blend/t1.flac".into()), n, false);
            assert!(engine.yt.as_ref().is_some_and(|(number, p)| *number == 2 && p.paused() != again), "after {what}, played on again: {again}");
            assert_eq!(state.locked().playing, again);
        }
    }

    /// The crossfade changed in Settings: the song playing blends by it at once (its
    /// look-ahead begun again), and turned off, the next got ready is let go. Told only
    /// when it changed.
    #[test]
    fn a_crossfade_changed_in_settings_counts_for_the_song_playing() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (tx, mut lanes) = lanes();
        crossfade_tell(Some(&tx), 0, 0);
        assert!(lanes.try_recv().is_err(), "told when nothing changed");
        crossfade_tell(None, 0, 6);
        crossfade_tell(Some(&tx), 0, 6);
        assert!(sent_to_self(&mut lanes, |c| matches!(c, Cmd::CrossfadeChanged)).is_some());
        let (mut engine, _tx, _lanes, _state) = test_engine();
        engine.yt = Some((8, youtube::Playback::idle_for_tests()));
        engine.crossfade_staged = Some(CrossfadeStaged { number: 9, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 0, ready: true });
        let look = engine.xf_gen;
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        assert!(engine.xf_gen > look, "the song playing's look-ahead wasn't begun again");
        if crossfade_ms() == 0 {
            assert!(engine.crossfade_staged.is_none(), "turned off, the next got ready was kept");
        }
    }

    /// Three songs in a row, the second short: the seam into it starts it far in, and
    /// the seam out of it leaves it early, each kept to half of it, so where it is left
    /// lies before where it was started. Its hand-over to the third was due before it
    /// began, and made at once: a cut in the middle of the blend into it. It is put off
    /// until the song has played a while alone, or not made where no room is left.
    #[test]
    fn three_track_chain_trims_never_trigger_before_entry_offset() {
        use crate::transitions::{TransitionEdge, TransitionMode};
        let edge = |out_trim_ms, in_offset_ms| TransitionEdge { from_uri: "a".into(), to_uri: "b".into(), from_slot: None, mode: TransitionMode::Fade, fade_secs: 6, out_trim_ms, in_offset_ms };
        let none = CrossfadeBars::default();
        // A (200 s) into B (40 s), started 20 s in; B into C, left 20 s early.
        let ab = seam_plan(0, TransitionMode::Fade, 200_000, 40_000, none, Some(&edge(0, 30_000))).unwrap();
        assert_eq!((ab.in_ms, ab.fade_ms), (20_000, 6_000));
        let entry = ab.in_ms + ab.fade_ms;
        let bc = seam_plan(0, TransitionMode::Fade, 40_000, 200_000, none, Some(&edge(30_000, 0))).unwrap();
        assert_eq!((bc.due_ms, bc.end_ms, bc.fade_ms), (14_000, 20_000, 6_000));
        // (As it was: due before B began, so a cut the moment B came in.)
        let at_once = armed(&bc, ab.in_ms).unwrap();
        assert_eq!((at_once.mode, at_once.at_ms), (TransitionMode::HardCut, None));
        let kept = after_entry(bc, Some(entry), 40_000).unwrap();
        assert_eq!((kept.mode, kept.fade_ms, kept.due_ms, kept.end_ms, kept.in_ms, kept.trims), (TransitionMode::Fade, 6_000, 31_000, 37_000, 0, true));
        let spec = armed(&kept, ab.in_ms).unwrap();
        assert_eq!((spec.mode, spec.at_ms, spec.fade_secs), (TransitionMode::Fade, Some(31_000), 6.0), "not armed for after B's time alone");
        // B too short for a blend after its time alone: it plays out.
        assert_eq!(after_entry(bc, Some(entry), 36_999), None);
        // Whatever the songs and seams, a hand-over never begins before the song has
        // played alone, nor ends past its end; one clear of how it came in is as planned.
        for b_ms in [15_000, 20_000, 31_000, 40_000, 60_000, 200_000] {
            for (out_trim, in_offset) in [(0, 0), (0, 30_000), (30_000, 0), (30_000, 30_000), (8_000, 12_000)] {
                let Some(into) = seam_plan(0, TransitionMode::Fade, 200_000, b_ms, none, Some(&edge(0, in_offset))) else { continue };
                let Some(out) = seam_plan(0, TransitionMode::Fade, b_ms, 200_000, none, Some(&edge(out_trim, 0))) else { continue };
                let entry = into.in_ms + into.fade_ms;
                assert_eq!(after_entry(out, None, b_ms), Some(out));
                match after_entry(out, Some(entry), b_ms) {
                    Some(p) => {
                        assert!(p.due_ms >= entry + CROSSFADE_SOLO_MS && p.end_ms <= b_ms && p.due_ms + p.fade_ms == p.end_ms && p.fade_ms == out.fade_ms, "{b_ms}, {out_trim}, {in_offset}: {p:?}");
                        assert_eq!(p == out, out.due_ms >= entry + CROSSFADE_SOLO_MS, "{b_ms}, {out_trim}, {in_offset}: {p:?}");
                        assert!(armed(&p, into.in_ms).is_some_and(|s| s.at_ms == Some(p.due_ms)), "{b_ms}, {out_trim}, {in_offset}: begun as B came in");
                    }
                    None => assert!(entry + CROSSFADE_SOLO_MS + out.fade_ms > b_ms, "{b_ms}, {out_trim}, {in_offset}: let go of with room for it"),
                }
            }
        }
        // A glide put off is no longer on the beats it was timed by: each at its own
        // speed. A cut put off is still a cut.
        let glide = SeamPlan { mode: TransitionMode::BassSwap, fade_ms: 7_680, due_ms: 12_130, end_ms: 20_000, in_ms: 1_000, trims: true, tempo_glide: Some(0.953) };
        let put_off = after_entry(glide, Some(26_000), 40_000).unwrap();
        assert_eq!((put_off.mode, put_off.tempo_glide, put_off.due_ms, put_off.end_ms, put_off.in_ms), (TransitionMode::BassSwap, None, 31_000, 38_680, 1_000));
        assert_eq!(after_entry(glide, Some(5_000), 40_000), Some(glide));
        let cut = SeamPlan { mode: TransitionMode::HardCut, fade_ms: 0, due_ms: 20_000, end_ms: 20_000, in_ms: 0, trims: true, tempo_glide: None };
        assert_eq!(after_entry(cut, Some(26_000), 40_000).map(|p| (p.mode, p.due_ms, p.end_ms)), Some((TransitionMode::HardCut, 31_000, 31_000)));
        // The player: a song that came in by a blend is known to have (where it was once
        // alone), until it is jumped in or another is started as usual.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, _state) = test_engine();
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        engine.crossfade_staged.as_mut().unwrap().at = 20_000;
        let track = Track { uri: "t1".into(), ..Default::default() };
        engine.play_elsewhere(&track, youtube::Source::File("C:/blend/t1.flac".into()), n, false);
        assert_eq!(engine.entered, Some(("t1".into(), 26_000)));
        engine.crossfade_cancel();
        assert_eq!(engine.entered, None);
    }

    /// A next song that can't be got ready to blend in (a damaged, empty or cut-off
    /// file) is tried once for its seam: its failure is kept, however often the blend
    /// is looked at again as it nears, until the song playing is over. Another song
    /// next, another source of it or another place to start it is a seam of its own.
    #[test]
    fn corrupt_next_track_stages_at_most_once_per_seam() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().queue.clear();
        state.locked().index = None;
        // The look-ahead as `crossfade_check` makes it, every 100 ms for 2.5 s: got ready
        // where it isn't yet and hasn't failed, each try failing at once.
        let mut tries = 0;
        let mut look = |engine: &mut Engine, uri: &str, key: &str, at: u32| {
            if engine.stage_failed(uri, key, at) {
                return;
            }
            if !engine.crossfade_staged.as_ref().is_some_and(|st| st.uri == uri && st.key == key && st.at == at) {
                engine.yt_count += 1;
                tries += 1;
                engine.crossfade_staged = Some(CrossfadeStaged { number: engine.yt_count, playback: youtube::Playback::idle_for_tests(), uri: uri.into(), key: key.into(), at, ready: false });
            }
            let number = engine.crossfade_staged.as_ref().unwrap().number;
            engine.youtube_event(number, youtube::Event::Failed("the sound to switch to couldn't be read".into()));
        };
        for _ in 0..25 {
            look(&mut engine, "B", "k", 0);
        }
        assert!(engine.crossfade_staged.is_none() && engine.stage_failed("B", "k", 0));
        // Another next song, another source of the same, another start: each its own.
        assert!(!engine.stage_failed("C", "k", 0) && !engine.stage_failed("B", "other", 0) && !engine.stage_failed("B", "k", 5_000));
        for _ in 0..25 {
            look(&mut engine, "B", "k", 5_000);
        }
        // The song playing over (any load): tried afresh for the song after it.
        rt.block_on(engine.load_at(0));
        assert!(!engine.stage_failed("B", "k", 5_000));
        for _ in 0..25 {
            look(&mut engine, "B", "k", 5_000);
        }
        assert_eq!(tries, 3, "got ready again and again for a seam that failed");
        // (One that says it is ready, then anything else, is not a failure.)
        engine.crossfade_failed = None;
        engine.crossfade_staged = Some(CrossfadeStaged { number: 99, playback: youtube::Playback::idle_for_tests(), uri: "D".into(), key: "k".into(), at: 0, ready: false });
        engine.youtube_event(99, youtube::Event::Paused(0));
        assert!(engine.crossfade_staged.as_ref().is_some_and(|st| st.ready) && !engine.stage_failed("D", "k", 0));
    }

    /// The listener starts another song (or changes what is next) just as the song
    /// playing ends or its blend begins: the queue is moved on once, by them, not again
    /// by the end of the song before (said before their load was come to) nor by its
    /// blend (planned before they asked). The song they asked for is the one that plays.
    #[test]
    fn crossfade_begin_and_ended_do_not_double_skip_after_user_load() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let song = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let spec = crate::output::TransitionSpec::crossfade(6_000);
        // A playing (by load `n`), B next, C after.
        let playing = || {
            let (mut engine, tx, lanes, state) = test_engine();
            {
                let mut s = state.locked();
                s.queue = vec![song("A"), song("B"), song("C")];
                s.index = Some(0);
                (s.playing, s.loading) = (true, false);
            }
            let n = engine.loads.load(Ordering::SeqCst);
            engine.yt = Some((1, youtube::Playback::idle_for_tests()));
            engine.started = Some((n, "A".into()));
            (engine, tx, lanes, state)
        };
        let now = |state: &Arc<Mutex<State>>| state.locked().current().map(|t| t.uri.clone()).unwrap_or_default();
        // As planned, nothing asked since: each moves on, once.
        let (mut engine, _tx, _lanes, state) = playing();
        engine.youtube_event(1, youtube::Event::Ended);
        assert_eq!(now(&state), "B");
        let (mut engine, _tx, _lanes, state) = playing();
        engine.crossfade_begin(spec, "A", "B");
        assert_eq!(now(&state), "B");
        assert!(engine.fading_yt.is_some() && engine.crossfade_go.is_some());
        // The listener plays another list (P1 first), as `PlayerHandle::play_tracks`
        // does: the queue theirs, and a load asked for, not yet come to.
        let asks = |engine: &Engine, state: &Arc<Mutex<State>>| {
            let mut s = state.locked();
            s.queue = vec![song("P1"), song("P2"), song("P3")];
            s.select(0);
            drop(s);
            engine.loads.fetch_add(1, Ordering::SeqCst) + 1
        };
        let (mut engine, _tx, _lanes, state) = playing();
        let n = asks(&engine, &state);
        engine.youtube_event(1, youtube::Event::Ended);
        assert_eq!((now(&state).as_str(), engine.loads.load(Ordering::SeqCst)), ("P1", n), "A's end skipped the song asked for");
        let (mut engine, _tx, _lanes, state) = playing();
        let n = asks(&engine, &state);
        engine.crossfade_begin(spec, "A", "B");
        assert_eq!((now(&state).as_str(), engine.loads.load(Ordering::SeqCst)), ("P1", n), "A's blend skipped the song asked for");
        assert!(engine.fading_yt.is_none() && engine.crossfade_go.is_none() && engine.yt.is_some());
        // The queue theirs already and the load not yet asked for (the moment between).
        for ended in [true, false] {
            let (mut engine, _tx, _lanes, state) = playing();
            let n = engine.loads.load(Ordering::SeqCst);
            {
                let mut s = state.locked();
                s.queue = vec![song("P1"), song("P2")];
                s.select(0);
            }
            if ended { engine.youtube_event(1, youtube::Event::Ended) } else { engine.crossfade_begin(spec, "A", "B") }
            assert_eq!((now(&state).as_str(), engine.loads.load(Ordering::SeqCst)), ("P1", n), "ended: {ended}");
        }
        // A jump to C in the same queue (B then, D after): A's end, or its blend into B.
        for ended in [true, false] {
            let (mut engine, _tx, _lanes, state) = playing();
            state.locked().queue.push(song("D"));
            state.locked().select(2);
            let n = engine.loads.fetch_add(1, Ordering::SeqCst) + 1;
            if ended { engine.youtube_event(1, youtube::Event::Ended) } else { engine.crossfade_begin(spec, "A", "B") }
            assert_eq!((now(&state).as_str(), engine.loads.load(Ordering::SeqCst)), ("C", n), "ended: {ended}: on to D, past the song asked for");
        }
        // The same song asked for again (played from its start): its load is on its way.
        let (mut engine, _tx, _lanes, state) = playing();
        let n = engine.loads.fetch_add(1, Ordering::SeqCst) + 1;
        engine.youtube_event(1, youtube::Event::Ended);
        assert_eq!((now(&state).as_str(), engine.loads.load(Ordering::SeqCst)), ("A", n));
        // What comes next changed since the blend was planned (B taken out): not begun
        // into a song got ready for another.
        let (mut engine, _tx, _lanes, state) = playing();
        state.locked().queue.remove(1);
        engine.crossfade_begin(spec, "A", "B");
        assert_eq!(now(&state), "A");
        assert!(engine.fading_yt.is_none() && engine.crossfade_go.is_none());
    }

    fn blending(engine: &mut Engine, go: u64) {
        engine.fading_yt = Some((1, youtube::Playback::idle_for_tests()));
        engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: youtube::key_of(&youtube::Source::File("C:/blend/t1.flac".into())), at: 0, ready: true });
        engine.crossfade_go = Some((go, crate::output::TransitionSpec::crossfade(6_000)));
    }

    /// A jump, a skip (any start but the blend's own), a switch of sound or the player
    /// going lets go of the song fading out and of the next got ready, at once: no
    /// decoder is left behind, and nothing stacks up skipping fast.
    #[test]
    fn a_skip_or_jump_lets_go_of_the_blend() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let gone = |e: &Engine| e.fading_yt.is_none() && e.crossfade_staged.is_none() && e.crossfade_go.is_none();
        // A jump.
        let (mut engine, _tx, _lanes, _state) = test_engine();
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        let look = engine.xf_gen;
        rt.block_on(engine.command(Cmd::Seek(n, 30_000)));
        assert!(gone(&engine) && engine.xf_gen > look, "a jump kept the blend");
        // A skip: the load isn't the blend's.
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().index = None;
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n + 5);
        rt.block_on(engine.load_at(0));
        assert!(gone(&engine), "a skip kept the blend");
        // The blend's own load keeps it for the song to take over.
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().index = None;
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        rt.block_on(engine.load_at(0));
        assert!(engine.fading_yt.is_some() && engine.crossfade_staged.is_some(), "the blend's own start let go of it");
        // A look-ahead from before is let go.
        let look = engine.xf_gen;
        engine.crossfade_check(look - 1);
        assert!(engine.crossfade_staged.is_some());
        engine.crossfade_cancel();
        assert!(gone(&engine));
    }

    /// The blend's own start takes the song got ready over, blending in, and keeps the
    /// song fading out; one that doesn't match (another song came up) starts as usual,
    /// the song fading out let go of.
    #[test]
    fn the_blends_own_start_takes_the_song_got_ready_over() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, _state) = test_engine();
        let n = engine.loads.load(Ordering::SeqCst);
        blending(&mut engine, n);
        let track = Track { uri: "t1".into(), ..Default::default() };
        engine.play_elsewhere(&track, youtube::Source::File("C:/blend/t1.flac".into()), n, false);
        assert_eq!(engine.yt.as_ref().map(|(number, _)| *number), Some(2), "the song got ready isn't the one playing");
        assert!(engine.fading_yt.is_some() && engine.crossfade_staged.is_none() && engine.crossfade_go.is_none());
    }

    /// Off, nothing is got ready or looked at: no song playing here, nothing either.
    #[test]
    fn with_crossfade_off_nothing_is_got_ready() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, _state) = test_engine();
        engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 0, ready: true });
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        // (The setting is the process's: only ever read here as off.)
        if crossfade_ms() == 0 {
            engine.crossfade_plan();
            engine.crossfade_check(engine.xf_gen);
            assert!(engine.crossfade_staged.is_none());
        }
        // Not playing here (Spotify's stream, or nothing): no look-ahead at all.
        engine.yt = None;
        engine.crossfade_check(engine.xf_gen);
    }

    /// An engine of its own, with no Spotify account but as if it had one (so it tries
    /// to connect), its lanes, and its state.
    pub(super) fn test_engine() -> (Engine, CmdTx, Lanes, Arc<Mutex<State>>) {
        let (tx, lanes) = lanes();
        let state = Arc::new(Mutex::new(state(3)));
        let engine = Engine {
            tx: tx.clone(),
            loads: Default::default(),
            chosen: Default::default(),
            volume: Default::default(),
            yt: None,
            yt_count: 0,
            api: None,
            state: state.clone(),
            no_spotify: false,
            notify: Arc::new(|| {}),
            session: None,
            sought: None,
            listener: false,
            struck: None,
            trial: None,
            ahead_trial: None,
            asking: None,
            fault: None,
            counted: None,
            notice: None,
            waiting: None,
            waits: 0,
            spotify_down: Default::default(),
            staged: None,
            fading_yt: None,
            crossfade_staged: None,
            xf_gen: 0,
            crossfade_go: None,
            crossfade_failed: None,
            jumped_to: None,
            started: None,
            entered: None,
            party_arm: None,
            party_gen: 0,
            mix_planned: false,
            preview: None,
            previews: 0,
            preview_waiting: None,
            connecting: None,
            connects: 0,
            session_waiters: Vec::new(),
            waited_on: None,
        };
        (engine, tx, lanes, state)
    }

    /// Waits up to 2 s for the engine to have sent `want` (by kind) to itself, and gives it.
    pub(super) fn sent_to_self(lanes: &mut Lanes, want: fn(&Cmd) -> bool) -> Option<Cmd> {
        let began = Instant::now();
        while began.elapsed() < std::time::Duration::from_secs(2) {
            match lanes.try_recv() {
                Ok(cmd) if want(&cmd) => return Some(cmd),
                Ok(_) => {}
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
            }
        }
        None
    }

    /// A Premium account's session is only read through: its songs play as everything
    /// else does (Spotify itself streams nothing), and blend. The library's reads and
    /// autoplay's stations have the session; being back online opens none for nothing.
    #[test]
    fn a_premium_session_is_only_read_through_and_its_songs_play_elsewhere() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        let _in = rt.enter();
        let song = Track { uri: "spotify:track:0premium0plays0elsewhere".into(), name: "Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        let (mut engine, _tx, _lanes, _state) = test_engine();
        let session = Session::new(librespot_core::SessionConfig::default(), None);
        session.set_user_attribute("type", "premium");
        engine.session = Some(session);
        assert!(engine.session_alive().is_some(), "no session to read through");
        assert!(matches!(engine.youtube_source(&song), Some(youtube::Source::Match(q, 200, ..)) if q == "Artist - Song"));
        let (reply, got) = std::sync::mpsc::channel();
        engine.with_session(Box::new(move |s| reply.send(s.is_ok()).unwrap()));
        assert_eq!(got.try_recv(), Ok(true), "a read through the session wasn't answered at once");
        assert!(rt.block_on(engine.connect_session_for_song()).is_ok());
        engine.session = None;
        rt.block_on(engine.command(Cmd::Connect));
        assert!(engine.connecting.is_none(), "connected ahead with nothing to read");
    }

    /// A switch of sound carries on from the same place in the song: only a switch to or
    /// from the video's own sound moves to the other clock. (On the old code a record's
    /// sound at 1:00 under a video with a 15 s intro went back to 0:45.)
    #[test]
    fn a_switch_of_sound_carries_on_at_the_same_place() {
        let picture = crate::video::Picture { id: "vid".into(), pieces: vec![(0, 15_000)], off: Vec::new(), unsure: Vec::new(), sure: 100, len_ms: 300_000, own: false };
        let choice = crate::video::Choice::default();
        assert_eq!(live_on(false, false, &picture, choice, 60_000), 60_000);
        assert_eq!(live_on(true, true, &picture, choice, 60_000), 60_000);
        assert_eq!(live_on(false, true, &picture, choice, 60_000), crate::video::video_clock(&picture, choice, 60_000));
        assert_eq!(live_on(true, false, &picture, choice, 75_000), crate::video::song_clock(&picture, choice, 75_000));
        assert_ne!(crate::video::song_clock(&picture, choice, 75_000), 75_000, "the intro moves the clocks apart");
    }

    /// A switch back to the record's sound with the video's not playing is let go: the
    /// record's plays already, and is never started again (`load_at`) in its place.
    #[test]
    fn a_switch_to_the_records_sound_it_plays_already_is_let_go() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = test_engine();
        let uri = state.locked().current().unwrap().uri.clone();
        for seamless in [true, false] {
            let before = state.locked().revoices();
            rt.block_on(engine.command(Cmd::Revoice(uri.clone(), false, 60_000, seamless)));
            assert_eq!(state.locked().revoices(), before + 1, "let go without saying so");
            assert!(!state.locked().loading, "started again (load_at)");
            assert!(engine.staged.is_none() && engine.yt.is_none());
        }
    }

    /// Spotify not answering (connecting hangs) and a flood of reads through the session
    /// queued (each of which, on the old code, connected again in the loop, in turn,
    /// for up to a minute each): what the listener does (a song given up on, Play,
    /// Pause, a song started) is still taken up within 100 ms, in the listener's lane.
    #[test]
    fn the_listeners_commands_never_wait_behind_connecting_or_reads_through_the_session() {
        let _hold = CONNECT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        *CONNECT_HANGS.lock().unwrap() = Some(std::time::Duration::from_secs(30));
        take_dispatch();
        let (engine, tx, lanes, state) = test_engine();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let handle = rt.spawn(engine.run(lanes));
        // A flood of reads through the session: one connecting for them all, beside the loop.
        let mut replies = Vec::new();
        for _ in 0..200 {
            let (reply, rx) = std::sync::mpsc::channel();
            tx.send(Cmd::Session(Instant::now() + std::time::Duration::from_secs(30), reply)).unwrap();
            replies.push(rx);
        }
        // And stale ones, whose askers gave up: never connected for.
        for _ in 0..200 {
            let (reply, _) = std::sync::mpsc::channel();
            tx.send(Cmd::Session(Instant::now(), reply)).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        // The listener: a song given up on, play, pause, a song started (nothing to load
        // into the player here: it has no current song's source, see `state(3)`).
        state.locked().loading = false;
        let began = Instant::now();
        tx.send(Cmd::Overdue(0, 0, true)).unwrap();
        tx.send(Cmd::Play).unwrap();
        tx.send(Cmd::Pause).unwrap();
        tx.send(Cmd::Seek(0, 0)).unwrap();
        while take_dispatch_peek() < 4 && began.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let taken = take_dispatch();
        assert!(taken.len() >= 4, "only {} of the listener's commands taken up in {:?}", taken.len(), began.elapsed());
        for (kind, us) in &taken {
            assert!(*us < 100_000, "{kind} waited {us} µs");
        }
        // The reads still waiting are answered once connecting is over, not one by one.
        assert!(replies.iter().all(|rx| rx.try_recv().is_err()), "answered before connecting was over");
        *CONNECT_HANGS.lock().unwrap() = None;
        handle.abort();
    }

    /// One test at a time sets how connecting goes (`CONNECT_HANGS`).
    static CONNECT_TEST: Mutex<()> = Mutex::new(());

    fn take_dispatch_peek() -> usize {
        DISPATCH.lock().unwrap().len()
    }

    /// Reads through the session while Spotify was found unreachable a moment ago are
    /// told so at once, not connected for again each (the old code tried for each one,
    /// in the loop); and one connecting is shared by everyone waiting.
    #[test]
    fn reads_through_the_session_share_one_connecting_and_the_back_off() {
        let _hold = CONNECT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        *CONNECT_HANGS.lock().unwrap() = Some(std::time::Duration::from_millis(300));
        let (engine, tx, lanes, _state) = test_engine();
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let handle = rt.spawn(engine.run(lanes));
        let ask = || {
            let (reply, rx) = std::sync::mpsc::channel();
            tx.send(Cmd::Session(Instant::now() + std::time::Duration::from_secs(30), reply)).unwrap();
            rx
        };
        let began = Instant::now();
        let waiting: Vec<_> = (0..50).map(|_| ask()).collect();
        for rx in &waiting {
            let got = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("answered");
            assert!(got.is_err());
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(2), "50 reads took {:?}: one connecting each?", began.elapsed());
        // Found unreachable: the next read is told at once.
        let again = Instant::now();
        assert!(ask().recv_timeout(std::time::Duration::from_secs(5)).expect("answered").is_err());
        assert!(again.elapsed() < std::time::Duration::from_millis(200), "connected for again: {:?}", again.elapsed());
        *CONNECT_HANGS.lock().unwrap() = None;
        handle.abort();
    }

    #[test]
    fn offline_a_cut_song_moves_on_only_to_one_that_plays_without_the_internet() {
        crate::net::offline_here();
        let mut s = state(4);
        // Nothing here plays offline: past a cut, nothing is tried, and the place stays.
        assert!(!s.advance_past_cut());
        assert_eq!(s.index, Some(0));
        // The listener's own Next still goes on to the next song, which is tried.
        assert!(s.advance(false));
        assert_eq!(s.index, Some(1));
    }

    /// Files of this test's own, imported as local songs (and forgotten by `drop`).
    struct Locals {
        dir: std::path::PathBuf,
        uris: Vec<String>,
    }

    impl Locals {
        fn new(tag: &str, n: usize) -> (Self, Vec<Track>) {
            let dir = std::env::temp_dir().join(format!("nb-player-local-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let paths: Vec<_> = (0..n)
                .map(|i| {
                    let p = dir.join(format!("song{i}.mp3"));
                    std::fs::write(&p, format!("{tag} local song {i} {}", std::process::id()).repeat(40)).unwrap();
                    p
                })
                .collect();
            let songs = crate::local::import(&paths);
            assert_eq!(songs.len(), n);
            (Self { dir, uris: songs.iter().map(|t| t.uri.clone()).collect() }, songs)
        }
    }

    impl Drop for Locals {
        fn drop(&mut self) {
            crate::local::forget(&self.uris);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn with_queue(queue: Vec<Track>) -> State {
        State { queue, ..state(0) }
    }

    /// The song playing, turned down a few seconds in: on to the next as with Next, but
    /// not taken as an early skip of it, which Next a few seconds in would be.
    #[test]
    fn a_song_turned_down_moves_on_without_counting_as_a_skip() {
        let mut s = state(3);
        s.pos_ms = 5_000;
        assert!(s.heard_as(false, true).is_some_and(|(t, early)| t.uri == "t0" && early), "Next a few seconds in is an early skip");
        assert!(s.heard_as(false, false).is_none());
        assert!(s.advance_past_turned_down());
        assert_eq!(s.index, Some(1));
    }

    #[test]
    fn leave_outcome_handles_repeat_loop_outro_interlude_and_offline_cut() {
        let mut s = state(2);
        s.queue[0].duration_ms = 200_000;
        // Outro skip (70% heard) is a substantial positive listen, not an early skip.
        s.pos_ms = 140_000;
        assert!(s.heard_as(false, true).is_some_and(|(_, early)| !early));
        // Short 45s interlude left at 28s (62% heard) is NOT an early skip.
        s.queue[0].duration_ms = 45_000;
        s.pos_ms = 28_000;
        assert!(s.heard_as(false, true).is_some_and(|(_, early)| !early));
        // OfflineCut is ignored.
        s.pos_ms = 5_000;
        assert!(s.leave_outcome(false, true, true).is_none());
        // Repeat::Track emits RepeatLoop instead of returning early without a signal.
        s.repeat = Repeat::Track;
        s.pos_ms = 45_000;
        assert!(matches!(s.leave_outcome(true, true, false), Some((_, _, crate::taste::LeaveReason::RepeatLoop, _))));
    }

    #[test]
    fn removing_suggested_queue_track_emits_negative_taste_signal() {
        let mut s = state(3);
        s.queue[1] = Track { uri: "deezer:auto1".into(), name: "Track (Slowed)".into(), artists: "Artist A".into(), ..Default::default() };
        s.queue[2] = Track { uri: "deezer:list1".into(), name: "My List Track".into(), artists: "Artist B".into(), ..Default::default() };
        s.auto.insert("deezer:auto1".into());
        // Removing a normal list track returns None (no suggestion penalty).
        assert!(s.remove(2, true, true, &|_| false).is_none());
        // Removing an auto-suggested track returns Some(track) and applies negative taste cooldown.
        let removed = s.remove(1, true, true, &|_| false).expect("auto-suggested track returned");
        assert_eq!(removed.uri, "deezer:auto1");
        let mut model = crate::taste::TasteModel::new();
        assert!(model.record_queue_remove(&removed, false, true, 1_750_000_000));
        assert!(model.track_score(&removed, 1_750_000_000) < -0.3);
        assert!(model.track_cooldown(&removed, 1_750_000_000) < 0.1);
        assert!(model.tag_score("modifier:slowed", 1_750_000_000) < -0.2);
    }

    #[test]
    fn heard_ms_excludes_load_and_pause_and_preserves_pre_pause_playback() {
        use std::time::Duration;
        let mut s = state(2);
        s.queue[0].duration_ms = 200_000;
        let t0 = Instant::now();
        // Start loading at t=0.
        s.select(0);
        s.pos_at = t0;
        // Loading takes 30s -> starts playing at t=30s (0s load time should leak).
        let t_play1 = t0 + Duration::from_secs(30);
        s.set_playing_at(true, false, 0, t_play1);
        assert_eq!(s.heard_ms, 0, "load duration must not count as heard");
        // Plays for 45s -> paused at t=75s (pre-pause 45s must be preserved).
        let t_pause = t_play1 + Duration::from_secs(45);
        s.set_playing_at(false, false, 45_000, t_pause);
        assert_eq!(s.heard_ms, 45_000, "pre-pause playback must not be dropped");
        // Stays paused for 10 minutes -> resumes playing at t=675s (pause duration must not leak).
        let t_play2 = t_pause + Duration::from_secs(600);
        s.set_playing_at(true, false, 45_000, t_play2);
        assert_eq!(s.heard_ms, 45_000, "10-minute pause must not leak into heard_ms");
        // Plays 1 more second -> leaves at t=676s.
        let t_leave = t_play2 + Duration::from_secs(1);
        assert_eq!(s.heard_ms_at(t_leave), 46_000, "only real playing time (45s + 1s) counted");
    }

    #[test]
    fn queue_end_clears_heard_ms_and_prevents_direct_leave_double_count() {
        let mut s = state(1);
        s.queue[0] = Track { uri: "deezer:endtest1".into(), name: "Finale".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        s.heard_ms = 195_000;
        s.pos_ms = 195_000;
        // Natural end on the last track of the queue returns false and clears heard_ms.
        assert!(!s.advance(true));
        assert_eq!(s.heard_ms, 0);
        s.mark_ended();
        assert!(s.ended);
        assert!(s.direct_leave().is_none(), "direct_leave must return None after queue ended");
        // Even if pos_ms were non-zero while ended, direct_leave still returns None.
        s.pos_ms = 5_000;
        assert!(s.direct_leave().is_none(), "ended track cannot trigger false early skip on later play/jump");
    }

    /// Offline, the listener's own files play: a queue of them goes on past a song cut
    /// off and past one heard out, to the end, and then stops.
    #[test]
    fn offline_a_queue_of_files_on_this_pc_plays_on() {
        crate::net::offline_here();
        let (_keep, songs) = Locals::new("all", 4);
        assert!(songs.iter().all(playable_now));
        let mut s = with_queue(songs);
        s.index = Some(0);
        assert!(s.advance_past_cut());
        assert_eq!(s.index, Some(1));
        assert!(s.advance(true));
        assert_eq!(s.index, Some(2));
        assert!(s.advance_past_cut());
        assert_eq!(s.index, Some(3));
        assert!(!s.advance(true));
        assert_eq!(s.index, Some(3));
    }

    /// Offline, a file that isn't on this PC any more is passed over like a song that
    /// needs the internet, and the queue doesn't stall on it.
    #[test]
    fn offline_a_missing_file_is_passed_over() {
        crate::net::offline_here();
        let (_keep, mut songs) = Locals::new("missing", 3);
        // One never seen here, one deleted since it was added.
        let never = song("local:00000000deadbeef");
        std::fs::remove_file(crate::local::entry(&songs[1].uri).unwrap().path).unwrap();
        assert!(!playable_now(&never) && !playable_now(&songs[1]));
        songs.insert(1, never);
        let mut s = with_queue(songs);
        s.index = Some(0);
        assert!(s.advance_past_cut());
        assert_eq!(s.index, Some(3));
        let mut s = with_queue(s.queue.clone());
        s.index = Some(0);
        assert!(s.advance(true));
        assert_eq!(s.index, Some(3));
    }

    /// Offline, songs that need the internet in a queue mixed with files of one's own
    /// are passed over for the next file, without stalling, both ways a song ends.
    #[test]
    fn offline_a_mixed_queue_passes_over_what_needs_the_internet() {
        crate::net::offline_here();
        let (_keep, songs) = Locals::new("mixed", 2);
        let queue = vec![songs[0].clone(), song("soundcloud:1"), song("spotify:track:x"), song("yt:abc"), songs[1].clone(), song("soundcloud:2")];
        for cut in [true, false] {
            let mut s = with_queue(queue.clone());
            s.index = Some(0);
            assert!(if cut { s.advance_past_cut() } else { s.advance(true) });
            assert_eq!(s.index, Some(4), "cut {cut}");
            // Past the last file, a song cut off stays put; one heard out tries the next.
            if cut {
                assert!(!s.advance_past_cut());
                assert_eq!(s.index, Some(4));
            } else {
                assert!(s.advance(true));
                assert_eq!(s.index, Some(5));
            }
        }
    }

    #[test]
    fn shuffle_is_dealt_once_and_walked_both_ways() {
        let mut s = state(20);
        s.set_shuffle(true);
        let planned = s.upcoming();
        assert_eq!(planned.len(), 19);
        let mut heard = vec![0];
        for _ in 0..8 {
            assert!(skip(&mut s));
            heard.push(s.index.unwrap());
        }
        assert_eq!(&heard[1..], &planned[..8]);
        // Back and forth, at random, walks the same order: nothing is dealt again.
        for _ in 0..5 {
            s.back();
        }
        assert_eq!(s.index, Some(heard[3]));
        for _ in 0..2 {
            skip(&mut s);
        }
        s.back();
        skip(&mut s);
        skip(&mut s);
        assert_eq!(s.index, Some(heard[6]));
        assert_eq!(s.upcoming(), planned[6..]);
        // Every song once, then the end.
        while skip(&mut s) {}
        assert_eq!(s.at, 19);
        let mut all = s.order.clone();
        all.sort_unstable();
        assert_eq!(all, (0..20).collect::<Vec<_>>());
    }

    /// A whole album's Play next: its songs come next in their own order, shuffled or
    /// not, ahead of what was coming, each the listener's own and played once.
    #[test]
    fn a_whole_list_played_next_comes_next_in_its_order() {
        for shuffled in [false, true] {
            let mut s = state(10);
            s.set_shuffle(shuffled);
            skip(&mut s);
            let was: Vec<String> = s.coming(3).iter().map(|t| t.uri.clone()).collect();
            let album: Vec<Track> = ["a1", "a2", "a3"].iter().map(|u| Track { uri: (*u).into(), ..Default::default() }).collect();
            s.insert_all_next(album);
            let now: Vec<String> = s.coming(6).iter().map(|t| t.uri.clone()).collect();
            assert_eq!(now[..3], ["a1", "a2", "a3"], "shuffled {shuffled}");
            assert_eq!(now[3..], was[..], "shuffled {shuffled}");
            for uri in ["a1", "a2", "a3"] {
                assert!(s.mine.contains(uri) && s.once.contains(uri));
            }
        }
        let src = include_str!("player.rs");
        let at = src.find("    pub fn enqueue_all_next(").unwrap();
        let body = &src[at..at + src[at..].find("\n    }\n").unwrap()];
        // Asked of a party as any Play next is, and with nothing playing they are the queue.
        assert!(body.contains("crate::along::ask(crate::along::Ask::Queue(tracks.clone(), true))") && body.contains("return self.queue_all_mine(tracks);") && body.contains("s.insert_all_next(tracks);"));
    }

    #[test]
    fn queue_changes_keep_the_order() {
        let mut s = state(10);
        s.set_shuffle(true);
        skip(&mut s);
        skip(&mut s);
        let before: Vec<String> = s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect();
        // Play next goes right after the song playing.
        s.insert_next(Track { uri: "next".into(), ..Default::default() });
        assert_eq!(s.coming(1)[0].uri, "next");
        // Removing a song leaves the rest as they were.
        let gone = s.upcoming()[3];
        let gone_uri = s.queue[gone].uri.clone();
        s.take_out(gone);
        let after: Vec<String> = s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect();
        let want: Vec<String> = std::iter::once("next".to_owned()).chain(before.into_iter().filter(|u| *u != gone_uri)).collect();
        assert_eq!(after, want);
        // Picking a song further down skips to it; Back returns to the one before.
        let pick = s.upcoming()[4];
        let was = s.upcoming()[3];
        s.go_to(pick);
        assert_eq!(s.index, Some(pick));
        s.back();
        assert_eq!(s.index, Some(was));
        // Songs added later are dealt in among what is still to come.
        s.append((0..5).map(|i| Track { uri: format!("new{i}"), ..Default::default() }).collect());
        let mut all = s.order.clone();
        all.sort_unstable();
        assert_eq!(all, (0..s.queue.len()).collect::<Vec<_>>());
    }

    #[test]
    fn repeat_all_deals_a_new_round() {
        let mut s = state(5);
        s.repeat = Repeat::All;
        s.set_shuffle(true);
        for _ in 0..4 {
            skip(&mut s);
        }
        let last = s.index;
        assert!(skip(&mut s));
        assert_ne!(s.index, last);
        assert_eq!(s.upcoming().len(), 4);
    }

    /// Plays `n` songs on, each ended by itself: the songs heard, in turn. Before each,
    /// what was shown next is checked to be what plays.
    fn heard(s: &mut State, n: usize) -> Vec<String> {
        let mut out = Vec::new();
        for _ in 0..n {
            let shown = s.coming(1).pop().map(|t| t.uri);
            assert!(s.advance(true));
            let now = s.current().unwrap().uri.clone();
            // (Repeat one shows what would follow it, as it always has.)
            if let Some(shown) = shown.filter(|_| s.repeat != Repeat::Track) {
                assert_eq!(shown, now, "shown next, then played");
            }
            out.push(now);
        }
        out
    }

    /// The listener queues a song (as `PlayerHandle::enqueue` does).
    fn add_to_queue(s: &mut State, uri: &str) {
        s.once.insert(uri.into());
        s.drop_auto();
        s.queue_mine(song(uri));
    }

    #[test]
    fn repeat_all_goes_round_the_list_and_queued_songs_play_once() {
        for shuffle in [false, true] {
            let mut s = state(4);
            s.repeat = Repeat::All;
            s.set_shuffle(shuffle);
            add_to_queue(&mut s, "mine");
            s.insert_next(song("next"));
            s.once.insert("next".into());
            let played = heard(&mut s, 15);
            assert_eq!(played.iter().filter(|u| *u == "mine").count(), 1, "shuffle {shuffle}: {played:?}");
            assert_eq!(played.iter().filter(|u| *u == "next").count(), 1, "shuffle {shuffle}: {played:?}");
            // Round after round, the list's songs alone, every one each round.
            // (The first round: the song playing, the two queued and three more.)
            let tail = &played[5..13];
            for t in ["t0", "t1", "t2", "t3"] {
                assert_eq!(tail.iter().filter(|u| *u == t).count(), 2, "shuffle {shuffle}: {played:?}");
            }
            // What's shown to come is the list's too.
            assert!(s.coming(10).iter().all(|t| t.uri.starts_with('t')), "shuffle {shuffle}");
            assert_eq!(s.queue.len(), 4);
        }
    }

    #[test]
    fn repeat_all_doesnt_bring_autoplays_songs_round_again() {
        let mut s = state(2);
        let un = |_: &Track| false;
        heard(&mut s, 1);
        s.picks.keep_first(vec![song("p1"), song("p2")]);
        s.fill_picks(true, &un);
        assert_eq!(up_next(&s), ["p1", "p2"]);
        // Repeat turned on afterwards: they play out, then the list goes round alone.
        s.repeat = Repeat::All;
        let played = heard(&mut s, 7);
        assert_eq!(played, ["p1", "p2", "t0", "t1", "t0", "t1", "t0"]);
    }

    #[test]
    fn a_queue_of_nothing_but_queued_songs_still_goes_round() {
        let mut s = state(0);
        s.index = None;
        s.repeat = Repeat::All;
        add_to_queue(&mut s, "a");
        add_to_queue(&mut s, "b");
        assert_eq!(heard(&mut s, 3), ["b", "a", "b"]);
    }

    #[test]
    fn smart_shuffles_suggestions_are_fresh_each_round() {
        let mut s = state(8);
        s.repeat = Repeat::All;
        s.picks.keep_first((0..40).map(|i| song(&format!("x{i}"))).collect());
        s.set_smart(true, &|_| false);
        let mut played = Vec::new();
        for _ in 0..30 {
            played.extend(heard(&mut s, 1));
            // (As each song starts: more mixed in from those waiting.)
            s.smart_fill(&|_| false);
        }
        let mut suggested: Vec<&String> = played.iter().filter(|u| u.starts_with('x')).collect();
        let n = suggested.len();
        assert!(n >= 5, "{played:?}");
        suggested.sort();
        suggested.dedup();
        assert_eq!(suggested.len(), n, "none heard twice: {played:?}");
        // The list's songs go round evenly.
        for i in 0..8 {
            let c = played.iter().filter(|u| **u == format!("t{i}")).count();
            assert!((2..=4).contains(&c), "t{i} {c}: {played:?}");
        }
    }

    #[test]
    fn repeat_one_is_as_it_was() {
        let mut s = state(3);
        s.repeat = Repeat::Track;
        add_to_queue(&mut s, "mine");
        assert_eq!(heard(&mut s, 3), ["t0", "t0", "t0"]);
        assert!(skip(&mut s));
        assert_eq!(s.current().unwrap().uri, "mine");
    }

    #[test]
    fn shuffle_and_repeat_modes_go_to_the_settings_and_back() {
        for (shuffle, repeat) in [(0, 0), (1, 0), (2, 1), (1, 2), (0, 1)] {
            let mut s = state(3);
            s.restore_modes(shuffle, repeat);
            assert_eq!(s.modes(), (shuffle, repeat));
        }
        let mut s = state(3);
        s.restore_modes(2, 0);
        assert!(s.shuffle() && s.smart());
        // Unknown numbers (a newer noobify's) are off.
        s.restore_modes(9, 9);
        assert_eq!(s.modes(), (0, 0));
        // The button's way round is what is kept.
        let un = |_: &Track| false;
        let mut s = state(3);
        let seen: Vec<u8> = (0..3).map(|_| {
            s.cycle_shuffle(&un);
            s.modes().0
        }).collect();
        assert_eq!(seen, [1, 2, 0]);
    }

    #[test]
    fn back_on_the_first_song_under_repeat_all_goes_to_the_last() {
        let mut s = state(5);
        s.back();
        assert_eq!(s.index, Some(0), "repeat off: as it was");
        s.repeat = Repeat::All;
        s.back();
        assert_eq!(s.index, Some(4));
        // Shuffled: the last of this round's order, and Next from there goes round.
        let mut s = state(5);
        s.repeat = Repeat::All;
        s.set_shuffle(true);
        let last = *s.order.last().unwrap();
        s.back();
        assert_eq!(s.index, Some(last));
        assert!(s.upcoming().is_empty());
        assert!(skip(&mut s));
        assert_eq!(s.upcoming().len(), 4);
        // Shuffled, repeat off: as it was.
        let mut s = state(5);
        s.set_shuffle(true);
        s.back();
        assert_eq!(s.index, Some(0));
    }

    /// A song's audio a few seconds longer than the catalogue says (#656: 3:17 of sound,
    /// 3:11 in the catalogue) runs on the clock to its real end, and one shorter ends
    /// where it does; a music video's own length still comes first; and the length
    /// read is that song's alone, gone as the next starts.
    #[test]
    fn a_song_runs_to_its_real_length_not_the_catalogues() {
        let mut s = state(3);
        s.queue.iter_mut().for_each(|t| t.duration_ms = 191_000);
        assert_eq!(s.length_ms(), 191_000);
        s.heard_length("t0", 197_000);
        assert_eq!(s.length_ms(), 197_000);
        assert_eq!(s.queue[0].duration_ms, 191_000, "the catalogue's length is kept as it is");
        s.pos_ms = 194_000;
        assert_eq!(s.position_ms(), 194_000, "on past the catalogue's end");
        s.pos_ms = 199_000;
        assert_eq!(s.position_ms(), 197_000);
        // Shorter than the catalogue says: over at its own end.
        s.heard_length("t0", 185_000);
        s.pos_ms = 190_000;
        assert_eq!((s.length_ms(), s.position_ms()), (185_000, 185_000));
        // The music video's own sound: its length, when known.
        s.voice = Some(("t0".into(), "vid".into(), 210_000));
        assert_eq!(s.length_ms(), 210_000);
        s.voice = Some(("t0".into(), "vid".into(), 0));
        assert_eq!(s.length_ms(), 185_000);
        s.voice = None;
        // Another song's length read is not this one's; none read, the catalogue's.
        s.audio_len = Some(("t1".into(), 300_000));
        assert_eq!(s.length_ms(), 191_000);
        s.audio_len = None;
        assert_eq!(s.length_ms(), 191_000);
        // (Nothing read is nothing.)
        s.heard_length("t0", 0);
        assert!(s.audio_len.is_none());
        // Moved on: the next song's catalogue length, until its own is read.
        s.heard_length("t0", 197_000);
        assert!(s.advance(false));
        assert_eq!(s.current().unwrap().uri, "t1");
        assert!(s.audio_len.is_none());
        assert_eq!(s.length_ms(), 191_000);
        s.heard_length("t1", 186_000);
        s.select(2);
        assert!(s.audio_len.is_none() && s.length_ms() == 191_000);
        // A song the catalogue gave no length takes the one read.
        s.queue[2].duration_ms = 0;
        s.heard_length("t2", 205_000);
        assert_eq!((s.queue[2].duration_ms, s.length_ms()), (205_000, 205_000));
    }

    /// The length read from the song's own audio is what the clock runs to, though the
    /// catalogue knows one already; a sound let go of, or fading out, says nothing of
    /// the song now playing.
    #[test]
    fn the_real_length_said_by_the_sound_playing_is_the_songs() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = test_engine();
        state.locked().queue.iter_mut().for_each(|t| t.duration_ms = 191_000);
        engine.yt = Some((8, youtube::Playback::idle_for_tests()));
        engine.youtube_event(7, youtube::Event::Length(250_000));
        assert!(state.locked().audio_len.is_none(), "a sound already let go of");
        engine.fading_yt = Some((5, youtube::Playback::idle_for_tests()));
        engine.youtube_event(5, youtube::Event::Length(100_000));
        assert!(state.locked().audio_len.is_none(), "the song fading out");
        engine.youtube_event(8, youtube::Event::Length(197_000));
        assert_eq!(state.locked().audio_len, Some(("t0".to_owned(), 197_000)));
        assert_eq!(state.locked().length_ms(), 197_000);
        assert_eq!(state.locked().queue[0].duration_ms, 191_000);
        engine.youtube_event(8, youtube::Event::Length(0));
        assert_eq!(state.locked().length_ms(), 197_000);
    }
}

/// Autoplay's steady ten (see `autoplay`), driven song by song with a clock and
/// answers of the test's own: no network.
#[cfg(test)]
mod steady_ten {
    use super::*;
    use crate::autoplay::{Ask, GAP_MS, SHOWN};
    use std::collections::HashSet;

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Way {
        /// As autoplay was before: when the song starting is the last queued, ten more
        /// are asked for, each time, and added if that song still plays.
        Before,
        Steady,
    }

    struct Sim {
        s: State,
        way: Way,
        on: bool,
        now: u64,
        /// Asks on their way, with when each is answered.
        flying: Vec<(u64, Ask)>,
        latency: u64,
        /// Every ask: when, and how many songs were left to play then.
        asks: Vec<(u64, usize)>,
        made: usize,
        unwanted: HashSet<String>,
        /// The answers to give, in turn; once used up, twelve new songs each (as many
        /// as `dig::radio` gives at most).
        script: Vec<Vec<Track>>,
        /// The service's gate is shut: answers come empty, couldn't be asked.
        gated: bool,
    }

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), ..Default::default() }
    }

    impl Sim {
        fn new(way: Way, latency: u64) -> Self {
            let s = State {
                queue: vec![song("seed")],
                index: Some(0),
                playing: false,
                loading: false,
                shuffle: false,
                repeat: Repeat::Off,
                error: None,
                failed: false,
                slow: None,
                versions: Default::default(),
                ended: false,
                pos_ms: 0,
                pos_at: Instant::now(),
                heard_ms: 0,
                order: Vec::new(),
                at: 0,
                rng: 0x9e3779b97f4a7c15,
                auto: Default::default(),
                picks: Default::default(),
                mine: Default::default(),
                voice: None,
                    audio_len: None,
                revoices: 0,
                smart: Default::default(),
                hints: Default::default(),
                once: Default::default(),
                lapped: false,
                going: Default::default(),
            };
            Sim { s, way, on: true, now: 0, flying: Vec::new(), latency, asks: Vec::new(), made: 0, unwanted: HashSet::new(), script: Vec::new(), gated: false }
        }

        /// The first song starts (as `Cmd::LoadCurrent` does).
        fn begin(mut self) -> Self {
            self.started();
            self
        }

        fn ask(&mut self, ask: Ask) {
            let left = self.s.upcoming().len();
            self.asks.push((self.now, left));
            self.flying.push((self.now + self.latency, ask));
        }

        fn started(&mut self) {
            match self.way {
                Way::Before => {
                    if self.on && self.s.repeat == Repeat::Off && self.s.coming(1).is_empty() {
                        let seed = self.s.current().unwrap().clone();
                        self.ask(Ask { run: 0, seed });
                    }
                }
                Way::Steady => {
                    let un = &self.unwanted;
                    if let Some(ask) = self.s.autoplay_start(self.on, true, self.now, &|t| un.contains(&t.uri)) {
                        self.ask(ask);
                    }
                }
            }
        }

        fn batch(&mut self) -> Vec<Track> {
            if self.gated {
                return Vec::new();
            }
            if !self.script.is_empty() {
                return self.script.remove(0);
            }
            (0..12)
                .map(|_| {
                    self.made += 1;
                    song(&format!("p{}", self.made))
                })
                .collect()
        }

        /// Time goes on to `to`; the answers due meanwhile come.
        fn tick(&mut self, to: u64) {
            loop {
                self.flying.sort_by_key(|(due, _)| *due);
                let Some(&(due, _)) = self.flying.first().filter(|(due, _)| *due <= to) else { break };
                let (_, ask) = self.flying.remove(0);
                self.now = due.max(self.now);
                let found = self.batch();
                self.answer(ask, found);
            }
            self.now = to.max(self.now);
        }

        fn answer(&mut self, ask: Ask, found: Vec<Track>) {
            match self.way {
                Way::Before => {
                    let s = &mut self.s;
                    if s.current().is_some_and(|t| t.uri == ask.seed.uri) {
                        let fresh: Vec<Track> = found.into_iter().filter(|t| !s.queue.iter().any(|q| q.uri == t.uri) && !self.unwanted.contains(&t.uri)).take(10).collect();
                        s.auto.extend(fresh.iter().map(|t| t.uri.clone()));
                        s.append(fresh);
                    }
                }
                Way::Steady => {
                    let un = &self.unwanted;
                    if let Some(again) = self.s.autoplay_answer(&ask, found, self.gated, self.on, true, self.now, &|t| un.contains(&t.uri)) {
                        self.ask(again);
                    }
                }
            }
        }

        /// The listener skips (or the song ends): the next starts, if there is one.
        fn skip(&mut self) -> bool {
            let on = self.s.advance(false);
            if on {
                self.started();
            }
            on
        }

        /// The listener plays a song of their own picking (as `play_tracks` does).
        fn play(&mut self, uri: &str) {
            self.s.queue = vec![song(uri)];
            self.s.fresh_run();
            self.s.mine.clear();
            self.s.select(0);
            self.started();
        }

        /// The listener queues a song (as `enqueue` does).
        fn queue(&mut self, uri: &str) {
            self.s.drop_auto();
            self.s.queue_mine(song(uri));
        }

        fn coming(&self) -> Vec<String> {
            self.s.upcoming().iter().map(|&i| self.s.queue[i].uri.clone()).collect()
        }

        fn shown(&self) -> usize {
            self.s.upcoming().iter().filter(|&&i| self.s.auto.contains(&self.s.queue[i].uri)).count()
        }

        fn waiting(&self) -> usize {
            self.s.picks.reserved()
        }
    }

    /// Songs played one after another, each `every` ms long, for `songs` songs: the
    /// asks made, and the fewest autoplay songs to come seen just before each
    /// skip (once the first batch came).
    fn listen(way: Way, songs: usize, every: u64, latency: u64) -> (usize, usize) {
        let mut sim = Sim::new(way, latency).begin();
        let mut fewest = usize::MAX;
        for n in 1..=songs {
            sim.tick(n as u64 * every);
            fewest = fewest.min(sim.shown());
            if !sim.skip() {
                break;
            }
        }
        (sim.asks.len(), fewest)
    }

    #[test]
    fn next_up_keeps_ten_all_along_and_asks_no_more_than_before() {
        // A hundred songs of three minutes, the answer taking a few seconds.
        let (steady, fewest) = listen(Way::Steady, 100, 180_000, 3_000);
        let (before, before_fewest) = listen(Way::Before, 100, 180_000, 3_000);
        eprintln!("100 songs heard out: asks before {before} (Next up down to {before_fewest}), steady {steady} (down to {fewest})");
        assert_eq!(fewest, SHOWN, "ten to come before every song changes");
        assert!(before_fewest <= 1);
        assert!(steady <= before, "steady {steady} > before {before}");
        // Each song start, the moment it starts and once the answer is in.
        let mut sim = Sim::new(Way::Steady, 3_000).begin();
        sim.tick(5_000);
        for n in 1..300u64 {
            assert!(sim.skip());
            assert!(sim.shown() >= SHOWN - 1, "song {n}: {} to come", sim.shown());
            sim.tick(n * 180_000 + 5_000);
            assert_eq!(sim.shown(), SHOWN, "song {n}");
            assert!(sim.waiting() <= 12);
        }
        assert!(sim.asks.len() <= 1 + 300 / 10, "{} asks for 300 songs", sim.asks.len());
    }

    #[test]
    fn a_batch_is_asked_for_once_those_waiting_are_used_up_and_next_up_is_short() {
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        assert_eq!(sim.asks.len(), 1, "nothing to come: asked at once");
        sim.tick(1_000);
        assert_eq!((sim.shown(), sim.waiting()), (10, 2));
        let song = 180_000;
        sim.tick(song);
        sim.skip();
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (10, 1, 1));
        sim.tick(2 * song);
        sim.skip();
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (10, 0, 1), "ten to come: not yet");
        sim.tick(3 * song);
        sim.skip();
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (9, 0, 2), "short, nothing waiting: asked");
        sim.tick(3 * song + 1_000);
        assert_eq!((sim.shown(), sim.waiting()), (10, 11));
        // The next ask only once those eleven are used up too.
        for n in 4..=14 {
            sim.tick(n * song);
            sim.skip();
        }
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (10, 0, 2));
        sim.tick(15 * song);
        sim.skip();
        assert_eq!(sim.asks.len(), 3);
    }

    #[test]
    fn one_ask_at_a_time() {
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.tick(1_000);
        for n in 1..=3 {
            sim.tick(n * 180_000);
            sim.skip();
        }
        assert_eq!(sim.asks.len(), 2);
        // The answer is slow; songs skipped meanwhile, down to the last, ask nothing more.
        sim.latency = 60_000;
        sim.flying[0].0 = 3 * 180_000 + 60_000;
        while sim.skip() {}
        assert_eq!(sim.asks.len(), 2, "{:?}", sim.asks);
        assert!(sim.coming().is_empty());
        sim.tick(3 * 180_000 + 60_000);
        assert_eq!(sim.shown(), SHOWN, "the answer fills Next up for the song playing now");
        assert_eq!(sim.asks.len(), 2, "and, being for this run, isn't asked again");
    }

    /// `skips` skips, one every `every` ms, from the first song started with nothing
    /// queued: the asks made, and when each was made with songs still to come.
    fn skipping(way: Way, skips: usize, every: u64, latency: u64) -> Vec<(u64, usize)> {
        let mut sim = Sim::new(way, latency).begin();
        for n in 1..=skips {
            sim.tick(n as u64 * every);
            sim.skip();
        }
        sim.tick(skips as u64 * every + 60_000);
        sim.asks
    }

    #[test]
    fn skipping_fast_asks_no_more_than_before_and_two_minutes_apart() {
        // Fifty skips in two minutes, the answers taking from no time to ten seconds.
        for latency in [0, 500, 2_000, 3_000, 5_000, 10_000] {
            let before = skipping(Way::Before, 50, 2_400, latency);
            let steady = skipping(Way::Steady, 50, 2_400, latency);
            eprintln!("50 skips in 2 min, answers in {latency} ms: asks before {}, steady {}", before.len(), steady.len());
            assert!(steady.len() <= before.len(), "latency {latency}: steady {steady:?} before {before:?}");
            // With songs still to come, never two asks within two minutes.
            let mut last: Option<u64> = None;
            for &(at, left) in &steady {
                if left > 0 {
                    assert!(last.is_none_or(|l| at - l >= GAP_MS), "latency {latency}: {steady:?}");
                }
                last = Some(at);
            }
        }
        // Skipping as fast as can be: still no more.
        for every in [100, 1_000, 5_000, 20_000] {
            let before = skipping(Way::Before, 50, every, 3_000).len();
            let steady = skipping(Way::Steady, 50, every, 3_000).len();
            eprintln!("50 skips {every} ms apart: asks before {before}, steady {steady}");
            assert!(steady <= before, "every {every}: steady {steady} before {before}");
        }
    }

    #[test]
    fn cleared_stays_cleared_until_another_song_starts() {
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.tick(1_000);
        assert_eq!((sim.shown(), sim.waiting()), (10, 2));
        let gone = sim.s.clear_upcoming();
        assert_eq!(gone.len(), 10);
        assert_eq!((sim.shown(), sim.waiting()), (0, 0));
        sim.tick(600_000);
        assert!(sim.coming().is_empty());
        assert_eq!(sim.asks.len(), 1, "nothing asked: no song started");
        // A batch on its way when cleared is let go.
        let mut sim = Sim::new(Way::Steady, 5_000).begin();
        sim.s.clear_upcoming();
        sim.tick(10_000);
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (0, 0, 1));
        // The next song started is picked for, at once (nothing left to play).
        sim.play("other");
        assert_eq!(sim.asks.len(), 2);
        sim.tick(20_000);
        assert_eq!(sim.shown(), SHOWN);
    }

    /// Cleared while a batch is on its way and a song of the run before wanted one
    /// too: that batch, back, refills nothing.
    #[test]
    fn cleared_while_a_song_waits_for_a_batch_stays_cleared() {
        let mut sim = Sim::new(Way::Steady, 5_000).begin();
        assert!(sim.s.picks.asking());
        assert!(!sim.s.picks.may_ask("next", false, 1_000), "a song wants one meanwhile");
        sim.s.clear_upcoming();
        sim.tick(10_000);
        assert!(!sim.s.picks.asking());
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (0, 0, 1), "nothing asked: cleared stays cleared");
    }

    #[test]
    fn a_song_taken_out_is_replaced_from_those_waiting_without_asking() {
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.tick(1_000);
        let third = sim.coming()[2].clone();
        let i = sim.s.upcoming()[2];
        sim.s.remove(i, true, true, &|_| false);
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (10, 1, 1));
        assert!(!sim.coming().contains(&third));
        // Twice more: the last one waiting, then none, and still nothing asked for.
        for _ in 0..2 {
            let i = sim.s.upcoming()[0];
            sim.s.remove(i, true, true, &|_| false);
        }
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (9, 0, 1));
        // Not picked again in a later batch.
        sim.script = vec![vec![song(&third), song("new")]];
        sim.tick(400_000);
        sim.skip();
        sim.tick(500_000);
        assert!(!sim.coming().contains(&third));
        assert!(sim.coming().contains(&"new".to_owned()));
    }

    #[test]
    fn the_listeners_own_songs_come_first_and_the_picked_ones_wait_for_them() {
        for shuffle in [false, true] {
            let mut sim = Sim::new(Way::Steady, 1_000).begin();
            sim.s.set_shuffle(shuffle);
            sim.tick(1_000);
            let picked = sim.coming();
            sim.queue("mine1");
            sim.queue("mine2");
            assert_eq!(sim.coming(), ["mine1", "mine2"], "shuffle {shuffle}");
            assert_eq!(sim.waiting(), 12);
            // Their songs play; nothing is asked for meanwhile.
            sim.tick(180_000);
            assert!(sim.skip());
            assert_eq!(sim.coming(), ["mine2"], "shuffle {shuffle}");
            sim.tick(360_000);
            assert!(sim.skip());
            assert_eq!(sim.s.current().unwrap().uri, "mine2");
            // The last of theirs: the picked songs come back, without asking.
            assert_eq!(sim.asks.len(), 1, "shuffle {shuffle}");
            assert_eq!(sim.shown(), SHOWN);
            if !shuffle {
                assert_eq!(sim.coming(), picked, "in their order");
            }
            assert_eq!(sim.waiting(), 2);
        }
    }

    #[test]
    fn nothing_while_listening_along_with_repeat_on_or_autoplay_off() {
        for (on, repeat) in [(false, Repeat::Off), (true, Repeat::All), (true, Repeat::Track)] {
            let mut sim = Sim::new(Way::Steady, 1_000);
            sim.on = on;
            sim.s.repeat = repeat;
            let mut sim = sim.begin();
            sim.tick(10_000);
            assert_eq!((sim.asks.len(), sim.shown()), (0, 0), "on {on}, repeat {}", repeat as u8);
        }
        // Turned off (or listening along) while a batch is on its way: it waits unseen,
        // and shows only once it may, as a song starts.
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.on = false;
        sim.tick(1_000);
        assert_eq!((sim.shown(), sim.waiting()), (0, 12));
        sim.on = true;
        sim.s.select(0);
        sim.started();
        assert_eq!((sim.shown(), sim.waiting(), sim.asks.len()), (10, 2, 1));
    }

    #[test]
    fn an_answer_after_the_song_changed() {
        // Skipped on to a song autoplay picked: the answer is for this run, and kept.
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.tick(1_000);
        for n in 1..=3 {
            sim.tick(n * 180_000);
            sim.skip();
        }
        sim.flying[0].0 = 3 * 180_000 + 30_000;
        sim.tick(3 * 180_000 + 10_000);
        sim.skip();
        sim.tick(3 * 180_000 + 30_000);
        assert_eq!((sim.shown(), sim.asks.len()), (10, 2));
        // The listener played something else meanwhile: let go, and the song they
        // started (with nothing after it) is asked about once it is.
        let mut sim = Sim::new(Way::Steady, 5_000).begin();
        sim.tick(1_000);
        sim.play("other");
        assert_eq!(sim.asks.len(), 1, "one on its way already");
        sim.script = vec![vec![song("for-seed")]];
        sim.tick(5_000);
        assert!(sim.coming().is_empty(), "the batch for the song before is let go");
        assert_eq!(sim.asks.len(), 2);
        assert_eq!(sim.flying[0].1.seed.uri, "other");
        sim.tick(10_000);
        assert_eq!(sim.shown(), SHOWN);
        // Before: kept only if the very song asked for still played.
        let mut sim = Sim::new(Way::Before, 5_000).begin();
        sim.tick(1_000);
        sim.play("other");
        sim.tick(5_000);
        assert_eq!((sim.shown(), sim.asks.len()), (0, 2));
    }

    #[test]
    fn nothing_queued_heard_waiting_or_turned_down_is_picked_again() {
        let mut sim = Sim::new(Way::Steady, 1_000);
        sim.unwanted.insert("no".into());
        sim.s.picks.played("heard-earlier");
        let mut sim = sim.begin();
        let batch = ["seed", "heard-earlier", "no", "a", "a", "b"].map(song).to_vec();
        sim.script = vec![batch];
        sim.tick(1_000);
        assert_eq!(sim.coming(), ["a", "b"]);
        // Queued, waiting or heard since: not again.
        sim.queue("mine");
        sim.tick(200_000);
        sim.skip();
        assert_eq!(sim.s.current().unwrap().uri, "mine");
        assert_eq!(sim.coming(), ["a", "b"]);
        // (Asked for now: only two to come, none waiting.)
        assert_eq!(sim.asks.len(), 2);
        sim.script = vec![["a", "b", "mine", "seed", "c", "c"].map(song).to_vec()];
        sim.tick(201_000);
        assert_eq!(sim.coming(), ["a", "b", "c"]);
        let mut sim = Sim::new(Way::Steady, 1_000).begin();
        sim.tick(1_000);
        assert_eq!(sim.waiting(), 2);
        // Turned down while it waited: passed over.
        sim.unwanted.insert("p11".into());
        sim.tick(180_000);
        sim.skip();
        assert!(!sim.coming().contains(&"p11".to_owned()));
        assert_eq!(sim.coming().last().unwrap(), "p12");
        // Never twice in Next up, however long it plays.
        for n in 2..200 {
            sim.tick(n * 180_000);
            sim.skip();
            sim.tick(n * 180_000 + 1_000);
            let coming = sim.coming();
            let unique: HashSet<&String> = coming.iter().collect();
            assert_eq!(unique.len(), coming.len());
            assert!(!coming.contains(&sim.s.current().unwrap().uri));
        }
    }

    #[test]
    fn an_answer_with_nothing_is_not_asked_again_and_again() {
        let mut sim = Sim::new(Way::Steady, 1_000);
        sim.script = vec![vec![]; 1000];
        let mut sim = sim.begin();
        sim.tick(1_000);
        assert_eq!(sim.asks.len(), 1);
        // The song started again and again (as from its page) asks nothing more.
        for n in 0..50 {
            sim.tick(2_000 + n * 1_000);
            sim.s.select(0);
            sim.started();
        }
        assert_eq!(sim.asks.len(), 1);
        // Only after twice the wait.
        sim.tick(2 * GAP_MS - 1);
        sim.started();
        assert_eq!(sim.asks.len(), 1);
        sim.tick(2 * GAP_MS + 1_000);
        sim.started();
        assert_eq!(sim.asks.len(), 2);
        sim.tick(2 * GAP_MS + 2_000);
        // Nothing again: four times the wait.
        sim.tick(2 * GAP_MS + 1_000 + 4 * GAP_MS - 1);
        sim.started();
        assert_eq!(sim.asks.len(), 2);
        // In a whole hour of starting it every second, a handful at most.
        for n in 0..3600 {
            sim.tick(10 * GAP_MS + n * 1_000);
            sim.started();
        }
        assert!(sim.asks.len() <= 6, "{} asks", sim.asks.len());
    }

    /// The first song's batch comes back empty because YouTube's gate is shut: with
    /// nothing queued, the music would stop after it. It is asked again once the gate
    /// opens (two minutes after the last ask at the soonest), and Next up fills.
    /// Before, it counted as "nothing new" for that song, never asked again.
    #[test]
    fn a_batch_that_couldnt_be_asked_is_asked_again_once_the_gate_opens() {
        use crate::autoplay::Retry;
        let mut sim = Sim::new(Way::Steady, 1_000);
        sim.gated = true;
        let mut sim = sim.begin();
        sim.tick(2_000);
        assert_eq!((sim.asks.len(), sim.shown()), (1, 0));
        // Still shut: it waits, and the song starting again asks nothing.
        assert!(matches!(sim.s.autoplay_retry(true, true, false, 10 * GAP_MS), Retry::Wait));
        // Open, but within two minutes of the last ask: not yet.
        sim.gated = false;
        assert!(matches!(sim.s.autoplay_retry(true, true, true, GAP_MS - 1), Retry::Wait));
        let Retry::Ask(again) = sim.s.autoplay_retry(true, true, true, GAP_MS) else { panic!("asked again once open") };
        assert!(matches!(sim.s.autoplay_retry(true, true, true, GAP_MS + 1), Retry::Gone), "one at a time");
        sim.now = GAP_MS;
        sim.ask(again);
        sim.tick(GAP_MS + 2_000);
        assert_eq!(sim.shown(), SHOWN, "Next up filled");
        // Autoplay turned off meanwhile: let go.
        let mut sim = Sim::new(Way::Steady, 1_000);
        sim.gated = true;
        let mut sim = sim.begin();
        sim.tick(2_000);
        assert!(matches!(sim.s.autoplay_retry(false, true, true, 10 * GAP_MS), Retry::Gone));
        assert!(matches!(sim.s.autoplay_retry(true, true, true, 10 * GAP_MS), Retry::Gone));
    }

    // ---- Smart shuffle: the list shuffled, with songs like it mixed in, asked for
    // through the same `Picks`, so bounded as autoplay is.

    /// A list of `n` songs by four artists, smart shuffled, the first playing.
    fn smart_sim(n: usize, latency: u64) -> Sim {
        let mut sim = Sim::new(Way::Steady, latency);
        sim.s.queue = (0..n).map(|i| Track { uri: format!("l{i}"), artists: format!("act{}", i % 4), ..Default::default() }).collect();
        sim.s.index = Some(0);
        sim.s.set_smart(true, &|_| false);
        sim
    }

    fn suggestions_ahead(sim: &Sim) -> Vec<usize> {
        sim.s.upcoming().iter().take(crate::shuffle::WINDOW).enumerate().filter(|(_, i)| sim.s.suggested(&sim.s.queue[**i].uri)).map(|(p, _)| p).collect()
    }

    fn list_songs(sim: &Sim) -> Vec<String> {
        let mut l: Vec<String> = sim.s.queue.iter().filter(|t| t.uri.starts_with('l')).map(|t| t.uri.clone()).collect();
        l.sort();
        l
    }

    #[test]
    fn smart_shuffle_asks_only_as_a_song_starts() {
        let mut sim = smart_sim(40, 3_000);
        assert!(sim.s.smart() && sim.s.shuffle());
        // Turned on with nothing waiting (not by the listener here, so not asking at
        // once: see `smart_turned_on`): nothing is asked.
        assert!(!sim.s.picks.asking());
        // The queue drawn, read and scrolled many times over asks nothing either.
        for _ in 0..100 {
            let _ = (sim.s.coming(20), sim.s.upcoming(), sim.s.auto_only(), sim.s.mine_ahead());
        }
        assert!(sim.asks.is_empty() && !sim.s.picks.asking());
        // The song starts: one batch is asked, seeded on one of the list's songs.
        sim.started();
        assert_eq!(sim.asks.len(), 1);
        assert!(sim.flying[0].1.seed.uri.starts_with('l'));
        sim.tick(3_000);
        // Mixed in: one after every two or three of the list's songs, none side by side.
        let at = suggestions_ahead(&sim);
        assert!(at.len() >= 6, "{at:?} in {:?}", sim.coming());
        assert!(at.windows(2).all(|w| w[1] - w[0] >= 3), "{at:?}");
        assert!(at[0] >= 1, "{at:?}");
        // Every one of the list's songs is still there, once.
        let mut want: Vec<String> = (0..40).map(|i| format!("l{i}")).collect();
        want.sort();
        assert_eq!(list_songs(&sim), want);
    }

    #[test]
    fn smart_shuffle_asks_one_at_a_time_and_gap_apart_however_fast_songs_go() {
        // Skipped every second, the answers slow (ten seconds): a long list.
        let mut sim = smart_sim(300, 10_000);
        sim.started();
        let mut most_flying = 0;
        for n in 1..=290u64 {
            sim.tick(n * 1_000);
            most_flying = most_flying.max(sim.flying.len());
            if !sim.skip() {
                break;
            }
        }
        sim.tick(10_000_000);
        assert_eq!(most_flying, 1, "one ask on its way at most");
        for w in sim.asks.windows(2) {
            assert!(w[1].0 - w[0].0 >= GAP_MS, "asks at {:?}", sim.asks);
        }
        // Under five minutes of skipping: three asks at most, for a list of 300.
        assert!(sim.asks.len() <= 3, "{:?}", sim.asks);
    }

    #[test]
    fn smart_shuffle_asks_about_a_batch_for_every_forty_songs_heard() {
        // Heard out, three minutes each: a batch of twelve lasts some thirty-five songs.
        let mut sim = smart_sim(120, 3_000);
        sim.started();
        let mut seeds = Vec::new();
        for n in 1..=150u64 {
            seeds.extend(sim.flying.iter().map(|(_, a)| a.seed.uri.clone()));
            sim.tick(n * 180_000);
            if !sim.skip() {
                break;
            }
            // Always a suggestion or two in the songs shown to come, once the first came.
            if sim.s.upcoming().len() > crate::shuffle::WINDOW && sim.flying.is_empty() {
                assert!(!suggestions_ahead(&sim).is_empty(), "song {n}: {:?}", sim.coming());
            }
        }
        // 120 songs of the list, about 48 suggestions: four or five batches, no more.
        assert!((2..=6).contains(&sim.asks.len()), "{:?}", sim.asks);
        // Each batch for another of the list's songs.
        seeds.dedup();
        let distinct: HashSet<&String> = seeds.iter().collect();
        assert_eq!(distinct.len(), seeds.len(), "{seeds:?}");
        assert!(seeds.iter().all(|s| s.starts_with('l')));
    }

    #[test]
    fn smart_shuffle_and_autoplay_never_ask_together() {
        // Smart shuffle asks while the list lasts; autoplay only once nothing of it is
        // left; both through one `Picks`: one ask on its way, one clock.
        let mut sim = smart_sim(8, 3_000);
        sim.started();
        for n in 1..=60u64 {
            sim.tick(n * 30_000);
            assert!(sim.flying.len() <= 1);
            if !sim.skip() {
                break;
            }
        }
        for w in sim.asks.windows(2) {
            assert!(w[1].0 - w[0].0 >= GAP_MS || w[1].1 == 0, "asks at {:?}", sim.asks);
        }
    }

    #[test]
    fn listening_along_smart_shuffle_asks_nothing() {
        let mut sim = smart_sim(40, 3_000);
        assert!(sim.s.autoplay_start(false, false, 0, &|_| false).is_none());
        assert!(!sim.s.picks.asking());
    }

    #[test]
    fn smart_shuffle_off_takes_its_songs_out_and_on_mixes_them_in_again() {
        let mut sim = smart_sim(40, 3_000);
        sim.started();
        sim.tick(3_000);
        let before = suggestions_ahead(&sim).len();
        assert!(before >= 2);
        let asks = sim.asks.len();
        // Off (leaving plain shuffle): none to come, the list's songs as they were.
        sim.s.set_smart(false, &|_| false);
        assert!(sim.s.shuffle() && !sim.s.smart());
        assert!(suggestions_ahead(&sim).is_empty());
        assert_eq!(sim.s.upcoming().len(), 39);
        // On again: mixed in from those kept, nothing asked.
        sim.s.set_smart(true, &|_| false);
        assert_eq!(suggestions_ahead(&sim).len(), before);
        assert_eq!(sim.asks.len(), asks);
        assert!(!sim.s.picks.asking());
    }

    #[test]
    fn the_shuffle_button_goes_off_shuffle_smart_off() {
        let mut sim = Sim::new(Way::Steady, 0);
        sim.s.queue = (0..12).map(|i| song(&format!("l{i}"))).collect();
        let s = &mut sim.s;
        let un = |_: &Track| false;
        assert!(!s.shuffle());
        s.cycle_shuffle(&un);
        assert!(s.shuffle() && !s.smart());
        s.picks.keep_first((0..6).map(|i| song(&format!("x{i}"))).collect());
        s.cycle_shuffle(&un);
        assert!(s.smart());
        assert!(s.upcoming().iter().any(|&i| s.suggested(&s.queue[i].uri)));
        // Heard one, then off: no suggestion is left anywhere but the song playing.
        let first = s.upcoming().into_iter().find(|&i| s.suggested(&s.queue[i].uri)).unwrap();
        s.go_to(first);
        s.cycle_shuffle(&un);
        assert!(!s.shuffle() && !s.smart());
        let left: Vec<usize> = (0..s.queue.len()).filter(|&i| s.suggested(&s.queue[i].uri)).collect();
        assert_eq!(left, [s.index.unwrap()]);
        assert_eq!(s.queue.len(), 13);
        s.cycle_shuffle(&un);
        assert!(s.shuffle() && !s.smart(), "round again: shuffle, not smart");
    }

    #[test]
    fn suggestions_keep_two_or_three_apart_however_often_filled() {
        // Turned on with songs waiting (filled then), then the song starts (filled
        // again), then song after song: always two or three of the list in between.
        let mut sim = Sim::new(Way::Steady, 3_000);
        sim.s.queue = (0..60).map(|i| song(&format!("l{i}"))).collect();
        sim.s.picks.keep_first((0..40).map(|i| song(&format!("x{i}"))).collect());
        sim.s.set_smart(true, &|_| false);
        for n in 0..40u64 {
            if n == 0 {
                sim.started();
            } else {
                sim.tick(n * 180_000);
                sim.skip();
            }
            let at = suggestions_ahead(&sim);
            assert!(at.windows(2).all(|w| (3..=4).contains(&(w[1] - w[0]))), "song {n}: {at:?}");
        }
        // Over the whole play order, none closer than two of the list's songs.
        let marks: Vec<usize> = sim.s.order.iter().enumerate().filter(|(_, i)| sim.s.suggested(&sim.s.queue[**i].uri)).map(|(p, _)| p).collect();
        assert!(marks.len() >= 12, "{marks:?}");
        assert!(marks[0] >= 2 && marks.windows(2).all(|w| (3..=4).contains(&(w[1] - w[0]))), "{marks:?}");
    }

    #[test]
    fn the_song_playing_says_whether_smart_shuffle_picked_it() {
        let mut sim = smart_sim(40, 3_000);
        sim.started();
        sim.tick(3_000);
        let (first, picked) = sim.s.now().unwrap();
        assert_eq!(first.uri, sim.s.current().unwrap().uri);
        assert!(!picked, "the list's own song is no pick");
        // A pick playing keeps its mark on the Now playing row.
        let i = sim.s.upcoming().into_iter().find(|&i| sim.s.suggested(&sim.s.queue[i].uri)).unwrap();
        let uri = sim.s.queue[i].uri.clone();
        sim.s.go_to(i);
        let (t, picked) = sim.s.now().unwrap();
        assert_eq!(t.uri, uri);
        assert!(picked, "a pick playing keeps its sparkle");
        // One of the list's songs after it: no mark.
        let j = sim.s.upcoming().into_iter().find(|&j| !sim.s.suggested(&sim.s.queue[j].uri)).unwrap();
        sim.s.go_to(j);
        let (t, picked) = sim.s.now().unwrap();
        assert_eq!(t.uri, sim.s.queue[j].uri);
        assert!(!picked);
        // Nothing playing: nothing to mark.
        sim.s.index = None;
        assert!(sim.s.now().is_none());
    }

    #[test]
    fn a_suggestion_taken_out_is_not_suggested_again() {
        let mut sim = smart_sim(40, 3_000);
        sim.started();
        sim.tick(3_000);
        let i = sim.s.upcoming().into_iter().find(|&i| sim.s.suggested(&sim.s.queue[i].uri)).unwrap();
        let uri = sim.s.queue[i].uri.clone();
        let count = suggestions_ahead(&sim).len();
        sim.s.remove(i, true, true, &|_| false);
        assert!(!sim.s.queue.iter().any(|t| t.uri == uri));
        assert!(!sim.s.suggested(&uri));
        // Another waiting takes its place; nothing asked.
        assert_eq!(suggestions_ahead(&sim).len(), count);
        assert_eq!(sim.asks.len(), 1);
    }

    /// A queue of `n` songs, the first playing, nothing else on.
    fn plain_state(n: usize) -> State {
        let mut s = Sim::new(Way::Steady, 0).s;
        s.queue = (0..n).map(|i| song(&format!("t{i}"))).collect();
        s
    }

    fn by(uri: &str, artist: &str, name: &str) -> Track {
        Track { uri: uri.into(), artists: artist.into(), name: name.into(), ..Default::default() }
    }

    #[test]
    fn smart_shuffle_turned_on_asks_at_once_when_nothing_waits() {
        let mut sim = Sim::new(Way::Steady, 3_000);
        sim.s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("song {i}"))).collect();
        // Shuffle, then smart shuffle: the listener's click asks, one batch, for one of the list's.
        let un = |_: &Track| false;
        sim.s.cycle_shuffle(&un);
        sim.s.cycle_shuffle(&un);
        let ask = sim.s.smart_turned_on(true, 0, &un).expect("asked at once");
        assert!(ask.seed.uri.starts_with('l') && sim.s.picks.asking());
        // Clicked off and on again at once: still one on its way, nothing more asked.
        sim.s.set_smart(false, &un);
        sim.s.set_smart(true, &un);
        assert!(sim.s.smart_turned_on(true, 1_000, &un).is_none());
        // The batch comes: mixed in at once, before any song starts.
        sim.ask(ask);
        sim.tick(3_000);
        assert!(suggestions_ahead(&sim).len() >= 6, "{:?}", sim.coming());
        // Another list started within GAP_MS of that ask: its first batch is asked at
        // once (the gap is the run's own), not only a song or two minutes later.
        sim.s.play_list((0..40).map(|i| by(&format!("m{i}"), &format!("band{}", i % 4), &format!("tune {i}"))).collect(), 0);
        let first = sim.s.smart_turned_on(true, GAP_MS - 1, &un).expect("a new list asks at once");
        assert!(first.seed.uri.starts_with('m') && sim.s.picks.asking());
        // Clicked off and on again meanwhile: still one on its way, nothing more asked.
        sim.s.set_smart(false, &un);
        sim.s.set_smart(true, &un);
        assert!(sim.s.smart_turned_on(true, GAP_MS, &un).is_none());
        // Listening along: never.
        assert!(sim.s.smart_turned_on(false, 10 * GAP_MS, &un).is_none());
        // With songs waiting enough for the places to come: nothing asked.
        let mut s = plain_state(40);
        s.picks.keep_first((0..30).map(|i| song(&format!("x{i}"))).collect());
        s.set_smart(true, &un);
        assert!(s.smart_turned_on(true, 0, &un).is_none() && !s.picks.asking());
    }

    /// A list started while a batch for what played before is on its way: once that
    /// batch is back (and let go), the new list's own is asked for then and there, not
    /// a song later, and only then (one at a time).
    #[test]
    fn a_batch_for_the_list_before_coming_back_asks_for_the_new_lists_own() {
        let mut sim = Sim::new(Way::Steady, 3_000);
        sim.s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("song {i}"))).collect();
        let un = |_: &Track| false;
        sim.s.cycle_shuffle(&un);
        sim.s.cycle_shuffle(&un);
        let ask = sim.s.smart_turned_on(true, 0, &un).expect("asked at once");
        sim.ask(ask);
        // Another list, a second later: the batch before is still on its way.
        sim.tick(1_000);
        sim.s.play_list((0..40).map(|i| by(&format!("m{i}"), &format!("band{}", i % 4), &format!("tune {i}"))).collect(), 0);
        assert!(sim.s.smart_turned_on(true, 1_000, &un).is_none(), "one on its way");
        assert_eq!(sim.asks.len(), 1);
        // It comes back: let go, and the new list's own asked for at once.
        sim.tick(3_000);
        assert_eq!(sim.asks.len(), 2, "asked again for the new list");
        assert!(sim.s.picks.asking());
        assert!(sim.flying.iter().all(|(_, a)| a.seed.uri.starts_with('m')), "for the new list");
        sim.tick(6_000);
        assert!(suggestions_ahead(&sim).len() >= 6, "{:?}", sim.coming());
    }

    #[test]
    fn a_suggestion_already_in_the_list_from_elsewhere_is_left_out() {
        let mut s = plain_state(0);
        s.queue = (0..20).map(|i| by(&format!("spotify:track:{i}"), &format!("act{}", i % 4), &format!("Song {i}"))).collect();
        // The same songs as uploads ("Artist - Song (Official Video)"), and new ones.
        let mut waiting: Vec<Track> = (0..20).map(|i| by(&format!("youtube:v{i}"), "Some Channel", &format!("act{} - Song {i} (Official Video)", i % 4))).collect();
        waiting.extend((0..20).map(|i| by(&format!("youtube:new{i}"), &format!("new{i}"), &format!("Other {i}"))));
        s.picks.keep_first(waiting);
        s.set_smart(true, &|_| false);
        let suggested: Vec<String> = s.queue.iter().filter(|t| s.suggested(&t.uri)).map(|t| t.uri.clone()).collect();
        assert!(!suggested.is_empty());
        assert!(suggested.iter().all(|u| u.starts_with("youtube:new")), "{suggested:?}");
    }

    #[test]
    fn new_songs_come_before_ones_heard_lately_or_saved() {
        let mut s = plain_state(40);
        let waiting: Vec<Track> = (0..12).map(|i| song(&format!("x{i}"))).collect();
        s.picks.keep_first(waiting);
        // Judged as their batch came: the first six heard lately or saved, the rest new.
        let now = 100 * 86_400;
        let fit = (0..12).map(|i| {
            let known = crate::shuffle::Known { last: (i < 3).then_some(now - 86_400), saved: (3..6).contains(&i), like: 0.0, ..Default::default() };
            (format!("x{i}"), crate::shuffle::fit(&known, now))
        });
        s.note_fit(fit.collect());
        s.set_smart(true, &|_| false);
        let order: Vec<String> = s.upcoming().into_iter().map(|i| s.queue[i].uri.clone()).filter(|u| u.starts_with('x')).collect();
        assert!(order.len() >= 6, "{order:?}");
        let first: Vec<usize> = order.iter().take(6).map(|u| u[1..].parse().unwrap()).collect();
        assert!(first.iter().all(|&i| i >= 6), "new ones first: {order:?}");
        // One heard over two months ago is new again; like the list, further ahead.
        let old = crate::shuffle::Known { last: Some(now - crate::shuffle::FRESH_AFTER - 1), ..Default::default() };
        let like = crate::shuffle::Known { like: 1.0, ..Default::default() };
        let heard = crate::shuffle::Known { last: Some(now), like: 1.0, ..Default::default() };
        assert!(crate::shuffle::fit(&like, now) > crate::shuffle::fit(&old, now));
        assert!(crate::shuffle::fit(&old, now) > crate::shuffle::fit(&heard, now));
    }

    #[test]
    fn suggestions_are_not_by_the_artist_beside_them_nor_twice_in_the_window() {
        let mut s = plain_state(0);
        s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("song {i}"))).collect();
        // Waiting: many by the list's own artists, a few by others (one twice).
        let mut waiting: Vec<Track> = (0..24).map(|i| by(&format!("x{i}"), &format!("act{}", i % 4), &format!("x song {i}"))).collect();
        waiting.extend((0..8).map(|i| by(&format!("o{i}"), &format!("other{}", i.min(6)), &format!("o song {i}"))));
        s.picks.keep_first(waiting);
        s.set_smart(true, &|_| false);
        let up: Vec<&Track> = s.upcoming().into_iter().take(crate::shuffle::WINDOW).map(|i| &s.queue[i]).collect();
        let artist = |t: &Track| crate::shuffle::artist_of(t);
        let mut seen = HashSet::new();
        for (p, t) in up.iter().enumerate().filter(|(_, t)| s.suggested(&t.uri)) {
            assert!(seen.insert(artist(t)), "{} twice in the window", artist(t));
            if p > 0 {
                assert_ne!(artist(up[p - 1]), artist(t), "after {}", up[p - 1].uri);
            }
            if let Some(n) = up.get(p + 1) {
                assert_ne!(artist(n), artist(t), "before {}", n.uri);
            }
        }
        assert!(seen.len() >= 6, "{seen:?}");
    }

    #[test]
    fn the_seed_is_a_song_of_the_list_not_skipped_and_by_another_artist_each_time() {
        let mut sim = Sim::new(Way::Steady, 0);
        sim.s.queue = (0..20).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("song {i}"))).collect();
        sim.s.set_shuffle(true);
        // Every song by act0 skipped often.
        for t in &sim.s.queue {
            let skips = if t.artists == "act0" { 5 } else { 0 };
            sim.s.hints.insert(t.uri.clone(), crate::shuffle::Hint { artist: t.artists.clone(), skips, last: None, affinity: None });
        }
        let mut artists = Vec::new();
        for _ in 0..6 {
            let seed = sim.s.smart_seed().unwrap();
            assert_ne!(seed.artists, "act0", "skipped often: {}", seed.uri);
            artists.push(seed.artists);
        }
        // Round the list's other artists in turn.
        assert!(artists.windows(3).all(|w| w[0] != w[1] && w[1] != w[2] && w[0] != w[2]), "{artists:?}");
    }

    #[test]
    fn gap_ms_blocked_ask_rolls_back_seeds_and_seed_artists() {
        let mut s = plain_state(0);
        s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("song {i}"))).collect();
        let un = |_: &Track| false;
        s.set_smart(true, &un);
        let ask1 = s.smart_turned_on(true, 0, &un).expect("initial ask with empty reserve");
        // Answer with a single track so it is consumed into the window, leaving reserve empty
        // while the window still wants more suggestions.
        assert!(s.autoplay_answer(&ask1, vec![by("fresh0", "Fresh0", "Fresh Track 0")], false, true, true, 1_000, &un).is_none());
        assert_eq!(s.picks.reserved(), 0);
        let seeds_before = s.smart.seeds.clone();
        let artists_before = s.smart.seed_artists.clone();
        assert_eq!(seeds_before.len(), 1);
        assert_eq!(artists_before.len(), 1);
        // Within GAP_MS, may_ask rejects: neither seeds nor seed_artists may mutate.
        assert!(s.smart_turned_on(true, GAP_MS - 1, &un).is_none());
        assert_eq!(s.smart.seeds, seeds_before, "GAP_MS-blocked ask must roll back seeds");
        assert_eq!(s.smart.seed_artists, artists_before, "GAP_MS-blocked ask must roll back seed_artists");
        // Once GAP_MS passes, the next ask succeeds and records the new seed and artist.
        let ask2 = s.smart_turned_on(true, GAP_MS, &un).expect("ask succeeds once GAP_MS elapsed");
        assert_ne!(ask2.seed.uri, ask1.seed.uri);
        assert!(s.smart.seeds.contains(&ask2.seed.uri));
        assert_eq!(s.smart.seed_artists.len(), artists_before.len() + 1);
    }

    #[test]
    fn smart_fill_places_at_most_one_cross_platform_copy_in_a_single_pass() {
        let mut s = plain_state(0);
        s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("Song {i}"))).collect();
        // Reserve holds a Spotify copy and a YouTube upload of the same song (different
        // channel/artists strings so `shown` alone would not dedupe them), plus other tracks.
        let mut waiting = vec![
            by("spotify:track:dup", "Dup Artist", "Same Song"),
            by("youtube:dup", "Some Channel", "Dup Artist - Same Song (Official Video)"),
        ];
        waiting.extend((0..12).map(|i| by(&format!("spotify:track:other{i}"), &format!("Other{i}"), &format!("Other Song {i}"))));
        s.picks.keep_first(waiting);
        s.set_smart(true, &|_| false);
        let placed_dups: Vec<String> = s.queue.iter().filter(|t| s.suggested(&t.uri) && (t.uri == "spotify:track:dup" || t.uri == "youtube:dup")).map(|t| t.uri.clone()).collect();
        assert_eq!(placed_dups.len(), 1, "at most one copy placed in a single pass: {placed_dups:?}");
        assert!(!s.picks.reserve().any(|t| t.uri == "spotify:track:dup" || t.uri == "youtube:dup"), "other copy dropped from reserve");
        // Empty-artist tracks with a generic title ("Intro") do not collide on song_key,
        // and empty-artist seeds do not consume a seed_artists slot.
        let mut s2 = plain_state(0);
        s2.queue = std::iter::once(by("local:0", "", "Intro")).chain((1..40).map(|i| by(&format!("l{i}"), "", &format!("Track {i}")))).collect();
        let mut waiting2 = vec![by("local:intro1", "", "Intro"), by("local:intro2", "", "Intro")];
        waiting2.extend((0..10).map(|i| by(&format!("local:other{i}"), &format!("Other{i}"), &format!("Other {i}"))));
        s2.picks.keep_first(waiting2);
        s2.set_smart(true, &|_| false);
        assert!(s2.suggested("local:intro1") && s2.suggested("local:intro2"), "empty-artist Intro tracks must not collide");
        let _ = s2.smart_seed().unwrap();
        assert!(s2.smart.seed_artists.is_empty(), "empty artist must not consume a seed_artists slot");
    }

    #[test]
    fn smart_fill_spaces_uploads_on_studio_welcomes_leaks_on_unreleased_and_dedups_playlist_remixes() {
        let now = 1_900_000_000;
        let tagged = |mut t: Track, title: &str| {
            t.from = Some(Arc::new(crate::jump::Source {
                kind: crate::Kind::Playlist,
                card: crate::api::Card { id: "pl".into(), name: title.into(), ..Default::default() },
            }));
            t
        };

        // 1. Studio playlist: uploads spaced with >= 2 official suggestions between them,
        // and never placed back-to-back even when uploads carry higher scores.
        let mut s = plain_state(0);
        s.queue = (0..40).map(|i| tagged(by(&format!("spotify:track:l{i}"), &format!("Artist{}", i % 5), &format!("Track {i}")), "Daily Mix")).collect();
        assert_eq!(s.list_intent(), crate::blend::Intent::Studio);
        let mut waiting = vec![
            by("soundcloud:u1", "UpArtist1", "Cut 1 (Live)"),
            by("soundcloud:u2", "UpArtist2", "Cut 2 (Unreleased)"),
            by("soundcloud:u3", "UpArtist3", "Cut 3 (Live)"),
        ];
        for i in 0..8 {
            waiting.push(by(&format!("spotify:track:off{i}"), &format!("Official{i}"), &format!("Official {i}")));
        }
        // Force high scores on uploads to prove spacing still enforces >= 2 official picks between them.
        let mut fit = std::collections::HashMap::new();
        for u in ["soundcloud:u1", "soundcloud:u2", "soundcloud:u3"] {
            fit.insert(u.to_owned(), 5.0);
        }
        for i in 0..8 {
            fit.insert(format!("spotify:track:off{i}"), 1.0);
        }
        s.picks.keep_first(waiting);
        s.note_fit(fit);
        s.set_smart(true, &|_| false);
        let suggested: Vec<&Track> = s.upcoming().into_iter().take(crate::shuffle::WINDOW).map(|i| &s.queue[i]).filter(|t| s.suggested(&t.uri)).collect();
        let up_positions: Vec<usize> = suggested.iter().enumerate().filter(|(_, t)| crate::blend::is_upload(t)).map(|(i, _)| i).collect();
        assert!(up_positions.len() >= 2, "expected spaced uploads to enter window: {:?}", suggested.iter().map(|t| &t.uri).collect::<Vec<_>>());
        for w in up_positions.windows(2) {
            assert!(w[1] - w[0] >= 3, "Studio must keep >= 2 official suggestions between uploads: {up_positions:?}");
        }

        // Studio with ONLY uploads in reserve: falls back cleanly to placing remaining uploads
        // instead of stalling permanently once non-uploads run out!
        let mut s_only_up = plain_state(0);
        s_only_up.queue = (0..40).map(|i| tagged(by(&format!("spotify:track:o{i}"), &format!("Artist{}", i % 5), &format!("Track {i}")), "Studio Mix")).collect();
        s_only_up.picks.keep_first(vec![
            by("soundcloud:only1", "UpA", "Cut A (Live)"),
            by("soundcloud:only2", "UpB", "Cut B (Live)"),
            by("soundcloud:only3", "UpC", "Cut C (Live)"),
        ]);
        s_only_up.set_smart(true, &|_| false);
        let only_up_sugg: Vec<&Track> = s_only_up.upcoming().into_iter().take(crate::shuffle::WINDOW).map(|i| &s_only_up.queue[i]).filter(|t| s_only_up.suggested(&t.uri)).collect();
        assert_eq!(only_up_sugg.len(), 3, "Studio must fall back to remaining uploads instead of stalling: {:?}", only_up_sugg.iter().map(|t| &t.uri).collect::<Vec<_>>());
        assert_eq!(s_only_up.picks.reserved(), 0, "reserve drained cleanly without stalling");

        // Played uploads in history before `base` (`at + 1`) do NOT block the first upcoming upload.
        let mut s_hist = plain_state(0);
        s_hist.queue = (0..40).map(|i| tagged(by(&format!("spotify:track:h{i}"), &format!("Artist{}", i % 5), &format!("Track {i}")), "Studio Mix")).collect();
        s_hist.set_smart(true, &|_| false);
        // Mark the currently playing song (at index `at`, before `base`) as a previously-suggested upload.
        let cur_idx = s_hist.order[s_hist.at];
        s_hist.queue[cur_idx] = by("soundcloud:played_up", "OldUp", "Already Heard (Live)");
        s_hist.smart.songs.insert("soundcloud:played_up".into());
        let mut hist_fit = std::collections::HashMap::new();
        hist_fit.insert("soundcloud:fresh_up".into(), 5.0);
        hist_fit.insert("spotify:track:hist_off".into(), 1.0);
        s_hist.picks.keep_first(vec![
            by("soundcloud:fresh_up", "FreshUp", "Fresh Cut (Live)"),
            by("spotify:track:hist_off", "OfficialH", "Official H"),
        ]);
        s_hist.note_fit(hist_fit);
        s_hist.smart_fill(&|_| false);
        let first_sugg = s_hist.upcoming().into_iter().map(|i| &s_hist.queue[i]).find(|t| s_hist.suggested(&t.uri)).map(|t| t.uri.as_str());
        assert_eq!(first_sugg, Some("soundcloud:fresh_up"), "played upload before base must not block upcoming upload");

        // YouTube-heavy playlist (>= 50% youtube: tracks): skips Studio upload spacing.
        let mut s_yt = plain_state(0);
        s_yt.queue = (0..40).map(|i| tagged(by(&format!("youtube:ytlist{i:05}"), &format!("YTArtist{}", i % 5), &format!("Video {i}")), "My YouTube Mix")).collect();
        assert_eq!(s_yt.list_intent(), crate::blend::Intent::Studio);
        assert!(s_yt.list_is_upload_heavy());
        let mut yt_fit = std::collections::HashMap::new();
        yt_fit.insert("soundcloud:yt1".into(), 5.0);
        yt_fit.insert("soundcloud:yt2".into(), 4.5);
        yt_fit.insert("spotify:track:yt_off".into(), 1.0);
        s_yt.picks.keep_first(vec![
            by("soundcloud:yt1", "Up1", "YT Cut 1 (Live)"),
            by("soundcloud:yt2", "Up2", "YT Cut 2 (Live)"),
            by("spotify:track:yt_off", "Off1", "Off 1"),
        ]);
        s_yt.note_fit(yt_fit);
        s_yt.set_smart(true, &|_| false);
        let yt_sugg: Vec<&str> = s_yt.upcoming().into_iter().take(crate::shuffle::WINDOW).map(|i| &s_yt.queue[i]).filter(|t| s_yt.suggested(&t.uri)).map(|t| t.uri.as_str()).collect();
        assert_eq!(&yt_sugg[..2], &["soundcloud:yt1", "soundcloud:yt2"], "upload-heavy YouTube playlist skips Studio upload spacing: {yt_sugg:?}");

        // 2. Unreleased playlist ("Ye Leaks"): UnreleasedOrDemo uploads welcomed first-class
        // back-to-back while RemixOrFlip is dropped.
        let mut s_unrel = plain_state(0);
        s_unrel.queue = (0..40).map(|i| tagged(by(&format!("local:ye{i}"), "Ye", &format!("Can U Be {i}")), "Ye Leaks")).collect();
        assert_eq!(s_unrel.list_intent(), crate::blend::Intent::Unreleased);
        let leaks = vec![
            by("soundcloud:leak1", "VaultA", "Ye - Alien (Unreleased)"),
            by("soundcloud:leak2", "VaultB", "Ye - Chakras (Demo v1)"),
            by("soundcloud:rmx1", "DJX", "Ye - Flashing Lights (Club Remix)"),
        ];
        let mut fit_unrel = std::collections::HashMap::new();
        for t in &leaks {
            let known = crate::shuffle::Known {
                last: None,
                saved: false,
                like: 1.0,
                upload: true,
                upload_class: crate::blend::title_class(t),
                intent: crate::blend::Intent::Unreleased,
                ..Default::default()
            };
            fit_unrel.insert(t.uri.clone(), crate::shuffle::fit(&known, now));
        }
        s_unrel.picks.keep_first(leaks);
        s_unrel.note_fit(fit_unrel);
        s_unrel.set_smart(true, &|_| false);
        let unrel_uris: Vec<&str> = s_unrel.queue.iter().filter(|t| s_unrel.suggested(&t.uri)).map(|t| t.uri.as_str()).collect();
        assert!(unrel_uris.contains(&"soundcloud:leak1") && unrel_uris.contains(&"soundcloud:leak2"), "Unreleased welcomes consecutive leaks: {unrel_uris:?}");
        assert!(!unrel_uris.contains(&"soundcloud:rmx1"), "Unreleased drops RemixOrFlip: {unrel_uris:?}");

        // 3. Playlist remix dedup: on Studio (even with remix_score > 0.20), a remix of a
        // song already in the playlist is dropped, while a remix of a NEW song (including a
        // superstring title like "Love Me" vs "Love") is allowed; on Intent::Remix, a remix
        // of a playlist song IS allowed.
        let mut s_dedup = plain_state(0);
        s_dedup.queue = (0..40)
            .map(|i| {
                let (artist, name) = match i {
                    0 => ("Kanye West".to_owned(), "Flashing Lights".to_owned()),
                    1 => ("Kendrick Lamar".to_owned(), "Love".to_owned()),
                    _ => (format!("Artist{}", i % 5), format!("Track {i}")),
                };
                tagged(by(&format!("spotify:track:d{i}"), &artist, &name), "Favorites")
            })
            .collect();
        s_dedup.smart.remix_score = 0.50;
        s_dedup.picks.keep_first(vec![
            by("soundcloud:dup_rmx", "Kaytranada", "Kanye West - Flashing Lights (Kaytranada Flip)"),
            by("soundcloud:dup_love", "DJLove", "Love (Club Remix)"),
            by("soundcloud:new_love_me", "Kendrick Lamar", "Love Me (Club Remix)"),
            by("soundcloud:new_rmx", "DJNew", "Kanye West - Street Lights (Club Remix)"),
            by("spotify:track:off_a", "OtherA", "Other A"),
            by("spotify:track:off_b", "OtherB", "Other B"),
            by("spotify:track:off_c", "OtherC", "Other C"),
        ]);
        s_dedup.set_smart(true, &|_| false);
        assert!(!s_dedup.suggested("soundcloud:dup_rmx"), "remix of a playlist song must be dropped when intent != Remix");
        assert!(s_dedup.suggested("soundcloud:new_rmx") || s_dedup.suggested("soundcloud:new_love_me"), "remixes of new songs (including 'Love Me' vs 'Love') are not deduped");
        assert!(!s_dedup.picks.reserve().any(|t| t.uri == "soundcloud:dup_rmx"), "playlist remix dup evicted from reserve");

        let mut s_rmx_pl = plain_state(0);
        s_rmx_pl.queue = (0..40)
            .map(|i| {
                let name = if i == 0 { "Flashing Lights".to_owned() } else { format!("Track {i}") };
                let artist = if i == 0 { "Kanye West".to_owned() } else { format!("Artist{}", i % 5) };
                tagged(by(&format!("spotify:track:r{i}"), &artist, &name), "Club Remixes")
            })
            .collect();
        assert_eq!(s_rmx_pl.list_intent(), crate::blend::Intent::Remix);
        s_rmx_pl.picks.keep_first(vec![by("soundcloud:dup_rmx2", "Kaytranada", "Kanye West - Flashing Lights (Kaytranada Flip)")]);
        s_rmx_pl.set_smart(true, &|_| false);
        assert!(s_rmx_pl.suggested("soundcloud:dup_rmx2"), "Intent::Remix allows remixes of playlist songs");

        // 4. Autoplay upload filter preserves official non-upload catalog remixes from dig::radio
        // while gating uploaded remixes when remix_score <= 0.20.
        let mut batch = vec![
            by("spotify:track:cat_rmx", "Kanye West", "Flashing Lights (Official Remix)"),
            by("soundcloud:up_rmx", "DJ", "Kanye West - Flashing Lights (Club Remix)"),
            by("soundcloud:up_live", "Fan", "Kanye West - Flashing Lights (Live)"),
        ];
        super::filter_autoplay_uploads(&mut batch, crate::blend::Intent::Studio, 0.0);
        let kept: Vec<&str> = batch.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(kept, vec!["spotify:track:cat_rmx", "soundcloud:up_live"], "official catalog remix must stay while uploaded remix is gated");
    }

    /// Forty of the list's songs by four artists, twelve suggestions waiting, smart
    /// shuffle on: some of them mixed in.
    fn smart_mix() -> State {
        let mut s = plain_state(0);
        s.queue = (0..40).map(|i| by(&format!("l{i}"), &format!("act{}", i % 4), &format!("Song {i}"))).collect();
        s.picks.keep_first((0..12).map(|i| by(&format!("p{i}"), &format!("Pick{i}"), &format!("Pick song {i}"))).collect());
        s.set_smart(true, &|_| false);
        assert!(s.upcoming().iter().any(|&i| s.suggested(&s.queue[i].uri)), "some suggestions mixed in");
        s
    }

    fn picks_coming(s: &State) -> Vec<String> {
        s.upcoming().into_iter().map(|i| s.queue[i].uri.clone()).filter(|u| s.suggested(u)).collect()
    }

    fn handle_of(s: State) -> PlayerHandle {
        let (tx, _rx) = lanes();
        PlayerHandle { state: Arc::new(Mutex::new(s)), tx, loads: Default::default(), chosen: Default::default(), volume: Default::default() }
    }

    /// One with no engine behind it, for the overlay's tests: it has a state to show, and
    /// plays nothing.
    pub(crate) fn silent() -> PlayerHandle {
        handle_of(plain_state(0))
    }

    /// Clear leaves no cleared song marked as smart shuffle's, nor as one that plays
    /// once: the uri may come back as anything else.
    #[test]
    fn clear_forgets_cleared_suggestions_and_once() {
        let mut s = smart_mix();
        let picks = picks_coming(&s);
        s.once.insert("mine:1".into());
        s.queue_mine(song("mine:1"));
        let _ = s.clear_upcoming();
        for p in &picks {
            assert!(!s.suggested(p), "{p} still marked after Clear");
            assert!(!s.once.contains(p), "{p} still plays once after Clear");
        }
        assert!(!s.once.contains("mine:1"), "the listener's cleared song still plays once");
        assert!(s.smart.songs.iter().all(|u| s.queue.iter().any(|t| t.uri == *u)), "only songs in the queue are marked: {:?}", s.smart.songs);
    }

    /// Undo of Clear: smart shuffle's songs come back as its songs, marked, and placed
    /// as it places them (one after two or three of the list's, within its window);
    /// the rest wait unseen. The list's songs and the listener's are all back.
    #[test]
    fn undo_of_clear_puts_suggestions_back_marked_and_spaced() {
        let s = smart_mix();
        let picks = picks_coming(&s);
        let handle = handle_of(s);
        let gone = handle.clear_upcoming();
        handle.put_back(gone);
        let s = handle.state.locked();
        for p in &picks {
            let rows = s.queue.iter().filter(|t| t.uri == *p).count();
            let waiting = s.picks.reserve().any(|t| t.uri == *p);
            assert!((rows == 1 && s.suggested(p)) || (rows == 0 && waiting), "{p}: {rows} rows, marked {}, waiting {waiting}", s.suggested(p));
        }
        assert!(s.queue.iter().filter(|t| t.uri.starts_with('p')).all(|t| s.suggested(&t.uri)), "every pick in the queue is marked");
        assert_eq!(s.queue.iter().filter(|t| t.uri.starts_with('l')).count(), 40, "the list's songs are all back");
        let up = s.upcoming();
        let mut since = usize::MAX;
        for (k, &i) in up.iter().enumerate() {
            if s.suggested(&s.queue[i].uri) {
                assert!(since >= 2, "suggestion at place {k} after only {since} of the list's: {:?}", up.iter().map(|&i| &s.queue[i].uri).collect::<Vec<_>>());
                assert!(k < crate::shuffle::WINDOW + picks.len(), "suggestion at place {k}, past smart shuffle's window");
                since = 0;
            } else {
                since = since.saturating_add(1);
            }
        }
    }

    /// The listener queues (Add to queue) a song smart shuffle had mixed in: one row
    /// of it, theirs, unmarked.
    #[test]
    fn queueing_a_suggested_song_takes_the_suggestion_out() {
        let mut s = smart_mix();
        let p = picks_coming(&s)[0].clone();
        let n = s.queue.len();
        s.once.insert(p.clone());
        s.queue_mine(song(&p));
        assert_eq!(s.queue.iter().filter(|t| t.uri == p).count(), 1, "one row of {p}");
        assert_eq!(s.queue.len(), n, "the suggestion made way");
        assert!(!s.suggested(&p), "the listener's song isn't marked");
        assert!(s.mine.contains(&p));
        assert!(!s.of_list(s.queue.iter().find(|t| t.uri == p).unwrap()));
        assert_eq!(s.queue[s.upcoming()[0]].uri, p, "theirs comes next");
    }

    /// Play next of a song smart shuffle had mixed in: the same.
    #[test]
    fn play_next_of_a_suggested_song_takes_the_suggestion_out() {
        let mut s = smart_mix();
        let p = picks_coming(&s)[1].clone();
        let n = s.queue.len();
        s.once.insert(p.clone());
        s.insert_next(song(&p));
        s.mine.insert(p.clone());
        assert_eq!(s.queue.iter().filter(|t| t.uri == p).count(), 1, "one row of {p}");
        assert_eq!(s.queue.len(), n, "the suggestion made way");
        assert!(!s.suggested(&p), "the listener's song isn't marked");
        assert_eq!(s.queue[s.upcoming()[0]].uri, p, "theirs comes next");
        // The song playing, queued again, stays where it is.
        let cur = s.current().unwrap().uri.clone();
        let before = s.queue.len();
        s.insert_next(song(&cur));
        assert_eq!(s.queue.len(), before + 1);
        assert_eq!(s.current().unwrap().uri, cur);
    }

    /// The queue's rows are read in one go: each shows the song at its index, with that
    /// song's mark, even after smart shuffle (or anything) changed the queue since the
    /// row count was read; a click on a row acts on the song it showed.
    #[test]
    fn queue_rows_are_one_consistent_view() {
        let mut s = smart_mix();
        let stale = s.upcoming();
        let shown: Vec<(usize, String)> = stale.iter().map(|&i| (i, s.queue[i].uri.clone())).collect();
        // The queue changes between the count and the rows: a song goes in up front
        // (every index after it moves), and a suggestion is taken out.
        s.queue_mine(song("mine:1"));
        let p = picks_coming(&s)[0].clone();
        let at = s.queue.iter().position(|t| t.uri == p).unwrap();
        s.remove(at, false, true, &|_| false);
        // Reading the old indices now would show other songs (the bug).
        assert!(stale.iter().zip(&shown).any(|(&i, (_, u))| s.queue.get(i).is_none_or(|t| t.uri != *u)), "the queue did move");
        let up = s.upcoming();
        let rows = s.rows(0..stale.len());
        assert_eq!(rows.len(), up.len().min(stale.len()));
        for (k, (r, i, t, suggested)) in rows.iter().enumerate() {
            assert_eq!(*r, k);
            assert_eq!(*i, up[k], "row {k}'s index is the song to come there");
            assert_eq!(t.uri, s.queue[*i].uri, "row {k} shows the song at its index");
            assert_eq!(*suggested, s.suggested(&t.uri), "row {k} wears its own song's mark");
        }
        let window = s.rows(5..9);
        assert_eq!(window.iter().map(|w| w.1).collect::<Vec<_>>(), up[5..9].to_vec(), "a slice reads the same places");
        // A row shown before the change still finds its song; one taken out finds none.
        for (i, u) in &shown {
            match s.shown(*i, u) {
                Some(j) => assert_eq!(s.queue[j].uri, *u),
                None => assert_eq!(*u, p, "only the suggestion taken out is gone"),
            }
        }
    }

    /// The list going on (`enqueue_listed`) brings a song smart shuffle had mixed in:
    /// it is the list's now, unmarked, and comes round again under Repeat: all.
    #[test]
    fn a_suggested_song_queued_as_the_list_going_on_loops() {
        let s = smart_mix();
        let p = picks_coming(&s)[0].clone();
        assert!(s.once.contains(&p));
        let handle = handle_of(s);
        handle.list_goes_on(vec![song(&p)]);
        let s = handle.state.locked();
        assert!(!s.suggested(&p), "unmarked");
        assert!(!s.once.contains(&p), "no longer plays once");
        let i = s.queue.iter().position(|t| t.uri == p).unwrap();
        assert!(s.loops(i), "comes round again under Repeat: all");
    }

    /// Alone, a list or a song played keeps the songs the listener queued themselves:
    /// they come right after the new pick, in their order, as in a party's host's queue
    /// (they were wiped, and Add to queue lost to the next click on a song).
    #[test]
    fn a_song_played_alone_keeps_what_the_listener_queued() {
        for shuffle in [false, true] {
            let handle = handle_of(plain_state(0));
            handle.state.locked().set_shuffle(shuffle);
            handle.play_tracks(vec![song("a"), song("b"), song("c")], 0);
            handle.enqueue(song("q1"), false);
            handle.enqueue(song("q2"), false);
            handle.play_tracks(vec![song("d")], 0);
            let s = handle.state.locked();
            assert_eq!(s.current().map(|t| t.uri.as_str()), Some("d"), "shuffle {shuffle}");
            let coming: Vec<String> = s.upcoming().into_iter().map(|i| s.queue[i].uri.clone()).collect();
            assert_eq!(coming, ["q1", "q2"], "shuffle {shuffle}: the queued songs follow the pick, the last list's rest gone");
            assert_eq!(s.mine_ahead(), 2);
            assert!(s.once.contains("q1") && s.once.contains("q2"), "still played once");
        }
    }

    /// Alone, more of the list playing (songs that arrived after Play, a radio's next
    /// batch) goes to the end of the queue, in its order, and is not the listener's
    /// own queue: it was put ahead of the rest of the first batch, and a song queued
    /// after it went behind the whole batch.
    #[test]
    fn more_of_a_list_played_alone_goes_to_the_end_and_is_not_the_listeners_queue() {
        let handle = handle_of(plain_state(0));
        handle.play_tracks(vec![song("a1"), song("a2"), song("a3")], 0);
        handle.enqueue_listed(vec![song("b1"), song("b2")]);
        let coming = |h: &PlayerHandle| -> Vec<String> {
            let s = h.state.locked();
            s.upcoming().into_iter().map(|i| s.queue[i].uri.clone()).collect()
        };
        assert_eq!(coming(&handle), ["a2", "a3", "b1", "b2"]);
        assert_eq!(handle.state.locked().mine_ahead(), 0, "the list's songs are not the listener's queue");
        // A song queued now plays next, not after the batch.
        handle.enqueue(song("q"), false);
        assert_eq!(coming(&handle), ["q", "a2", "a3", "b1", "b2"]);
        // The next batch still goes to the end, behind the song queued.
        handle.enqueue_listed(vec![song("c1")]);
        assert_eq!(coming(&handle), ["q", "a2", "a3", "b1", "b2", "c1"]);
        // And the next list played takes the list's place, not the queued song's.
        handle.play_tracks(vec![song("z")], 0);
        assert_eq!(coming(&handle), ["q"]);
        // Shuffled, the batch is dealt in after the songs queued, never ahead of them.
        for _ in 0..40 {
            let handle = handle_of(plain_state(0));
            handle.state.locked().set_shuffle(true);
            handle.play_tracks(vec![song("a1"), song("a2"), song("a3")], 0);
            handle.enqueue(song("q1"), false);
            handle.enqueue(song("q2"), false);
            handle.enqueue_listed(vec![song("b1"), song("b2")]);
            let next = coming(&handle);
            assert_eq!(next[..2], ["q1", "q2"], "{next:?}");
            assert_eq!(next.len(), 6);
        }
    }

    /// Choose a version of a suggestion: the new version plays once too, the old one
    /// is forgotten.
    #[test]
    fn choosing_a_version_of_a_suggestion_moves_once() {
        let s = smart_mix();
        let p = picks_coming(&s)[0].clone();
        let handle = handle_of(s);
        assert!(handle.replace(&p, by("v:new", "Pick0", "Pick song 0")));
        let s = handle.state.locked();
        assert!(s.suggested("v:new") && !s.suggested(&p));
        assert!(s.once.contains("v:new"), "the chosen version plays once");
        assert!(!s.once.contains(&p), "the old version is forgotten");
    }
}

/// A playlist played as a mix (see `transitions`): when and how each seam hands over,
/// what bars one, and a seam tried out on its own.
#[cfg(test)]
mod mix_tests {
    use super::*;
    use crate::transitions::{self as tr, TransitionEdge, TransitionMode};

    fn edge(mode: TransitionMode, fade_secs: u8, out_trim_ms: u32, in_offset_ms: u32) -> TransitionEdge {
        TransitionEdge { from_uri: "a".into(), to_uri: "b".into(), from_slot: None, mode, fade_secs, out_trim_ms, in_offset_ms }
    }

    fn from_list(uri: &str, list: &str) -> Track {
        let card = crate::api::Card { id: list.into(), ..Default::default() };
        Track { uri: uri.into(), from: Some(Arc::new(crate::jump::Source { kind: crate::Kind::Playlist, card })), ..Default::default() }
    }

    const NO_BARS: CrossfadeBars = CrossfadeBars { party: false, video: false, spotify: false, not_here: false, album: false };

    #[test]
    fn a_seam_is_timed_from_its_trims() {
        // A fade of 6 s, leaving the song 10 s early and starting the next 20 s in.
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::BassSwap, 6, 10_000, 20_000))).unwrap();
        assert_eq!(plan, SeamPlan { mode: TransitionMode::BassSwap, fade_ms: 6_000, due_ms: 184_000, end_ms: 190_000, in_ms: 20_000, trims: true, tempo_glide: None });
        // No seam: Settings' crossfade as before, or nothing with it off.
        let plain = seam_plan(5_000, TransitionMode::Fade, 200_000, 180_000, NO_BARS, None).unwrap();
        assert_eq!((plain.mode, plain.fade_ms, plain.due_ms, plain.in_ms, plain.trims), (TransitionMode::Fade, 5_000, 195_000, 0, false));
        assert_eq!(seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, None), None);
    }

    /// A blend too short to be made is never planned: into a next song so short that a
    /// third of it is under a second, there is none (the song plays out, the next starts
    /// as usual), by Settings' crossfade or a seam alike. Whatever is planned (and told
    /// to a listening party's room, see `along::plan_seam`) is what the player then
    /// begins: a room never makes a cut of a blend its host let go of.
    #[test]
    fn effective_crossfade_ms_returns_zero_below_crossfade_least_ms() {
        for (next_ms, third) in [(500, 166), (1_000, 333), (2_997, 999)] {
            assert_eq!(next_ms / 3, third);
            assert_eq!(effective_crossfade_ms(6_000, 200_000, next_ms), 0, "a blend of {third} ms");
            assert_eq!(crossfade_for(6_000, 200_000, next_ms, NO_BARS), 0);
            assert_eq!(seam_plan(6_000, TransitionMode::Fade, 200_000, next_ms, NO_BARS, None), None);
            // A seam made by hand: none, or a cut where it trims.
            assert_eq!(seam_plan(0, TransitionMode::Fade, 200_000, next_ms, NO_BARS, Some(&edge(TransitionMode::Fade, 3, 0, 0))), None);
            let cut = seam_plan(0, TransitionMode::Fade, 200_000, next_ms, NO_BARS, Some(&edge(TransitionMode::Fade, 3, 5_000, 0))).unwrap();
            assert_eq!((cut.mode, cut.fade_ms, cut.due_ms, cut.end_ms), (TransitionMode::HardCut, 0, 195_000, 195_000));
        }
        assert_eq!(effective_crossfade_ms(6_000, 200_000, 3_000), CROSSFADE_LEAST_MS);
        assert_eq!(effective_crossfade_ms(6_000, 200_000, 3_600), 1_200);
        assert_eq!(effective_crossfade_ms(1_000, 200_000, 200_000), 1_000);
        // Whatever is planned is begun, when due, as planned.
        for next_ms in [0, 400, 1_000, 2_999, 3_000, 4_000, 9_000, 30_000, 180_000] {
            for seam in [None, Some(edge(TransitionMode::Overlap, 4, 0, 0)), Some(edge(TransitionMode::Fade, 2, 8_000, 1_500)), Some(edge(TransitionMode::HardCut, 0, 0, 0))] {
                let Some(plan) = seam_plan(6_000, TransitionMode::Fade, 200_000, next_ms, NO_BARS, seam.as_ref()) else { continue };
                let spec = armed(&plan, plan.due_ms.saturating_sub(CROSSFADE_ARM_MS)).unwrap_or_else(|| panic!("planned and never begun: {plan:?}"));
                assert_eq!((spec.mode, (spec.fade_secs * 1000.0).round() as u32), (plan.mode, plan.fade_ms), "{plan:?}");
                assert!(plan.mode == TransitionMode::HardCut || plan.fade_ms >= CROSSFADE_LEAST_MS, "{plan:?}");
            }
        }
    }

    /// The blend is armed a moment early on the very frame it is due (the speakers
    /// start it there); found due already, it begins at once, as late as it is. A glide
    /// begun on time is whole; late, each song plays at its own speed.
    #[test]
    fn a_blend_is_armed_on_its_frame() {
        let plan = seam_plan(6_000, TransitionMode::Fade, 200_000, 180_000, NO_BARS, None).unwrap();
        let spec = armed(&plan, plan.due_ms - CROSSFADE_ARM_MS).unwrap();
        assert_eq!((spec.at_ms, spec.fade_secs, spec.mode), (Some(194_000), 6.0, TransitionMode::Fade));
        let late = armed(&plan, plan.due_ms + 500).unwrap();
        assert_eq!((late.at_ms, late.fade_secs), (None, 5.5));
        let cut = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::HardCut, 0, 15_000, 3_000))).unwrap();
        assert_eq!(armed(&cut, 184_900).unwrap().at_ms, Some(185_000), "a cut on its frame too");
        let glide = SeamPlan { mode: TransitionMode::BassSwap, fade_ms: 7_680, due_ms: 182_000, end_ms: 189_870, in_ms: 1_000, trims: true, tempo_glide: Some(0.953) };
        let on_time = armed(&glide, 181_850).unwrap();
        assert_eq!((on_time.tempo_glide, on_time.fade_secs, on_time.at_ms), (Some(0.953), 7.68, Some(182_000)), "a glide begun on time, whole");
        let late = armed(&glide, 182_400).unwrap();
        assert_eq!((late.tempo_glide, late.at_ms), (None, None), "late: no glide");
    }

    /// Auto (DJ): the list's own way (or Settings' with no seam) hands over by it; a seam
    /// made by hand always wins; not read yet (or a song not here), a smooth fade as
    /// long as the list's own way's length (6 s with none), or Settings' crossfade.
    #[test]
    fn auto_dj_resolves_and_falls_back_to_a_fade() {
        let auto = edge(TransitionMode::Auto, 6, 0, 0);
        assert!(auto_between(Some(&auto), 0) && auto_between(Some(&auto), 5_000));
        assert!(!auto_between(Some(&edge(TransitionMode::BassSwap, 6, 0, 0)), 5_000), "a seam made by hand is played as made");
        // The list's own way Auto, Mix on with Settings' crossfade off: a seam of Auto.
        let mix = tr::PlaylistMix { enabled: true, default_mode: Some(TransitionMode::Auto), ..Default::default() };
        let seam = mix.resolve("a", "b", None).unwrap();
        assert_eq!((seam.mode, seam.fade_secs), (TransitionMode::Auto, tr::DEFAULT_FADE_SECS));
        // A seam made by hand wins over it.
        let mine = tr::PlaylistMix { edges: vec![edge(TransitionMode::Overlap, 5, 0, 0)], ..mix.clone() };
        assert_eq!(mine.resolve("a", "b", None).unwrap().mode, TransitionMode::Overlap);
        assert_eq!(mine.resolve("b", "a", None).unwrap().mode, TransitionMode::Auto);
        // Not read: no pick, and the seam's plan is a smooth fade of its length.
        assert!(auto_pick("spotify:track:never-read-a", "spotify:track:never-read-b").is_none());
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&seam)).unwrap();
        assert_eq!((plan.mode, plan.fade_ms, plan.due_ms, plan.tempo_glide), (TransitionMode::Fade, 6_000, 194_000, None));
        // Settings' Auto with no seam: its crossfade's length, as a fade.
        let plan = seam_plan(4_000, TransitionMode::Auto, 200_000, 180_000, NO_BARS, None).unwrap();
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::Fade, 4_000));
        // Barred as ever (a music video, an album straight through, Spotify's stream).
        for bars in [CrossfadeBars { video: true, ..NO_BARS }, CrossfadeBars { album: true, ..NO_BARS }, CrossfadeBars { spotify: true, ..NO_BARS }] {
            assert_eq!(seam_plan(4_000, TransitionMode::Auto, 200_000, 180_000, bars, Some(&seam)), None);
        }
        // Read: Auto's own pick, to the ms.
        let read = |bpm: f32| crate::analyze::TrackAnalysis {
            schema: crate::analyze::SCHEMA_VERSION,
            length_ms: 200_000,
            body_rms: 0.2,
            trim_in_ms: 0,
            trim_out_ms: 0,
            bpm: Some(bpm),
            bpm_conf: 0.9,
            intro_beat_ms: Some(500),
            outro_beat_ms: Some(196_000),
            intro_drop_ms: None,
            bar_conf: 0.5,
            outro_bass: 0.6,
            intro_bass: 0.6,
            outro_energy: 0.8,
            intro_energy: 0.8,
            intro_cold_open: false,
            outro_abrupt: false,
            camelot: None,
            key_conf: 0.0,
        };
        let d = crate::analyze::auto_plan(&read(122.0), &read(128.0));
        let plan = crate::analyze::to_seam_plan(&d, 200_000, 200_000).unwrap();
        assert_eq!(plan.mode, TransitionMode::BassSwap);
        assert!(plan.tempo_glide.is_some() && plan.end_ms == 196_000 && plan.in_ms == 500, "{plan:?}");
        assert_eq!(armed(&plan, plan.due_ms - 100).unwrap().tempo_glide, plan.tempo_glide);
    }

    #[test]
    fn a_seam_hands_over_with_the_crossfade_off() {
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 0, NO_BARS, Some(&edge(TransitionMode::Rise, 8, 0, 0))).unwrap();
        assert_eq!((plan.mode, plan.fade_ms, plan.due_ms), (TransitionMode::Rise, 8_000, 192_000));
        // A fade of no length, nothing trimmed: the songs simply follow on.
        assert_eq!(seam_plan(0, TransitionMode::Fade, 200_000, 0, NO_BARS, Some(&edge(TransitionMode::Fade, 0, 0, 0))), None);
    }

    #[test]
    fn a_hard_cut_with_trims_cuts_where_the_song_is_left() {
        let plan = seam_plan(4_000, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::HardCut, 6, 15_000, 3_000))).unwrap();
        assert_eq!(plan, SeamPlan { mode: TransitionMode::HardCut, fade_ms: 0, due_ms: 185_000, end_ms: 185_000, in_ms: 3_000, trims: true, tempo_glide: None });
        let cut = plan.late(185_000).unwrap();
        assert_eq!((cut.mode, cut.fade_secs), (TransitionMode::HardCut, 0.0));
        // A fade trimmed to nothing is a cut too.
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::Fade, 0, 5_000, 0))).unwrap();
        assert_eq!((plan.mode, plan.due_ms), (TransitionMode::HardCut, 195_000));
    }

    #[test]
    fn a_seams_trims_and_blend_are_kept_to_the_songs() {
        // Trims kept to half of either song; the blend to a third of what is left.
        let plan = seam_plan(0, TransitionMode::Fade, 40_000, 30_000, NO_BARS, Some(&edge(TransitionMode::Overlap, 12, 30_000, 30_000))).unwrap();
        assert_eq!((plan.end_ms, plan.in_ms), (20_000, 15_000));
        assert_eq!(plan.fade_ms, 5_000);
        assert_eq!(plan.due_ms, 15_000);
        // A song under 15 s never hands over by a seam.
        assert_eq!(seam_plan(0, TransitionMode::Fade, 14_000, 30_000, NO_BARS, Some(&edge(TransitionMode::Fade, 3, 0, 0))), None);
    }

    #[test]
    fn anything_that_bars_a_blend_bars_a_seam() {
        let seam = edge(TransitionMode::Fade, 6, 5_000, 5_000);
        for bars in [CrossfadeBars { party: true, ..NO_BARS }, CrossfadeBars { video: true, ..NO_BARS }, CrossfadeBars { spotify: true, ..NO_BARS }, CrossfadeBars { album: true, ..NO_BARS }] {
            assert_eq!(seam_plan(6_000, TransitionMode::Fade, 200_000, 180_000, bars, Some(&seam)), None);
        }
    }

    #[test]
    fn a_seam_found_late_blends_what_is_left() {
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::Fade, 6, 10_000, 0))).unwrap();
        assert_eq!(plan.late(184_000).unwrap().fade_secs, 6.0);
        assert_eq!(plan.late(187_000).unwrap().fade_secs, 3.0);
        // Too little left to blend: the song left early is cut.
        assert_eq!(plan.late(189_500).unwrap().mode, TransitionMode::HardCut);
        // Nothing trimmed and too little left: no hand-over at all.
        let plain = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, Some(&edge(TransitionMode::Fade, 6, 0, 0))).unwrap();
        assert_eq!(plain.late(199_500), None);
    }

    /// Settings' crossfade blends by its style wherever no playlist's Mix says otherwise:
    /// any queue, a list with Mix off, Repeat one; a Mix's own way and seams come first;
    /// a hard cut asked of it is a fade, and what bars a blend still bars it.
    #[test]
    fn the_crossfade_style_blends_where_no_mix_says_otherwise() {
        use crate::output::TransitionSpec;
        crate::store::test_profile();
        for mode in CROSSFADE_MODES {
            let plan = seam_plan(5_000, mode, 200_000, 180_000, NO_BARS, None).unwrap();
            assert_eq!((plan.mode, plan.fade_ms, plan.due_ms, plan.in_ms, plan.trims), (mode.heard(), 5_000, 195_000, 0, false), "{mode:?}");
            assert_eq!(plan.late(195_000), Some(TransitionSpec::of(mode, 5_000)));
            // Repeat one: the song into itself, by the same style.
            let again = seam_plan(5_000, mode, 200_000, 200_000, NO_BARS, None).unwrap();
            assert_eq!((again.mode, again.fade_ms), (mode.heard(), 5_000), "{mode:?} on Repeat one");
            // Off is off whatever the style.
            assert_eq!(seam_plan(0, mode, 200_000, 180_000, NO_BARS, None), None);
        }
        assert_eq!(seam_plan(5_000, TransitionMode::HardCut, 200_000, 180_000, NO_BARS, None).unwrap().mode, TransitionMode::Fade);
        assert_eq!(crossfade_mode_of(TransitionMode::HardCut), TransitionMode::Fade);
        assert_eq!(crossfade_mode_of(TransitionMode::Rise), TransitionMode::Rise);
        for bars in [CrossfadeBars { video: true, ..NO_BARS }, CrossfadeBars { album: true, ..NO_BARS }, CrossfadeBars { not_here: true, ..NO_BARS }, CrossfadeBars { spotify: true, ..NO_BARS }, CrossfadeBars { party: true, ..NO_BARS }] {
            assert_eq!(seam_plan(6_000, TransitionMode::BassSwap, 200_000, 180_000, bars, None), None);
        }
        // A list with Mix on: its seam, then its own way, come before the style.
        let list = "mix-tests-global-style";
        tr::set_enabled(list, true);
        tr::set_edge(list, TransitionEdge { from_uri: "g1".into(), to_uri: "g2".into(), from_slot: None, mode: TransitionMode::Overlap, fade_secs: 4, out_trim_ms: 0, in_offset_ms: 0 });
        tr::set_default(list, Some(TransitionMode::Rise), Some(8));
        let (a, b, c) = (from_list("g1", list), from_list("g2", list), from_list("g3", list));
        let seam = seam_between(&a, &b, Some(0), false, Repeat::Off, false, NOT_SMART);
        let plan = seam_plan(6_000, TransitionMode::BassSwap, 200_000, 180_000, NO_BARS, seam.as_ref()).unwrap();
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::Overlap, 4_000));
        let own = seam_between(&b, &c, Some(1), false, Repeat::Off, false, NOT_SMART);
        let plan = seam_plan(6_000, TransitionMode::BassSwap, 200_000, 180_000, NO_BARS, own.as_ref()).unwrap();
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::Rise, 8_000));
        // On Repeat one, or with Mix off, the style again.
        assert!(seam_between(&a, &b, Some(0), false, Repeat::Track, false, NOT_SMART).is_none());
        tr::set_enabled(list, false);
        let seam = seam_between(&a, &b, Some(0), false, Repeat::Off, false, NOT_SMART);
        assert!(seam.is_none());
        assert_eq!(seam_plan(6_000, TransitionMode::BassSwap, 200_000, 180_000, NO_BARS, seam.as_ref()).unwrap().mode, TransitionMode::BassSwap);
        tr::clear(list);
    }

    #[test]
    fn only_a_list_played_straight_through_has_seams() {
        crate::store::test_profile();
        let list = "mix-tests-straight";
        tr::set_enabled(list, true);
        tr::set_edge(list, TransitionEdge { from_uri: "s1".into(), to_uri: "s2".into(), from_slot: None, mode: TransitionMode::Overlap, fade_secs: 4, out_trim_ms: 0, in_offset_ms: 0 });
        let (a, b) = (from_list("s1", list), from_list("s2", list));
        assert_eq!(seam_between(&a, &b, Some(0), false, Repeat::Off, false, NOT_SMART).map(|e| e.mode), Some(TransitionMode::Overlap));
        assert_eq!(seam_between(&a, &b, Some(0), false, Repeat::All, false, NOT_SMART).map(|e| e.mode), Some(TransitionMode::Overlap));
        assert!(seam_between(&a, &b, Some(0), true, Repeat::Off, false, NOT_SMART).is_none(), "shuffled");
        assert!(seam_between(&a, &b, Some(0), false, Repeat::Track, false, NOT_SMART).is_none(), "on Repeat one");
        assert!(seam_between(&a, &b, Some(0), false, Repeat::Off, true, NOT_SMART).is_none(), "in a party");
        // Not from the same list, or not from a list at all.
        assert!(seam_between(&a, &from_list("s2", "another"), Some(0), false, Repeat::Off, false, NOT_SMART).is_none());
        assert!(seam_between(&a, &Track { uri: "s2".into(), ..Default::default() }, Some(0), false, Repeat::Off, false, NOT_SMART).is_none());
        // Mix off: nothing, though the seam is kept.
        tr::set_enabled(list, false);
        assert!(seam_between(&a, &b, Some(0), false, Repeat::Off, false, NOT_SMART).is_none());
        assert!(tr::mix(list).edge("s1", "s2", None).is_some());
        tr::clear(list);
    }

    #[test]
    fn a_songs_place_is_counted_within_its_lists_run() {
        let queue = [from_list("x", "other"), from_list("a", "l"), from_list("b", "l"), from_list("a", "l"), Track { uri: "y".into(), ..Default::default() }, from_list("c", "l")];
        assert_eq!(list_slot(&queue, 0), Some(0));
        assert_eq!(list_slot(&queue, 1), Some(0));
        assert_eq!(list_slot(&queue, 3), Some(2));
        assert_eq!(list_slot(&queue, 4), None);
        assert_eq!(list_slot(&queue, 5), Some(0));
        assert_eq!(list_slot(&queue, 9), None);
    }

    #[test]
    fn a_preview_leads_in_then_hands_over() {
        let plan = preview_plan(&edge(TransitionMode::BassSwap, 6, 10_000, 20_000), 200_000, 180_000).unwrap();
        assert_eq!((plan.a_from_ms, plan.lead_ms, plan.in_ms), (184_000 - PREVIEW_LEAD_MS, PREVIEW_LEAD_MS, 20_000));
        assert_eq!((plan.spec.mode, plan.spec.fade_secs), (TransitionMode::BassSwap, 6.0));
        // Near a song's start, the lead is what there is.
        let plan = preview_plan(&edge(TransitionMode::HardCut, 0, 0, 0), 16_000, 0).unwrap();
        assert_eq!((plan.a_from_ms, plan.lead_ms), (12_000, 4_000));
        // A seam that wouldn't hand over is heard as a cut at the end.
        let plan = preview_plan(&edge(TransitionMode::Fade, 0, 0, 0), 200_000, 0).unwrap();
        assert_eq!((plan.spec.mode, plan.lead_ms, plan.a_from_ms), (TransitionMode::HardCut, PREVIEW_LEAD_MS, 196_000));
        assert!(preview_plan(&edge(TransitionMode::Fade, 6, 0, 0), 0, 0).is_none());
    }

    /// (The seam tried out is said in one place for all: one test of it at a time.)
    static ONE_PREVIEW: Mutex<()> = Mutex::new(());

    fn previewing(engine: &mut Engine, key: &str) {
        let plan = preview_plan(&edge(TransitionMode::Fade, 2, 0, 0), 200_000, 180_000).unwrap();
        engine.previews += 1;
        engine.preview = Some(PreviewRun { number: engine.previews, key: key.into(), plan, a: youtube::Playback::idle_for_tests(), b: youtube::Playback::idle_for_tests(), ready: (true, true), stage: PreviewStage::PlayingA, step: 1, waits: 0 });
        set_preview(PreviewStage::PlayingA, key, None);
    }

    #[test]
    fn playing_stops_a_preview_and_leaves_the_queue_as_it_was() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let _one = ONE_PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
        let (mut engine, _tx, _lanes, state) = tests::test_engine();
        let before = { let s = state.locked(); (s.queue.iter().map(|t| t.uri.clone()).collect::<Vec<_>>(), s.index, s.heard_ms) };
        previewing(&mut engine, "mix-tests-play");
        rt.block_on(engine.command(Cmd::Play));
        assert!(engine.preview.is_none());
        assert_eq!(preview_state().stage, PreviewStage::Idle);
        let after = { let s = state.locked(); (s.queue.iter().map(|t| t.uri.clone()).collect::<Vec<_>>(), s.index, s.heard_ms) };
        assert_eq!(before, after);
        // Stopped as asked, or by a seek.
        previewing(&mut engine, "mix-tests-stop");
        rt.block_on(engine.command(Cmd::PreviewStop));
        assert!(engine.preview.is_none());
        previewing(&mut engine, "mix-tests-seek");
        rt.block_on(engine.command(Cmd::Seek(0, 1_000)));
        assert!(engine.preview.is_none());
    }

    #[test]
    fn a_preview_moves_through_its_stages_and_ends() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let _one = ONE_PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
        let (mut engine, _tx, _lanes, _state) = tests::test_engine();
        previewing(&mut engine, "mix-tests-stages");
        let number = engine.previews;
        // A step from before is passed over.
        engine.preview_step(number, 0);
        assert_eq!(engine.preview.as_ref().map(|r| r.stage), Some(PreviewStage::PlayingA));
        let step = |engine: &mut Engine| {
            let at = engine.preview.as_ref().unwrap().step;
            engine.preview_step(number, at);
        };
        step(&mut engine);
        assert_eq!(engine.preview.as_ref().map(|r| r.stage), Some(PreviewStage::Transitioning));
        step(&mut engine);
        assert_eq!(engine.preview.as_ref().map(|r| r.stage), Some(PreviewStage::PlayingB));
        step(&mut engine);
        assert!(engine.preview.is_none());
        // The next not ready: it waits for it, then gives up.
        previewing(&mut engine, "mix-tests-wait");
        let number = engine.previews;
        engine.preview.as_mut().unwrap().ready.1 = false;
        for _ in 0..=50 {
            let at = engine.preview.as_ref().unwrap().step;
            engine.preview_step(number, at);
        }
        assert!(engine.preview.is_none());
        assert!(preview_state().note.is_some());
    }

    /// A player let go of (signed out, or another account) mid-preview: the seam tried
    /// out is no longer said to be playing.
    #[test]
    fn a_player_let_go_of_leaves_no_preview_playing() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let _one = ONE_PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
        let (mut engine, _tx, _lanes, _state) = tests::test_engine();
        previewing(&mut engine, "mix-tests-drop");
        assert_eq!(preview_state().stage, PreviewStage::PlayingA);
        drop(engine);
        let after = preview_state();
        assert_eq!((after.stage, after.key.as_str(), after.note), (PreviewStage::Idle, "mix-tests-drop", None));
    }

    /// A blend with the room waits till it is near, gets the next song ready a moment
    /// ahead, and begins when due (a moment late still, once ready); later, never.
    #[test]
    fn a_blend_with_the_room_waits_gets_ready_and_begins_on_time() {
        use PartyMixStep::*;
        let at = 1_000_000_000_000i64;
        assert_eq!(party_mix_step(at - 10_000, at, false), Wait(10_000 - CROSSFADE_PRIME_MS as i64));
        assert_eq!(party_mix_step(at - 1_000, at, false), Prime);
        assert_eq!(party_mix_step(at - 1, at, true), Prime);
        assert_eq!(party_mix_step(at, at, true), Begin);
        assert_eq!(party_mix_step(at + 300, at, false), Wait(100));
        assert_eq!(party_mix_step(at + crate::along::MIX_GRACE_MS, at, true), Begin);
        assert_eq!(party_mix_step(at + crate::along::MIX_GRACE_MS + 1, at, true), Late);
        assert_eq!(party_mix_step(at + 60_000, at, false), Late);
    }

    fn party_go(from: &str, to: &str, local_at: i64) -> crate::along::PartyMixGo {
        let song = |uri: &str| Track { uri: uri.into(), name: uri.into(), duration_ms: 200_000, ..Default::default() };
        let cue = crate::along::PartyMixCue { from_uri: from.into(), to_uri: to.into(), at_ms: local_at, mode: crate::transitions::TransitionMode::Overlap, fade_ms: 6_000, in_ms: 12_000, out_ms: 0, glide: None };
        crate::along::PartyMixGo { cue, from: song(from), to: song(to), local_at }
    }

    /// A listener that can't make the room's blend lets it go, at once and quietly:
    /// nothing playing here from audio of its own (Spotify's own stream), or in too
    /// late. (Another song than the room's, or paused, only while that lasts: see
    /// `a_blend_with_the_room_waits_for_its_song_to_play_here`.) The room's word that there is no blend now lets go of one not begun, and of the next
    /// song got ready for it; never of one begun, which plays on.
    #[test]
    fn a_listener_that_cant_blend_with_the_room_lets_it_go() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        let (from, to) = ("youtube:partyAAAAAA", "youtube:partyBBBBBB");
        let soon = || crate::along::now_ms() + 5_000;
        let armed = |engine: &mut Engine, go: crate::along::PartyMixGo| {
            engine.party_arm = Some(go);
            engine.party_gen += 1;
            engine.party_step(engine.party_gen);
        };
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = vec![Track { uri: from.into(), ..Default::default() }];
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        // Nothing playing here from audio of its own.
        armed(&mut engine, party_go(from, to, soon()));
        assert!(engine.party_arm.is_none(), "kept with nothing to blend from");
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        // Another song than the room's, or paused here, and past its moment.
        armed(&mut engine, party_go("youtube:partyCCCCCC", to, crate::along::now_ms() - 2_000));
        assert!(engine.party_arm.is_none(), "kept from another song, past its moment");
        state.locked().playing = false;
        armed(&mut engine, party_go(from, to, crate::along::now_ms() - 2_000));
        assert!(engine.party_arm.is_none(), "kept while paused, past its moment");
        state.locked().playing = true;
        // In too late.
        armed(&mut engine, party_go(from, to, crate::along::now_ms() - 2_000));
        assert!(engine.party_arm.is_none(), "kept past its moment");
        // In time, a while ahead: kept, nothing got ready yet.
        armed(&mut engine, party_go(from, to, crate::along::now_ms() + 30_000));
        assert!(engine.party_arm.is_some() && engine.crossfade_staged.is_none());
        // The room said none now: let go of, with the song got ready for it.
        engine.crossfade_staged = Some(CrossfadeStaged { number: 3, playback: youtube::Playback::idle_for_tests(), uri: to.into(), key: "k".into(), at: 12_000, ready: false });
        rt.block_on(engine.command(Cmd::PartyMix(None)));
        assert!(engine.party_arm.is_none() && engine.crossfade_staged.is_none());
        // A look from before is let go.
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms() - 2_000));
        let look = engine.party_gen;
        engine.party_gen += 1;
        engine.party_step(look);
        assert!(engine.party_arm.is_some(), "an older look was carried out");
        // A jump here lets go of it too.
        let n = engine.loads.load(Ordering::SeqCst);
        rt.block_on(engine.command(Cmd::Seek(n, 1_000)));
        assert!(engine.party_arm.is_none());
    }

    /// The room's word of its blend reaches the player before the room's song plays here:
    /// on coming in (the song not asked for yet, then on its way), and when the room
    /// paused and plays on (the player is told to play on after it is told of the
    /// blend). Nothing tells it of the same blend again, so it isn't let go of there: it
    /// stays armed, with the next song got ready for it, nothing begun, and is gone on
    /// with once the song plays here; let go of only when its moment passes first.
    #[test]
    fn a_blend_with_the_room_waits_for_its_song_to_play_here() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        let (from, to) = ("youtube:partyGGGGGG", "youtube:partyHHHHHH");
        let staged = || Some(CrossfadeStaged { number: 3, playback: youtube::Playback::idle_for_tests(), uri: to.into(), key: "k".into(), at: 12_000, ready: true });
        let kept = |engine: &Engine| engine.party_arm.is_some() && engine.crossfade_staged.is_some() && engine.crossfade_go.is_none() && engine.fading_yt.is_none();
        let (mut engine, _tx, mut lanes, state) = super::tests::test_engine();
        let looks = |lanes: &mut Lanes| std::iter::from_fn(|| lanes.try_recv().ok()).filter(|c| matches!(c, Cmd::PartyMixStep(_))).count();
        // Just come in: nothing plays here yet. Told of the room's blend, 5 s off.
        engine.crossfade_staged = staged();
        rt.block_on(engine.command(Cmd::PartyMix(Some(Box::new(party_go(from, to, crate::along::now_ms() + 5_000))))));
        assert!(kept(&engine), "let go of with nothing playing here yet");
        // The room's song is asked for, and on its way.
        {
            let mut s = state.locked();
            s.queue = vec![Track { uri: from.into(), ..Default::default() }];
            s.index = Some(0);
            (s.playing, s.loading) = (false, true);
        }
        engine.party_step(engine.party_gen);
        assert!(kept(&engine), "let go of with the room's song on its way");
        // Here, and paused (the room paused; it plays on, which the player is told next).
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        state.locked().loading = false;
        engine.party_step(engine.party_gen);
        assert!(kept(&engine), "let go of while paused");
        // Each of those is looked at again, in a moment.
        rt.block_on(async { tokio::time::sleep(std::time::Duration::from_millis(PARTY_HERE_MS as u64 + 150)).await });
        assert_eq!(looks(&mut lanes), 3, "not looked at again");
        // Played on: gone on with as any (too soon to begin: kept, to be looked at when due).
        state.locked().playing = true;
        engine.party_step(engine.party_gen);
        assert!(kept(&engine));
        // Still paused when its moment has passed: let go of, with the song got ready.
        state.locked().playing = false;
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms() - 2_000));
        engine.party_step(engine.party_gen);
        assert!(engine.party_arm.is_none() && engine.crossfade_staged.is_none(), "kept past its moment");
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(None));
    }

    /// Listening along, the song here is put where the room's is (a jump: on coming in,
    /// or drifted too far), with a blend of the room's armed: the blend stays armed, with
    /// the song got ready for it, and is looked at again; nothing would tell the player
    /// of it a second time. One already past its moment is let go of there, as ever; and
    /// not listening along, a jump lets go of everything, as ever.
    #[test]
    fn carry_out_seek_does_not_drop_armed_party_mix() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (from, to) = ("youtube:partyEEEEEE", "youtube:partyFFFFFF");
        let playing = || {
            let (mut engine, tx, lanes, state) = super::tests::test_engine();
            {
                let mut s = state.locked();
                s.queue = vec![Track { uri: from.into(), ..Default::default() }];
                s.index = Some(0);
                (s.playing, s.loading) = (true, false);
            }
            engine.yt = Some((1, youtube::Playback::idle_for_tests()));
            (engine, tx, lanes, state)
        };
        let staged = || Some(CrossfadeStaged { number: 3, playback: youtube::Playback::idle_for_tests(), uri: to.into(), key: "k".into(), at: 12_000, ready: true });
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        // The room's blend 20 s off, the next song got ready; the song is placed.
        let (mut engine, _tx, _lanes, _state) = playing();
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms() + 20_000));
        engine.crossfade_staged = staged();
        let (n, look) = (engine.loads.load(Ordering::SeqCst), engine.party_gen);
        rt.block_on(engine.command(Cmd::Seek(n, 150_000)));
        assert!(engine.party_arm.is_some(), "placed with the room, its blend was let go of");
        assert!(engine.crossfade_staged.as_ref().is_some_and(|st| st.uri == to), "the next song got ready for it was let go of");
        assert!(engine.party_gen > look, "the look from before the jump still counts");
        assert_eq!(engine.jumped_to, Some(150_000));
        // Past its moment: let go of at the look after the jump.
        let (mut engine, _tx, _lanes, _state) = playing();
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms() - 2_000));
        engine.crossfade_staged = staged();
        rt.block_on(engine.command(Cmd::Seek(n, 150_000)));
        assert!(engine.party_arm.is_none() && engine.crossfade_staged.is_none());
        // Not listening along (the room left since): everything is let go of.
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
        let (mut engine, _tx, _lanes, _state) = playing();
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms() + 20_000));
        engine.crossfade_staged = staged();
        rt.block_on(engine.command(Cmd::Seek(n, 150_000)));
        assert!(engine.party_arm.is_none() && engine.crossfade_staged.is_none());
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(None));
    }

    /// The room's next song couldn't be got ready here (a damaged file): the blend with
    /// the room is let go of, not tried again at every look until its moment is past
    /// (a decoder begun each 100 ms). The room's word of the song plays it, as any.
    #[test]
    fn party_step_does_not_restage_failed_next_song() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        // (The room's song again, Repeat one: got ready from the audio playing, here
        // whatever it is.)
        let song = "youtube:partyDDDDDD";
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = vec![Track { uri: song.into(), ..Default::default() }];
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        let go = party_go(song, song, crate::along::now_ms() + 300);
        let key = youtube::key_of(&engine.source_now(&go.to).expect("a source"));
        // Got ready once, it failed (as `youtube_event` keeps it).
        engine.crossfade_staged = Some(CrossfadeStaged { number: 7, playback: youtube::Playback::idle_for_tests(), uri: song.into(), key: key.clone(), at: go.cue.in_ms, ready: false });
        engine.party_arm = Some(go.clone());
        engine.youtube_event(7, youtube::Event::Failed("the sound couldn't be read".into()));
        assert!(engine.crossfade_staged.is_none() && engine.stage_failed(song, &key, go.cue.in_ms));
        // The next look: let go of, nothing begun.
        let count = engine.yt_count;
        engine.party_gen += 1;
        engine.party_step(engine.party_gen);
        assert_eq!(engine.yt_count, count, "a decoder begun again for a song that couldn't be read");
        assert!(engine.party_arm.is_none() && engine.crossfade_staged.is_none());
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(None));
    }

    /// The blend with the room, begun: the room's next song is the one playing here now
    /// (got ready, coming in by the load the blend asked for), the one before fading out
    /// under it; and the room told of it, which says that song plays a moment later. The
    /// room's word that there is no blend now (as the next song is the room's) leaves it
    /// playing on.
    #[test]
    fn a_blend_with_the_room_begun_plays_the_rooms_next_song() {
        let _mix = crate::along::MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (from, to) = ("youtube:partyDDDDDD", "youtube:partyEEEEEE");
        let (mut engine, _tx, mut lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = vec![Track { uri: from.into(), ..Default::default() }];
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: to.into(), key: "k".into(), at: 12_000, ready: true });
        let go = party_go(from, to, crate::along::now_ms());
        let spec = crate::output::TransitionSpec::of(go.cue.mode, go.cue.fade_ms);
        engine.party_begin(go.clone(), spec);
        let n = engine.loads.load(Ordering::SeqCst);
        assert_eq!(state.locked().current().map(|t| t.uri.clone()).as_deref(), Some(to));
        assert!(state.locked().loading);
        assert_eq!(engine.fading_yt.as_ref().map(|(number, _)| *number), Some(1), "the song before isn't fading out");
        assert_eq!(engine.crossfade_go, Some((n, spec)));
        assert!(engine.crossfade_staged.is_some());
        assert!(super::tests::sent_to_self(&mut lanes, |c| matches!(c, Cmd::LoadCurrent(_))).is_some(), "the blend's load wasn't asked for");
        assert!(crate::along::fired_onto(from, Some(to), go.local_at + 1_000), "the room wasn't told of it");
        rt.block_on(engine.command(Cmd::PartyMix(None)));
        assert!(engine.fading_yt.is_some() && engine.crossfade_go.is_some() && engine.crossfade_staged.is_some(), "the blend begun was let go of");
        assert!(!crate::along::fired_onto(from, Some("youtube:partyFFFFFF"), go.local_at));
    }

    /// A listener made the room's host (see `along::take_over`) never begins a blend of
    /// the room's it was told of as a listener, due or not, ready or not: it is let go
    /// of, with the next song got ready for it, and the party's queue this player took
    /// up plays on as it is. Nor is a new word of one taken up.
    #[test]
    fn a_listener_made_host_never_begins_the_rooms_blend_over_the_partys_queue() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let _mix = crate::along::MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        // (Repeat one: the song playing again, whose audio is here, so all else being
        // ready the blend would be begun.)
        let (from, to) = ("youtube:partyGGGGGG", "youtube:partyGGGGGG");
        let queue: Vec<Track> = [from, "youtube:partyIIIIII", "youtube:partyJJJJJJ"].iter().map(|u| Track { uri: (*u).into(), ..Default::default() }).collect();
        let (mut engine, _tx, mut lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = queue.clone();
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        // Armed as a listener, due now, the next song ready for it.
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        let key = youtube::key_of(&engine.source_now(&queue[0]).expect("no source for the song"));
        engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: to.into(), key, at: 12_000, ready: true });
        engine.party_arm = Some(party_go(from, to, crate::along::now_ms()));
        engine.party_gen += 1;
        // Made the room's host before its step came.
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
        engine.party_step(engine.party_gen);
        assert!(engine.party_arm.is_none(), "the room's blend was kept by its host");
        assert!(engine.crossfade_staged.is_none(), "the song got ready for it was kept");
        assert!(engine.fading_yt.is_none() && engine.crossfade_go.is_none(), "the room's blend was begun");
        let now: Vec<String> = state.locked().queue.iter().map(|t| t.uri.clone()).collect();
        assert_eq!(now, queue.iter().map(|t| t.uri.clone()).collect::<Vec<_>>(), "the party's queue was wiped");
        assert_eq!(state.locked().index, Some(0));
        assert!(super::tests::sent_to_self(&mut lanes, |c| matches!(c, Cmd::LoadCurrent(_))).is_none(), "the blend's load was asked for");
        // Told of one again (a word from the room on the way): not taken up.
        rt.block_on(engine.command(Cmd::PartyMix(Some(Box::new(party_go(from, to, crate::along::now_ms() + 30_000))))));
        assert!(engine.party_arm.is_none(), "a host took up the room's blend");
    }

    /// A host's pause lets go of the blend the room was told of (its moment would pass
    /// while nothing plays, and played on it is planned again from where the song is),
    /// and of the look-ahead for it; a blend begun, and the next song got ready, are
    /// kept, to be played on with the song.
    #[test]
    fn a_hosts_pause_tells_the_room_of_no_blend_and_keeps_one_begun() {
        let _mix = crate::along::MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
        let song = |uri: &str| Track { uri: uri.into(), name: uri.into(), duration_ms: 200_000, ..Default::default() };
        let (from, to) = (song("youtube:partyKKKKKK"), song("youtube:partyLLLLLL"));
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = vec![from.clone(), to.clone()];
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        engine.fading_yt = Some((4, youtube::Playback::idle_for_tests()));
        engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: to.uri.clone(), key: "k".into(), at: 12_000, ready: true });
        crate::along::plan_mix(&from, &to, 40_000, crate::transitions::TransitionMode::Overlap, 6_000, 12_000);
        engine.mix_planned = true;
        assert!(crate::along::mix_planned().is_some());
        let look = engine.xf_gen;
        rt.block_on(engine.command(Cmd::Pause));
        assert!(crate::along::mix_planned().is_none(), "the room is still told of the blend planned before the pause");
        assert!(!engine.mix_planned);
        assert!(engine.xf_gen > look, "the look-ahead from before the pause goes on");
        assert!(engine.fading_yt.is_some() && engine.crossfade_staged.is_some(), "a blend begun was let go of by a pause");
        // Played on: nothing of before is said until it is planned again.
        rt.block_on(engine.command(Cmd::Play));
        assert!(crate::along::mix_planned().is_none(), "the blend from before the pause came back");
    }

    /// The crossfade's style changed in Settings while a blend is armed: the player is
    /// told (only when it changed), and the blend is planned again from here, the room
    /// no longer told of the one planned by the style before.
    #[test]
    fn a_crossfade_style_changed_plans_the_armed_blend_again() {
        use crate::transitions::TransitionMode;
        let _mix = crate::along::MIX_HELD.lock().unwrap_or_else(|e| e.into_inner());
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (tx, mut lanes) = lanes();
        let at = crossfade_mode_at;
        crossfade_tell(Some(&tx), at(TransitionMode::Rise), at(TransitionMode::Rise));
        assert!(lanes.try_recv().is_err(), "told when the style didn't change");
        crossfade_tell(Some(&tx), at(TransitionMode::HardCut), at(TransitionMode::Fade));
        assert!(lanes.try_recv().is_err(), "a hard cut asked of it is a fade: no change");
        crossfade_tell(Some(&tx), at(TransitionMode::Fade), at(TransitionMode::BassSwap));
        assert!(super::tests::sent_to_self(&mut lanes, |c| matches!(c, Cmd::CrossfadeChanged)).is_some());
        assert_eq!(CROSSFADE_MODES.map(|m| at(m) as usize), [0, 1, 2, 3, 4]);
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
        let song = |uri: &str| Track { uri: uri.into(), name: uri.into(), duration_ms: 200_000, ..Default::default() };
        let (from, to) = (song("youtube:styleMMMMMM"), song("youtube:styleNNNNNN"));
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        {
            let mut s = state.locked();
            s.queue = vec![from.clone(), to.clone()];
            s.index = Some(0);
            (s.playing, s.loading) = (true, false);
        }
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        crate::along::plan_mix(&from, &to, 40_000, TransitionMode::Fade, 6_000, 0);
        engine.mix_planned = true;
        let look = engine.xf_gen;
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        assert!(engine.xf_gen > look, "the armed blend's look-ahead wasn't begun again");
        assert!(crate::along::mix_planned().is_none(), "the room is still told of the blend by the style before");
        assert!(!engine.mix_planned);
    }

    const NOT_SMART: (bool, bool) = (false, false);

    fn liked(uri: &str) -> Track {
        Track { uri: uri.into(), from: Some(Arc::new(crate::jump::Source { kind: crate::Kind::Liked, card: Default::default() })), ..Default::default() }
    }

    /// #656: Liked Songs shuffled, Mix on with Bass Swap 6 s between songs, blends every
    /// song into the next by it. A seam made by hand is for its two songs played one
    /// after the other: straight through it is played, shuffled the list's own way is.
    /// Smart shuffle's suggestions mixed in hand over by the list's way too.
    #[test]
    fn a_list_shuffled_blends_by_its_own_way() {
        crate::store::test_profile();
        let list = "liked";
        tr::set_enabled(list, true);
        tr::set_default(list, Some(TransitionMode::BassSwap), Some(6));
        let (a, b) = (liked("lk1"), liked("lk2"));
        let seam = seam_between(&a, &b, Some(3), true, Repeat::Off, false, NOT_SMART);
        assert_eq!(seam.as_ref().map(|e| (e.mode, e.fade_secs)), Some((TransitionMode::BassSwap, 6)));
        let plan = seam_plan(0, TransitionMode::Fade, 200_000, 180_000, NO_BARS, seam.as_ref()).unwrap();
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::BassSwap, 6_000));
        assert!(seam_between(&a, &b, Some(3), true, Repeat::All, false, NOT_SMART).is_some());
        // A seam made by hand for the two: theirs straight through, the list's shuffled.
        tr::set_edge(list, TransitionEdge { from_uri: "lk1".into(), to_uri: "lk2".into(), from_slot: None, mode: TransitionMode::Overlap, fade_secs: 4, out_trim_ms: 0, in_offset_ms: 0 });
        assert_eq!(seam_between(&a, &b, Some(0), false, Repeat::Off, false, NOT_SMART).map(|e| e.mode), Some(TransitionMode::Overlap));
        assert_eq!(seam_between(&a, &b, Some(0), true, Repeat::Off, false, NOT_SMART).map(|e| e.mode), Some(TransitionMode::BassSwap));
        // Smart shuffle's suggestion, either side of a song of the list.
        let pick = Track { uri: "soundcloud:pick".into(), ..Default::default() };
        let pick2 = Track { uri: "soundcloud:pick2".into(), ..Default::default() };
        assert_eq!(seam_between(&a, &pick, Some(0), true, Repeat::Off, false, (false, true)).map(|e| e.mode), Some(TransitionMode::BassSwap));
        assert_eq!(seam_between(&pick, &b, None, true, Repeat::Off, false, (true, false)).map(|e| e.mode), Some(TransitionMode::BassSwap));
        // Not a suggestion (queued by hand), two suggestions, another list's song: none.
        assert!(seam_between(&a, &pick, Some(0), true, Repeat::Off, false, NOT_SMART).is_none());
        assert!(seam_between(&pick, &pick2, None, true, Repeat::Off, false, (true, true)).is_none());
        assert!(seam_between(&a, &from_list("x1", "another"), Some(0), true, Repeat::Off, false, (false, true)).is_none());
        // Never on Repeat one, nor listening along in a party.
        assert!(seam_between(&a, &b, Some(0), true, Repeat::Track, false, NOT_SMART).is_none());
        assert!(seam_between(&a, &b, Some(0), true, Repeat::Off, true, NOT_SMART).is_none());
        assert!(seam_between(&a, &pick, Some(0), true, Repeat::Off, true, (false, true)).is_none());
        // Mix off: Settings' crossfade.
        tr::set_enabled(list, false);
        assert!(seam_between(&a, &b, Some(0), true, Repeat::Off, false, NOT_SMART).is_none());
        tr::set_enabled(list, true);
        tr::clear(list);
        tr::set_enabled(list, false);
    }

    /// Shuffled, a list with only seams made by hand ("Use global" between songs) plays
    /// by Settings' crossfade and its style.
    #[test]
    fn a_list_shuffled_with_only_seams_plays_by_settings() {
        crate::store::test_profile();
        let list = "mix-tests-only-seams";
        tr::set_enabled(list, true);
        tr::set_edge(list, TransitionEdge { from_uri: "o1".into(), to_uri: "o2".into(), from_slot: None, mode: TransitionMode::Overlap, fade_secs: 4, out_trim_ms: 0, in_offset_ms: 0 });
        let (a, b) = (from_list("o1", list), from_list("o2", list));
        let seam = seam_between(&a, &b, Some(0), true, Repeat::Off, false, NOT_SMART);
        assert!(seam.is_none());
        let plan = seam_plan(6_000, TransitionMode::BassSwap, 200_000, 180_000, NO_BARS, seam.as_ref()).unwrap();
        assert_eq!((plan.mode, plan.fade_ms), (TransitionMode::BassSwap, 6_000));
        tr::clear(list);
        tr::set_enabled(list, false);
    }

    /// A seam tried out runs by the songs' real lengths, read from the bank, as it is
    /// played (see `State::audio_len`): the catalogue's only where none can be read.
    #[test]
    fn a_seam_tried_out_plays_at_the_same_moment_as_live() {
        let a = Track { uri: "pa".into(), duration_ms: 191_000, ..Default::default() };
        let b = Track { uri: "pb".into(), duration_ms: 180_000, ..Default::default() };
        let banked = (Some(197_000), None);
        assert_eq!(preview_lengths(&a, &b, banked), (197_000, 180_000));
        assert_eq!(preview_lengths(&a, &b, (None, None)), (191_000, 180_000));
        assert_eq!(preview_lengths(&a, &b, (Some(0), Some(0))), (191_000, 180_000));
        assert_eq!(preview_lengths(&a, &b, (None, Some(181_000))), (191_000, 181_000));
        let e = edge(TransitionMode::BassSwap, 6, 0, 0);
        let (a_ms, b_ms) = preview_lengths(&a, &b, banked);
        let tried = preview_plan(&e, a_ms, b_ms).unwrap();
        let live = seam_plan(0, TransitionMode::Fade, 197_000, 180_000, NO_BARS, Some(&e)).unwrap();
        assert_eq!(live.due_ms, 191_000);
        assert_eq!(tried.a_from_ms + tried.lead_ms, live.due_ms);
    }

    /// A guest of a listening party doesn't change their own shuffle (the party plays in
    /// its host's order): not by the button or its key, nor by Shuffle on a list, which
    /// only asks the host for it, or them whether to leave.
    #[test]
    fn a_party_guest_s_shuffle_stays_as_it_was() {
        crate::store::test_profile();
        let (tx, _rx) = lanes();
        let state = Arc::new(Mutex::new(super::tests::state(4)));
        let handle = PlayerHandle { state: state.clone(), tx, loads: Default::default(), chosen: Default::default(), volume: Default::default() };
        let songs = state.locked().queue.clone();
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        handle.cycle_shuffle();
        assert!(!state.locked().shuffle(), "the button");
        handle.play_shuffled(songs.clone());
        assert!(!state.locked().shuffle(), "Shuffle on a list");
        // (Nor is it turned off.)
        state.locked().set_shuffle(true);
        handle.cycle_shuffle();
        assert!(state.locked().shuffle() && !state.locked().smart());
        // Alone, both do as ever.
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(false)));
        handle.cycle_shuffle();
        assert!(state.locked().smart());
        handle.cycle_shuffle();
        assert!(!state.locked().shuffle());
        handle.play_shuffled(songs);
        assert!(state.locked().shuffle());
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(None));
    }

    /// Shuffle, repeat and the queue changed: the next blend is planned again at once.
    #[test]
    fn shuffle_repeat_and_the_queue_changed_plan_the_next_blend_again() {
        crate::store::test_profile();
        let (tx, mut rx) = lanes();
        let state = Arc::new(Mutex::new(super::tests::state(4)));
        let handle = PlayerHandle { state: state.clone(), tx, loads: Default::default(), chosen: Default::default(), volume: Default::default() };
        let replanned = |rx: &mut Lanes| std::iter::from_fn(|| rx.try_recv().ok()).filter(|c| matches!(c, Cmd::MixChanged)).count();
        handle.cycle_shuffle();
        assert!(state.locked().shuffle());
        assert_eq!(replanned(&mut rx), 1, "shuffle");
        handle.set_repeat(Repeat::All);
        assert_eq!(replanned(&mut rx), 1, "repeat");
        handle.move_upcoming(0, 1);
        assert_eq!(replanned(&mut rx), 1, "a song moved");
        handle.remove_passed(1);
        assert_eq!(replanned(&mut rx), 1, "a song taken out");
        let gone = handle.clear_upcoming();
        assert_eq!(replanned(&mut rx), 1, "cleared");
        handle.put_back(gone);
        assert!(state.locked().upcoming().len() >= 1, "put back");

        // The engine plans again, and lets go of a song got ready that no longer comes next.
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        // (From a list with Mix on, so the blend stands whatever Settings' crossfade is.)
        let list = "mix-tests-replan";
        tr::set_enabled(list, true);
        state.locked().queue = ["t0", "t1", "t2"].map(|u| from_list(u, list)).to_vec();
        let look = engine.xf_gen;
        engine.crossfade_staged = Some(CrossfadeStaged { number: 3, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 0, ready: true });
        engine.crossfade_changed();
        assert!(engine.xf_gen > look, "planned again");
        assert!(engine.crossfade_staged.is_some(), "still the song next");
        state.locked().repeat = Repeat::Track;
        engine.crossfade_changed();
        assert!(engine.crossfade_staged.is_none(), "the song got ready no longer comes next");
        // (Nor is the song got ready for a blend begun let go of.)
        state.locked().repeat = Repeat::Off;
        engine.crossfade_staged = Some(CrossfadeStaged { number: 4, playback: youtube::Playback::idle_for_tests(), uri: "t2".into(), key: "k".into(), at: 0, ready: true });
        engine.crossfade_go = Some((1, crate::output::TransitionSpec::of(TransitionMode::Fade, 4_000)));
        engine.crossfade_changed();
        assert!(engine.crossfade_staged.is_some());
        tr::set_enabled(list, false);
    }

    /// A blend with the room armed, or one begun, keeps the next song got ready for
    /// it: neither Settings' crossfade (off, or on), the next song changing, nor the
    /// player's own look-ahead lets go of it. With neither, crossfade off and no Mix,
    /// it is let go of as ever.
    #[test]
    fn a_blend_armed_or_begun_keeps_the_song_got_ready_for_it() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let staged = || CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 12_000, ready: true };
        let engine_with = |secs: u8| {
            CROSSFADE_HERE.with(|c| c.set(Some(secs)));
            let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
            {
                let mut s = state.locked();
                (s.playing, s.loading) = (true, false);
            }
            engine.yt = Some((1, youtube::Playback::idle_for_tests()));
            engine.crossfade_staged = Some(staged());
            (engine, state)
        };
        for (secs, armed, begun) in [(0, true, false), (6, true, false), (0, false, true)] {
            let (mut engine, state) = engine_with(secs);
            if armed {
                engine.party_arm = Some(party_go("t0", "t1", crate::along::now_ms() + 30_000));
            }
            if begun {
                engine.crossfade_go = Some((1, crate::output::TransitionSpec::of(TransitionMode::Fade, 4_000)));
            }
            assert!(!engine.mixing() && crossfade_ms() == secs as u32 * 1000);
            let case = format!("crossfade {secs} s, armed {armed}, begun {begun}");
            engine.crossfade_changed();
            assert!(engine.crossfade_staged.is_some(), "Settings' crossfade let it go: {case}");
            engine.crossfade_check(engine.xf_gen);
            assert!(engine.crossfade_staged.is_some(), "the look-ahead let it go: {case}");
            state.locked().repeat = Repeat::Track;
            engine.crossfade_changed();
            assert!(engine.crossfade_staged.is_some(), "the next song changing let it go: {case}");
        }
        let (mut engine, _state) = engine_with(0);
        engine.crossfade_changed();
        assert!(engine.crossfade_staged.is_none(), "crossfade off, no Mix, nothing armed: kept");
        let (mut engine, _state) = engine_with(0);
        engine.crossfade_check(engine.xf_gen);
        assert!(engine.crossfade_staged.is_none());
        CROSSFADE_HERE.with(|c| c.set(None));
    }

    /// A seam's songs' lengths are read beside the player: a preview stopped, or another
    /// asked for, while they were never starts (nor pauses the song playing) once they
    /// come; the one still asked for does.
    #[test]
    fn a_preview_stopped_or_asked_again_while_its_lengths_are_read_never_starts() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let _one = ONE_PREVIEW.lock().unwrap_or_else(|e| e.into_inner());
        let (mut engine, _tx, mut lanes, state) = super::tests::test_engine();
        state.locked().playing = true;
        let ready = |key: &str| {
            let from = Track { uri: "t0".into(), duration_ms: 200_000, ..Default::default() };
            let to = Track { uri: "t1".into(), duration_ms: 180_000, ..Default::default() };
            let ask = PreviewAsk { key: key.into(), from, to, edge: edge(TransitionMode::Fade, 2, 0, 0) };
            let dir = crate::store::test_run().join("preview-ready");
            Box::new(PreviewReady { ask, a: youtube::Source::File(dir.join("a.wav")), b: youtube::Source::File(dir.join("b.wav")), read: (Some(201_000), Some(181_000)) })
        };
        let asked = |engine: &mut Engine, key: &str| {
            engine.preview_stop(None);
            engine.previews += 1;
            engine.preview_waiting = Some(key.into());
            set_preview(PreviewStage::Loading, key, None);
            engine.previews
        };
        let paused = |lanes: &mut Lanes| super::tests::sent_to_self(lanes, |c| matches!(c, Cmd::Pause)).is_some();
        // Stopped before its lengths came.
        let number = asked(&mut engine, "mix-tests-ready-stop");
        rt.block_on(engine.command(Cmd::PreviewStop));
        assert_eq!(preview_state().stage, PreviewStage::Idle, "still said to be loading");
        rt.block_on(engine.command(Cmd::PreviewReady(number, ready("mix-tests-ready-stop"))));
        assert!(engine.preview.is_none(), "a preview stopped started");
        assert_eq!(preview_state().stage, PreviewStage::Idle);
        assert!(!paused(&mut lanes), "the song playing was paused for a preview stopped");
        // Another asked for meanwhile: the older one's lengths start nothing.
        let older = asked(&mut engine, "mix-tests-ready-old");
        let newer = asked(&mut engine, "mix-tests-ready-new");
        engine.preview_ready(older, *ready("mix-tests-ready-old"));
        assert!(engine.preview.is_none(), "an older preview started");
        assert_eq!(engine.preview_waiting.as_deref(), Some("mix-tests-ready-new"));
        assert!(!paused(&mut lanes));
        // (Nor does the newer's number with another seam's lengths.)
        engine.preview_ready(newer, *ready("mix-tests-ready-old"));
        assert!(engine.preview.is_none());
        // The one still asked for starts: the song playing pauses for it.
        engine.preview_ready(newer, *ready("mix-tests-ready-new"));
        assert!(engine.preview.as_ref().is_some_and(|r| r.number == newer && r.key == "mix-tests-ready-new"));
        assert!(engine.preview_waiting.is_none());
        assert_eq!(preview_state().stage, PreviewStage::Loading);
        assert!(paused(&mut lanes));
        engine.preview_stop(None);
        assert_eq!(preview_state().stage, PreviewStage::Idle);
    }

    /// A seam that leaves the song 20 s early, and the listener jumps into those 20 s:
    /// that part plays, the song left at its own end by the seam's blend (or its cut),
    /// not cut to the next a moment after the jump. A jump to before where the seam
    /// leaves it, or none, and the seam is as made; the next song, as it starts.
    #[test]
    fn seek_past_trim_end_plays_outro_instead_of_cutting() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let len = 200_000;
        let plan = seam_plan(0, TransitionMode::Fade, len, 180_000, NO_BARS, Some(&edge(TransitionMode::Fade, 6, 20_000, 3_000))).unwrap();
        assert_eq!((plan.due_ms, plan.end_ms, plan.in_ms, plan.trims), (174_000, 180_000, 3_000, true));
        // (As it was, and still is with no jump there: found past its end, a cut.)
        assert_eq!(armed(&plan, 190_000).map(|s| s.mode), Some(TransitionMode::HardCut));
        for sought in [None, Some(0), Some(170_000), Some(176_000), Some(180_000)] {
            assert_eq!(outro(plan, sought, len), plan, "{sought:?}");
        }
        let played = outro(plan, Some(190_000), len);
        assert_eq!((played.due_ms, played.end_ms, played.in_ms, played.fade_ms, played.mode), (194_000, 200_000, 3_000, 6_000, TransitionMode::Fade));
        let spec = armed(&played, 190_000).unwrap();
        assert_eq!((spec.mode, spec.at_ms), (TransitionMode::Fade, Some(194_000)), "cut off after the jump");
        assert!((spec.fade_secs - 6.0).abs() < 1e-3);
        // (Into the last second: it plays out, and the next starts as usual.)
        assert_eq!(armed(&outro(plan, Some(199_500), len), 199_500), None);
        // A beat-locked seam: each at its own speed, over what the seam sounds.
        let locked = SeamPlan { tempo_glide: Some(0.97), ..plan };
        assert_eq!(outro(locked, Some(185_000), len).tempo_glide, None);
        // A seam that cuts: at the song's own end.
        let cut = seam_plan(0, TransitionMode::Fade, len, 180_000, NO_BARS, Some(&edge(TransitionMode::HardCut, 0, 20_000, 0))).unwrap();
        let spec = armed(&outro(cut, Some(190_000), len), 190_000).unwrap();
        assert_eq!((spec.mode, spec.at_ms), (TransitionMode::HardCut, Some(len)));
        // One that trims nothing off the song's end is no other.
        let whole = seam_plan(6_000, TransitionMode::Fade, len, 180_000, NO_BARS, None).unwrap();
        assert_eq!(outro(whole, Some(199_000), len), whole);
        // The player keeps the jump for the song playing, and for it alone.
        let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
        state.locked().playing = true;
        engine.yt = Some((1, youtube::Playback::idle_for_tests()));
        let n = engine.loads.load(Ordering::SeqCst);
        rt.block_on(engine.command(Cmd::Seek(n, 190_000)));
        assert_eq!(engine.jumped_to, Some(190_000));
        rt.block_on(engine.command(Cmd::Seek(n + 1, 5_000)));
        assert_eq!(engine.jumped_to, Some(190_000), "a jump in another load's song");
        rt.block_on(engine.command(Cmd::Seek(n, 100_000)));
        assert_eq!(engine.jumped_to, Some(100_000));
        state.locked().queue.clear();
        state.locked().index = None;
        rt.block_on(engine.load_at(0));
        assert_eq!(engine.jumped_to, None);
    }

    /// What the song playing hands over to is what plays after it: under Repeat: all, a
    /// queue of one song comes round to itself (so it blends into itself, as under
    /// Repeat one), shuffled or not, and so does a list's one song among songs that play
    /// once. What is shown to come is as it was, and a shuffled round's end, whose next
    /// round isn't dealt yet, hands over to nothing known.
    #[test]
    fn repeat_all_single_track_hands_over_to_itself() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let song = |uri: &str| Track { uri: uri.into(), duration_ms: 200_000, ..Default::default() };
        let queued = |uris: &[&str], at: usize, repeat: Repeat, shuffle: bool| {
            let (engine, _tx, _lanes, state) = super::tests::test_engine();
            {
                let mut s = state.locked();
                s.queue = uris.iter().map(|u| song(u)).collect();
                s.fresh_run();
                s.index = Some(at);
                s.repeat = repeat;
                if shuffle {
                    s.set_shuffle(true);
                }
                (s.playing, s.loading) = (true, false);
            }
            (engine, state)
        };
        let to = |s: &State| s.hands_to().map(|t| t.uri);
        for shuffle in [false, true] {
            let (mut engine, state) = queued(&["only"], 0, Repeat::All, shuffle);
            assert_eq!(to(&state.locked()).as_deref(), Some("only"), "shuffled: {shuffle}");
            assert!(state.locked().coming(1).is_empty(), "what is shown to come changed");
            // The blend into itself is begun, and the queue comes round to the song.
            engine.yt = Some((1, youtube::Playback::idle_for_tests()));
            engine.crossfade_begin(crate::output::TransitionSpec::crossfade(6_000), "only", "only");
            assert!(engine.fading_yt.is_some() && engine.crossfade_go.is_some(), "shuffled: {shuffle}");
            assert_eq!(state.locked().current().map(|t| t.uri.as_str()), Some("only"));
            // (What plays after it, by the queue's own step, is that song too.)
            let (_engine, state) = queued(&["only"], 0, Repeat::All, shuffle);
            let mut s = state.locked();
            assert!(s.advance(true));
            assert_eq!(s.current().map(|t| t.uri.as_str()), Some("only"));
        }
        // Not repeating: nothing.
        assert_eq!(to(&queued(&["only"], 0, Repeat::Off, false).1.locked()), None);
        // The list round again: its first song, as ever; mid-list, the next.
        assert_eq!(to(&queued(&["a", "b", "c"], 2, Repeat::All, false).1.locked()).as_deref(), Some("a"));
        assert_eq!(to(&queued(&["a", "b", "c"], 0, Repeat::All, false).1.locked()).as_deref(), Some("b"));
        assert_eq!(to(&queued(&["a", "b", "c"], 2, Repeat::Off, false).1.locked()), None);
        assert_eq!(to(&queued(&["a", "b", "c"], 1, Repeat::Track, false).1.locked()).as_deref(), Some("b"));
        // The list's one song, the others playing once: round to itself, as `step` goes.
        let (_engine, st) = queued(&["a", "x", "y"], 0, Repeat::All, false);
        {
            let mut s = st.locked();
            s.once.extend(["x".to_owned(), "y".to_owned()]);
            s.index = Some(2);
            assert_eq!(s.coming(1).len(), 1, "the list's song, shown to come");
            assert_eq!(to(&s).as_deref(), Some("a"));
        }
        let (_engine, st) = queued(&["x", "a"], 1, Repeat::All, false);
        {
            let mut s = st.locked();
            s.once.insert("x".to_owned());
            assert!(s.coming(1).is_empty());
            assert_eq!((to(&s).as_deref(), s.linear_next()), (Some("a"), Some(1)));
        }
        // A shuffled round's last song: the next round isn't dealt until it is come to.
        let (_engine, st) = queued(&["a", "b", "c"], 0, Repeat::All, true);
        let mut s = st.locked();
        while !s.upcoming().is_empty() {
            assert_eq!(to(&s), s.coming(1).pop().map(|t| t.uri));
            assert!(s.advance(false));
        }
        assert_eq!(to(&s), None);
    }

    /// A jump to the song's last half second, where no blend fits any more (under
    /// `CROSSFADE_LEAST_MS` is left): the next song is not got ready, no decoder begun
    /// for a blend that can't be; nor is one got ready before kept. (The song again,
    /// under Repeat one: its audio is here whatever it is.)
    #[test]
    fn seek_inside_last_second_does_not_spawn_staged_decoder() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        CROSSFADE_HERE.with(|c| c.set(Some(6)));
        // (198 s in, with 2 s of blend left and the next got ready: begun, so the look
        // does get as far as getting one ready, where one fits.)
        for (pos, fits) in [(199_500, false), (199_001, false), (198_000, true)] {
            for staged in if fits { vec![true] } else { vec![false, true] } {
                let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
                let song = Track { uri: "youtube:aaaaaaaaaaa".into(), duration_ms: 200_000, ..Default::default() };
                {
                    let mut s = state.locked();
                    s.queue = vec![song.clone()];
                    s.index = Some(0);
                    s.repeat = Repeat::Track;
                    (s.playing, s.loading, s.pos_ms, s.pos_at) = (true, false, pos, Instant::now());
                }
                let source = engine.source_now(&song).expect("a source");
                let (playback, _audio) = youtube::Playback::whole_for_tests(200_000);
                engine.yt = Some((1, playback));
                if staged {
                    engine.crossfade_staged = Some(CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: song.uri.clone(), key: youtube::key_of(&source), at: 0, ready: true });
                }
                let (count, loads) = (engine.yt_count, engine.loads.load(Ordering::SeqCst));
                engine.crossfade_check(engine.xf_gen);
                if fits {
                    assert!(engine.crossfade_go.is_some() && engine.fading_yt.is_some() && engine.crossfade_staged.is_some(), "no blend with 2 s left");
                    continue;
                }
                assert!(engine.crossfade_staged.is_none(), "{pos} ms in, one got ready before: {staged}");
                assert_eq!((engine.yt_count, engine.loads.load(Ordering::SeqCst)), (count, loads), "{pos} ms in: a decoder begun, or the blend");
                assert!(engine.crossfade_go.is_none() && engine.fading_yt.is_none());
            }
        }
        CROSSFADE_HERE.with(|c| c.set(None));
        // (Where one still fits, it is made: what is left of it, a second at least.)
        let plan = seam_plan(6_000, TransitionMode::Fade, 200_000, 200_000, NO_BARS, None).unwrap();
        assert!(armed(&plan, 198_500).is_some_and(|spec| (spec.fade_secs - 1.5).abs() < 1e-3));
        assert!(armed(&plan, 199_500).is_none());
    }

    /// Crossfade set to 0 as a blend plays: the song coming in is told to end the blend
    /// (see `output::Decks::hurry`, where it is heard to); one begun and not yet heard
    /// comes in over a tenth of a second. Not with crossfade still on, a playlist's Mix
    /// on, or a blend that is the room's.
    #[test]
    fn set_crossfade_zero_mid_blend_cancels_active_fading_deck() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let blending = |tracks: Vec<Track>| {
            let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
            {
                let mut s = state.locked();
                s.queue = tracks;
                s.index = Some(0);
                (s.playing, s.loading) = (true, false);
            }
            engine.fading_yt = Some((1, youtube::Playback::idle_for_tests()));
            engine.yt = Some((2, youtube::Playback::idle_for_tests()));
            engine
        };
        let hurried = |engine: &Engine| engine.yt.as_ref().unwrap().1.hurried();
        let plain = || vec![Track { uri: "t0".into(), duration_ms: 200_000, ..Default::default() }];
        CROSSFADE_HERE.with(|c| c.set(Some(0)));
        let mut engine = blending(plain());
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        assert!(hurried(&engine), "the blend plays on with crossfade off");
        // (Nothing blending: nothing to end.)
        let mut engine = blending(plain());
        engine.fading_yt = None;
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        assert!(!hurried(&engine));
        // Begun, the next song not yet in: it comes in over a tenth of a second.
        let mut engine = blending(plain());
        engine.yt = None;
        engine.crossfade_go = Some((3, crate::output::TransitionSpec::of(TransitionMode::Auto, 12_000).glide(Some(0.95))));
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        let spec = engine.crossfade_go.unwrap().1;
        assert!(spec.fade_secs <= 0.1 && spec.tempo_glide.is_none(), "{spec:?}");
        // The room's blend, heard along, is the room's.
        let mut engine = blending(plain());
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(Some(true)));
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        crate::along::LISTENING_ALONG_HERE.with(|l| l.set(None));
        assert!(!hurried(&engine));
        // A playlist's Mix on: its blends are its own.
        let list = "mix-tests-blend-off";
        let id = tr::list_id(crate::Kind::Playlist, list).unwrap();
        tr::set_ephemeral(&id, Some(tr::PlaylistMix { enabled: true, ..Default::default() }));
        let mut engine = blending(vec![Track { duration_ms: 200_000, ..from_list("t0", list) }]);
        rt.block_on(engine.command(Cmd::MixChanged));
        assert!(!hurried(&engine));
        tr::set_ephemeral(&id, None);
        // Crossfade made shorter, not turned off: the blend playing plays out.
        CROSSFADE_HERE.with(|c| c.set(Some(2)));
        let mut engine = blending(plain());
        rt.block_on(engine.command(Cmd::CrossfadeChanged));
        assert!(!hurried(&engine));
        CROSSFADE_HERE.with(|c| c.set(None));
    }

    /// The crossfade made shorter (or the mix changed) while the next song was got ready
    /// for the longer one: where the song is, is now before anything is got ready, and
    /// the song got ready is let go of, with its decoder, not kept until the song ends.
    /// So too with the crossfade off in a playlist whose Mix is on with no way of its
    /// own ("Use global"): nothing blends there, and nothing stays got ready.
    #[test]
    fn settings_change_drops_staged_decoder_when_before_new_earliest_or_use_global_zero() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let _in = rt.enter();
        let staged = || CrossfadeStaged { number: 2, playback: youtube::Playback::idle_for_tests(), uri: "t1".into(), key: "k".into(), at: 0, ready: true };
        // A song of 200 s, all here, `pos` in; the next got ready.
        let playing = |tracks: Vec<Track>, pos: u32| {
            let (mut engine, _tx, _lanes, state) = super::tests::test_engine();
            {
                let mut s = state.locked();
                s.queue = tracks;
                s.index = Some(0);
                (s.playing, s.loading, s.pos_ms, s.pos_at) = (true, false, pos, Instant::now());
            }
            let (playback, audio) = youtube::Playback::whole_for_tests(200_000);
            engine.yt = Some((1, playback));
            engine.crossfade_staged = Some(staged());
            (engine, state, audio)
        };
        let plain = || vec![Track { uri: "t0".into(), duration_ms: 200_000, ..Default::default() }, Track { uri: "t1".into(), duration_ms: 180_000, ..Default::default() }];
        // 12 s made 2 s, the song 10 s from its end: 6.5 s before the next is got ready.
        CROSSFADE_HERE.with(|c| c.set(Some(2)));
        for by_change in [true, false] {
            let (mut engine, _state, _audio) = playing(plain(), 190_000);
            assert!(!engine.mixing());
            if by_change { engine.crossfade_changed() } else { engine.crossfade_check(engine.xf_gen) }
            assert!(engine.crossfade_staged.is_none(), "kept for a blend 6.5 s off (by the change: {by_change})");
        }
        // (A blend begun, or the room's armed, keeps its own: see `blend_held`.)
        let (mut engine, _state, _audio) = playing(plain(), 190_000);
        engine.crossfade_go = Some((1, crate::output::TransitionSpec::of(TransitionMode::Fade, 4_000)));
        engine.crossfade_changed();
        engine.crossfade_check(engine.xf_gen);
        assert!(engine.crossfade_staged.is_some());
        // The crossfade off, in a playlist whose Mix is on with no way of its own.
        CROSSFADE_HERE.with(|c| c.set(Some(0)));
        let list = "mix-tests-use-global";
        let id = tr::list_id(crate::Kind::Playlist, list).unwrap();
        tr::set_ephemeral(&id, Some(tr::PlaylistMix { enabled: true, ..Default::default() }));
        let listed = || vec![Track { duration_ms: 200_000, ..from_list("t0", list) }, Track { duration_ms: 180_000, ..from_list("t1", list) }];
        for (by_change, pos) in [(true, 50_000), (false, 50_000), (true, 199_000), (false, 199_000)] {
            let (mut engine, _state, _audio) = playing(listed(), pos);
            assert!(engine.mixing() && crossfade_ms() == 0);
            if by_change { engine.crossfade_changed() } else { engine.crossfade_check(engine.xf_gen) }
            assert!(engine.crossfade_staged.is_none(), "kept with nothing to blend by, {pos} ms in (by the change: {by_change})");
        }
        tr::set_ephemeral(&id, None);
        CROSSFADE_HERE.with(|c| c.set(None));
    }

    /// Flow shuffle leans a shuffle only with Flow shuffle on and the songs blending by
    /// Auto (DJ): Settings' crossfade on Auto (DJ), or the list's own Mix way.
    #[test]
    fn flow_shuffle_is_only_for_auto_dj() {
        let mixed = |mode| Some(edge(mode, 6, 0, 0));
        assert!(flow_active(true, 6_000, TransitionMode::Auto, None));
        assert!(!flow_active(false, 6_000, TransitionMode::Auto, None), "turned off");
        assert!(!flow_active(true, 0, TransitionMode::Auto, None), "crossfade off");
        assert!(!flow_active(true, 6_000, TransitionMode::Fade, None), "another style");
        assert!(flow_active(true, 0, TransitionMode::Fade, mixed(TransitionMode::Auto).as_ref()), "the list's Mix on Auto (DJ)");
        assert!(!flow_active(true, 6_000, TransitionMode::Auto, mixed(TransitionMode::BassSwap).as_ref()), "the list's own way wins");
        assert!(!flow_active(false, 0, TransitionMode::Fade, mixed(TransitionMode::Auto).as_ref()));
    }

    /// Shuffled from a list mixed by Auto (DJ), the songs read follow on by tempo and
    /// key (the one that clashes last); a song the listener queued keeps its place,
    /// and the list's own order is untouched. Without Auto (DJ), the same deal as ever.
    #[test]
    fn a_list_mixed_by_auto_dj_shuffles_by_flow() {
        let id = std::process::id();
        let (auto_list, fade_list) = (format!("flow-auto-{id}"), format!("flow-fade-{id}"));
        tr::set_ephemeral(&tr::list_id(crate::Kind::Playlist, &auto_list).unwrap(), Some(tr::PlaylistMix { enabled: true, default_mode: Some(TransitionMode::Auto), ..Default::default() }));
        tr::set_ephemeral(&tr::list_id(crate::Kind::Playlist, &fade_list).unwrap(), Some(tr::PlaylistMix { enabled: true, default_mode: Some(TransitionMode::Fade), ..Default::default() }));
        let read = |bpm: f32, key: u8| crate::analyze::TrackAnalysis { schema: crate::analyze::SCHEMA_VERSION, bpm: Some(bpm), bpm_conf: 1.0, camelot: Some(key), key_conf: 1.0, ..Default::default() };
        let uris: Vec<String> = ["start", "clash", "near", "step", "mine", "unread"].iter().map(|n| format!("flow:{id}:{n}")).collect();
        for (uri, a) in uris.iter().zip([read(124.0, 7), read(90.0, 13), read(125.0, 7), read(126.0, 8), read(124.0, 7)]) {
            crate::analyze::keep_for_uri(uri, a);
        }
        let shuffled = |list: &str, rng: u64| {
            let mut s = super::tests::state(0);
            s.queue = uris.iter().map(|u| from_list(u, list)).collect();
            s.rng = rng;
            s.mine.insert(uris[4].clone());
            s.set_shuffle(true);
            let coming: Vec<String> = s.upcoming().iter().map(|&i| s.queue[i].uri.clone()).collect();
            let listed: Vec<String> = s.queue.iter().map(|t| t.uri.clone()).collect();
            (coming, listed, s.order.clone())
        };
        for rng in [0x9e3779b97f4a7c15u64, 12345, 999_999_937, 0xdead_beef] {
            let (coming, listed, order) = shuffled(&auto_list, rng);
            assert_eq!(listed, uris, "the list's order is untouched");
            assert_eq!(order[0], 0, "the song playing first");
            let mut all = coming.clone();
            all.sort();
            let mut want = uris[1..].to_vec();
            want.sort();
            assert_eq!(all, want, "every song once");
            let read_only: Vec<&String> = coming.iter().filter(|u| *u != &uris[4] && *u != &uris[5]).collect();
            assert_eq!(read_only.last(), Some(&&uris[1]), "the clash comes last of those read: {coming:?}");
            // The song queued, and the one not read, stay where the deal put them.
            let (_, _, plain) = shuffled(&fade_list, rng);
            for pinned in [4usize, 5] {
                assert_eq!(order.iter().position(|&i| i == pinned), plain.iter().position(|&i| i == pinned), "{pinned}");
            }
        }
        // (Not by Auto (DJ): as dealt, the clash wherever it falls.)
        let firsts: std::collections::HashSet<usize> = (1..40u64).map(|r| shuffled(&fade_list, r * 0x9e37_79b9).2[1]).collect();
        assert!(firsts.contains(&1), "a plain shuffle can put the clash next");
        // A song moved by hand stays moved: nothing deals again.
        let mut s = super::tests::state(0);
        s.queue = uris.iter().map(|u| from_list(u, &auto_list)).collect();
        s.set_shuffle(true);
        let last = s.upcoming().len() - 1;
        s.move_upcoming(last, 0);
        let moved = s.upcoming();
        s.set_shuffle(true);
        assert_eq!(s.upcoming(), moved);
        tr::set_ephemeral(&tr::list_id(crate::Kind::Playlist, &auto_list).unwrap(), None);
        tr::set_ephemeral(&tr::list_id(crate::Kind::Playlist, &fade_list).unwrap(), None);
    }
}
