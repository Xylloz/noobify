//! Playback engine: a librespot session + player on a background runtime, with the
//! queue kept here so tracks keep advancing even when the window is not repainting.

use crate::Locked;
use crate::api::{Album, Api, Card, Track};
use crate::youtube;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use librespot_core::{Session, SpotifyUri};
use librespot_metadata::Metadata;
use librespot_playback::{
    audio_backend,
    config::{AudioFormat, PlayerConfig},
    mixer::{self, Mixer, MixerConfig},
    player::{Player, PlayerEvent, PlayerEventChannel},
};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

#[derive(Clone, Copy, PartialEq)]
pub enum Repeat {
    Off,
    All,
    Track,
}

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
    /// The queue ran out; pressing play starts the current track over.
    pub ended: bool,
    pos_ms: u32,
    pos_at: Instant,
    /// Shuffle's play order: every queue index once, the song playing at `at`. It is
    /// dealt once, when shuffle goes on or a new queue starts, so going back and forth
    /// walks the same order (as in any music player) and what is fetched ahead is what
    /// plays. Kept only while shuffle is on.
    order: Vec<usize>,
    at: usize,
    rng: u64,
    /// Songs the player queued by itself when the queue ran out (songs like the one
    /// playing), by uri. They stand in until the listener queues something: then
    /// the ones still to come go, and the queue is the listener's own until it runs
    /// out and is filled again.
    auto: std::collections::HashSet<String>,
    /// Songs the listener queued themselves, still to come, by uri: their own queue,
    /// played right after the song playing and before the rest of what was started (a
    /// playlist, an album, a page's songs), each new one after the last. A song leaves
    /// it as it starts.
    mine: std::collections::HashSet<String>,
    /// The song (by uri) playing its music video's own sound in place of the record's,
    /// which video that is, and how long it is (ms, 0 if not known): see
    /// `video::voice`. The song then runs by the video's clock and to its length.
    voice: Option<(String, String, u32)>,
}

impl State {
    pub fn current(&self) -> Option<&Track> {
        self.queue.get(self.index?)
    }

    pub fn position_ms(&self) -> u32 {
        let extra = if self.playing && !self.loading { self.pos_at.elapsed().as_millis() as u32 } else { 0 };
        // (A length of 0 means it is not known yet, not that the song is over.)
        let dur = Some(self.length_ms()).filter(|ms| *ms > 0).unwrap_or(u32::MAX);
        (self.pos_ms + extra).min(dur)
    }

    /// The music video whose own sound the song playing plays, if it does (see
    /// `video::voice`): its clock is then the video's.
    pub fn voiced(&self) -> Option<&str> {
        self.voice.as_ref().filter(|(uri, ..)| self.current().is_some_and(|t| t.uri == *uri)).map(|(_, id, _)| id.as_str())
    }

    /// How long the song playing is, in ms (0 if not known): its video's length while
    /// it plays the video's own sound.
    pub fn length_ms(&self) -> u32 {
        match &self.voice {
            Some((uri, _, ms)) if *ms > 0 && self.current().is_some_and(|t| t.uri == *uri) => *ms,
            _ => self.current().map_or(0, |t| t.duration_ms),
        }
    }

    fn set_pos(&mut self, ms: u32) {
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
        self.index = Some(i);
        self.set_pos(0);
        (self.loading, self.failed, self.slow) = (true, false, None);
    }

    fn random(&mut self, n: usize) -> usize {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng % n as u64) as usize
    }

    pub fn shuffle(&self) -> bool {
        self.shuffle
    }

    /// Turns shuffle on (dealing a fresh order, the song playing first) or off (the
    /// queue's own order carries on from the song playing).
    pub fn set_shuffle(&mut self, on: bool) {
        if on && !self.shuffle {
            self.shuffle = true;
            self.deal();
        }
        self.shuffle = on;
    }

    /// A new shuffled order: the song playing, then everything else at random.
    fn deal(&mut self) {
        let len = self.queue.len();
        let cur = self.index.filter(|i| *i < len);
        let mut rest: Vec<usize> = (0..len).filter(|i| Some(*i) != cur).collect();
        for i in (1..rest.len()).rev() {
            let j = self.random(i + 1);
            rest.swap(i, j);
        }
        self.order = cur.into_iter().chain(rest).collect();
        self.at = 0;
    }

    /// The queue indices still to come, in the order they will play.
    pub fn upcoming(&self) -> Vec<usize> {
        let Some(cur) = self.index else { return Vec::new() };
        if self.shuffle { self.order.get(self.at + 1..).unwrap_or_default().to_vec() } else { (cur + 1..self.queue.len()).collect() }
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
        let i = if self.shuffle {
            self.at = self.at.saturating_sub(1);
            self.order.get(self.at).copied().unwrap_or(cur)
        } else {
            cur.saturating_sub(1)
        };
        self.select(i);
    }

    /// Songs added at the end of the queue. With shuffle on they are dealt in among
    /// what is still to come. True when the first of them starts playing.
    fn append(&mut self, tracks: Vec<Track>) -> bool {
        let start = self.index.is_none() && !tracks.is_empty();
        for t in tracks {
            self.queue.push(t);
            let new = self.queue.len() - 1;
            if self.index.is_none() {
                self.select(new);
                if self.shuffle {
                    self.deal();
                }
            } else if self.shuffle {
                let from = (self.at + 1).min(self.order.len());
                let slot = from + self.random(self.order.len() - from + 1);
                self.order.insert(slot, new);
            }
        }
        start
    }

    /// A list played from its song at `index` in a listening party: as alone (see
    /// `PlayerHandle::play_tracks`), but the songs anyone queued themselves, still to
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
        self.auto.clear();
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
        self.index = Some(0);
        self.order = (0..self.queue.len()).collect();
        self.at = 0;
        self.auto.clear();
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
            self.queue.insert(cur + 1 + to, t);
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
    /// come, make way.
    fn drop_auto(&mut self) {
        let mut gone: Vec<usize> = self.upcoming().into_iter().filter(|&i| self.queue.get(i).is_some_and(|t| self.auto.contains(&t.uri))).collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for i in gone {
            self.take_out(i);
        }
        self.auto.clear();
    }

    /// Takes a song that isn't playing out of the queue; the rest keep their order.
    fn take_out(&mut self, index: usize) {
        let t = self.queue.remove(index);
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

    /// One song right after the one playing.
    /// How many of the songs to come, from the next one on, are the listener's own queue.
    pub fn mine_ahead(&self) -> usize {
        self.upcoming().iter().take_while(|&&j| self.queue.get(j).is_some_and(|t| self.mine.contains(&t.uri))).count()
    }

    /// Adds a song to the listener's own queue: after the song playing and the songs
    /// they queued before it, ahead of the rest of what was started. Whether it starts
    /// at once (nothing was playing).
    fn queue_mine(&mut self, track: Track) -> bool {
        let Some(i) = self.index else {
            self.mine.insert(track.uri.clone());
            return self.append(vec![track]);
        };
        let ahead = self.mine_ahead();
        // Shuffled, the play order says where it goes; in order, the queue itself.
        let pos = if self.shuffle { i + 1 } else { (i + 1 + ahead).min(self.queue.len()) };
        self.mine.insert(track.uri.clone());
        self.queue.insert(pos, track);
        for h in self.order.iter_mut().filter(|h| **h >= pos) {
            *h += 1;
        }
        if self.shuffle {
            let at = (self.at + 1 + ahead).min(self.order.len());
            self.order.insert(at, pos);
        }
        false
    }

    fn insert_next(&mut self, track: Track) -> bool {
        let Some(i) = self.index else { return self.append(vec![track]) };
        self.queue.insert(i + 1, track);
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
    fn linear_next(&self) -> Option<usize> {
        let next = self.index? + 1;
        if next < self.queue.len() {
            Some(next)
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// The next `count` tracks in the order they will play.
    pub fn coming(&self, count: usize) -> Vec<Track> {
        let Some(cur) = self.index else { return Vec::new() };
        let len = self.queue.len();
        let order: Vec<usize> = if self.shuffle {
            self.upcoming().into_iter().take(count).collect()
        } else {
            (1..=count).map(|n| cur + n).map(|i| if self.repeat == Repeat::All && len > 0 { i % len } else { i }).filter(|i| *i < len && *i != cur).collect()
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
        let Some(cur) = self.index else { return false };
        if auto && self.repeat == Repeat::Track {
            self.select(cur);
            return true;
        }
        // Skipping a song soon after it starts says something about it; so does
        // hearing it to the end.
        let at = self.position_ms();
        if let Some(t) = self.queue.get(cur).filter(|_| auto || (1500..30_000).contains(&at)).cloned() {
            std::thread::spawn(move || crate::dig::heard_out(&t, !auto));
        }
        // While YouTube refuses this computer, songs that would have to come from it
        // are passed over for the next one that plays without it (on this PC, or
        // from SoundCloud or Spotify). If none would, the next song is tried anyway.
        // The walk is undone whole (where the shuffle is, and its order, which a lap
        // under Repeat deals afresh) unless it finds one, so the songs to come stay
        // as they were and the next is tried just as without a refusal.
        let mut next = None;
        if youtube::refused() {
            let before = (self.at, self.order.clone());
            let mut walked = self.step();
            for _ in 0..self.queue.len() {
                match walked {
                    Some(i) if self.ready(i) => {
                        next = Some(i);
                        break;
                    }
                    Some(i) => {
                        self.index = Some(i);
                        walked = self.step();
                    }
                    None => break,
                }
            }
            if next.is_none() {
                self.index = Some(cur);
                (self.at, self.order) = before;
            }
        }
        let next = next.or_else(|| self.step());
        match next {
            Some(i) => {
                self.select(i);
                true
            }
            None => false,
        }
    }

    /// Whether queue entry `i` plays without asking YouTube: its audio is on this PC,
    /// or it comes from SoundCloud, or from Spotify (for an account Spotify streams to).
    pub fn ready(&self, i: usize) -> bool {
        self.queue.get(i).is_some_and(playable_now)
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
                Some(self.order[0])
            } else {
                None
            }
        } else {
            self.linear_next()
        }
    }
}

/// Whether Spotify streams to this account (Premium, and not refused this app).
static SPOTIFY_STREAMS: AtomicBool = AtomicBool::new(false);

/// Whether this song's sound is Spotify's own stream, not YouTube's copy in the bank.
pub fn spotify_streams(t: &Track) -> bool {
    t.uri.starts_with("spotify:track:") && SPOTIFY_STREAMS.load(Ordering::Relaxed)
}

/// Whether Spotify streams to this account at all (any of its songs plays here).
pub fn spotify_streaming() -> bool {
    SPOTIFY_STREAMS.load(Ordering::Relaxed)
}

/// Whether a song plays without asking YouTube (see `State::ready`): from this PC, the
/// bank, SoundCloud, Spotify, or (while YouTube limits noobify) a stand-in.
pub fn playable_now(t: &Track) -> bool {
    t.uri.starts_with("soundcloud:") || (crate::local::is_local(&t.uri) && !crate::local::missing(&t.uri)) || (t.uri.starts_with("spotify:track:") && SPOTIFY_STREAMS.load(Ordering::Relaxed)) || youtube::is_banked(t) || (youtube::chose_sound(t) && !crate::limits::SOUNDCLOUD.limited()) || crate::standin::ready(t).is_some()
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
    /// The connected session, and the runtime it lives on.
    Session(std::sync::mpsc::Sender<Result<(Session, tokio::runtime::Handle), String>>),
    /// Swap this song's YouTube match for another version.
    Rematch(Track, Option<String>),
    /// Start the song (by uri) again from this point, if it is still the one playing,
    /// with the sound that now goes with its music video (see `video::voice`).
    Revoice(String, u32),
    /// Fetch the songs to come ahead again: they changed while the song plays.
    Ahead,
    /// The song of this load has not started in a while: said why (false), or, at the
    /// limit, given up on (true) rather than left loading for good.
    Overdue(u64, bool),
}

/// When a song not started yet is said to be taking long, and why.
const SLOW: std::time::Duration = std::time::Duration::from_secs(8);
/// When a song not started yet is given up on, with why, so nothing loads for ever.
/// Long enough for every honest way a song comes (YouTube's slow way, another upload,
/// SoundCloud's), each of which is cut off well within it (see `youtube::fill`).
const LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// Asks the engine to start the current song (see `Cmd::LoadCurrent`).
fn load_current(tx: &UnboundedSender<Cmd>, loads: &AtomicU64) {
    let n = loads.fetch_add(1, Ordering::SeqCst) + 1;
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
    tx: UnboundedSender<Cmd>,
    loads: Arc<AtomicU64>,
    /// The load the listener asked for themselves (see `load_chosen`).
    chosen: Arc<AtomicU64>,
    mixer: Arc<dyn Mixer>,
    /// Bits of the volume as an `f32`, for YouTube playback.
    volume: Arc<AtomicU32>,
}

impl PlayerHandle {
    /// Starts the engine thread and begins connecting to Spotify.
    pub fn start(offline: bool, api: Option<Api>, notify: Notify, volume: f32) -> Result<Self, String> {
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
            ended: false,
            pos_ms: 0,
            pos_at: Instant::now(),
            order: Vec::new(),
            at: 0,
            rng: seed,
            auto: Default::default(),
            mine: Default::default(),
            voice: None,
        }));
        let mixer = mixer::find(None).ok_or("No audio mixer available")?(MixerConfig { volume_ctrl: librespot_playback::config::VolumeCtrl::Linear, ..MixerConfig::default() })
            .map_err(|e| e.to_string())?;
        let (tx, rx) = unbounded_channel();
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
            refused: false,
            state: state.clone(),
            mixer: mixer.clone(),
            offline,
            notify,
            session: None,
            player: None,
            events: None,
            spotify_loads: 0,
            spotify_heard: (0, None),
            waiting: None,
        };
        std::thread::spawn(move || rt.block_on(engine.run(rx)));
        let handle = Self { state, tx, loads, chosen, mixer, volume: volume_bits };
        handle.set_volume(volume);
        let _ = handle.tx.send(Cmd::Connect);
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
        let mut s = self.state.locked();
        s.set_shuffle(true);
        let pick = s.random(tracks.len());
        let refused = youtube::refused();
        drop(s);
        let start = if refused { (0..tracks.len()).map(|n| (pick + n) % tracks.len()).find(|&i| playable_now(&tracks[i])).unwrap_or(pick) } else { pick };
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
        let mut s = self.state.locked();
        // Hosting a party, what anyone in it queued themselves stays, ahead of the list.
        if crate::along::started() && crate::along::following().is_none() {
            crate::along::host_listed(&tracks);
            s.play_list(tracks, index);
        } else {
            s.queue = tracks;
            s.auto.clear();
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
    /// playing from `from_ms`, its clock running, though nothing is loaded or heard.
    pub fn seem_playing(&self, tracks: Vec<Track>, index: usize, from_ms: u32) {
        let mut s = self.state.locked();
        s.queue = tracks;
        s.auto.clear();
        s.mine.clear();
        s.select(index);
        s.set_pos(from_ms);
        (s.playing, s.loading) = (true, false);
    }

    /// A party's member played `first` from a list (see `along::obey`): it plays now,
    /// and `rest`, the rest of the list, comes after what anyone queued themselves.
    pub fn play_list_now(&self, first: Track, rest: Vec<Track>) {
        let mut s = self.state.locked();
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
        }
    }

    pub fn jump(&self, index: usize) {
        let mut s = self.state.locked();
        if index < s.queue.len() {
            s.go_to(index);
            drop(s);
            self.load_chosen();
        }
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
        drop(s);
        if current {
            self.load_chosen();
        }
        found
    }

    /// Takes one upcoming song out of the queue.
    pub fn remove(&self, index: usize) {
        let mut s = self.state.locked();
        if index >= s.queue.len() || s.index == Some(index) {
            return;
        }
        s.take_out(index);
    }

    /// Drops everything after the current song. Gives what was dropped, in the order
    /// it would have played (for Undo).
    pub fn clear_upcoming(&self) -> Vec<Track> {
        let mut s = self.state.locked();
        let Some(cur) = s.index else { return Vec::new() };
        let gone: Vec<Track> = s.upcoming().iter().filter_map(|&i| s.queue.get(i).cloned()).collect();
        if !s.shuffle {
            s.queue.truncate(cur + 1);
            return gone;
        }
        // What has played stays, in the order it played (Back still walks it).
        let heard: Vec<usize> = s.order.iter().take(s.at + 1).copied().collect();
        let mut kept = heard.clone();
        kept.sort_unstable();
        let queue = std::mem::take(&mut s.queue);
        s.queue = kept.iter().map(|&i| queue[i].clone()).collect();
        let new = |i: usize| kept.binary_search(&i).unwrap_or(0);
        s.order = heard.iter().map(|&i| new(i)).collect();
        s.at = s.order.len().saturating_sub(1);
        s.index = Some(new(cur));
        gone
    }

    /// Puts cleared songs back after the song playing (Undo). Songs the player picked
    /// by itself since give way to them as to any song queued, unless all that comes
    /// back was picked too.
    pub fn put_back(&self, tracks: Vec<Track>) {
        let mut s = self.state.locked();
        let picked: Vec<String> = tracks.iter().filter(|t| s.auto.contains(&t.uri)).map(|t| t.uri.clone()).collect();
        if picked.len() < tracks.len() {
            s.drop_auto();
            s.auto.extend(picked);
        }
        let tracks: Vec<Track> = tracks.into_iter().filter(|t| !s.upcoming().iter().any(|&i| s.queue[i].uri == t.uri)).collect();
        if s.append(tracks) {
            drop(s);
            self.load_chosen();
        }
    }

    /// Moves the song at place `from` among those still to come to place `to` (both
    /// counted from the next song), as dragged in the queue.
    pub fn move_upcoming(&self, from: usize, to: usize) {
        self.state.locked().move_upcoming(from, to);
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
        self.queue_all_mine(tracks);
    }

    fn queue_all_mine(&self, tracks: Vec<Track>) {
        let mut s = self.state.locked();
        s.drop_auto();
        let mut start = false;
        for t in tracks {
            start |= s.queue_mine(t);
        }
        if start {
            drop(s);
            self.load_chosen();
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
        if s.ended {
            self.load_chosen();
        } else {
            let _ = self.tx.send(if s.playing { Cmd::Pause } else { Cmd::Play });
        }
    }

    pub fn next(&self) {
        if crate::along::ask(crate::along::Ask::Next) {
            return;
        }
        if self.state.locked().advance(false) {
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
    #[cfg(windows)]
    pub fn media_keys(&self, woke: impl Fn() + Send + 'static) {
        // The media panel drives this player too, so it is kept even in a test run,
        // which only must not take the keys from the desktop.
        *HOTKEY_PLAYER.locked() = Some((self.clone(), Box::new(woke)));
        if crate::offscreen() {
            return;
        }
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(|| {
            std::thread::spawn(hotkeys);
        });
    }

    #[cfg(not(windows))]
    pub fn media_keys(&self, _woke: impl Fn() + Send + 'static) {}

    pub fn rematch(&self, track: Track, want: Option<String>) {
        let _ = self.tx.send(Cmd::Rematch(track, want));
    }

    /// Carries the song `uri` on from `at_ms` with the sound that now goes with its
    /// music video: its own, or the record's again (see `video::voice`). `at_ms` is on
    /// the clock of the sound it switches to.
    pub fn revoice(&self, uri: &str, at_ms: u32) {
        let _ = self.tx.send(Cmd::Revoice(uri.to_owned(), at_ms));
    }

    /// Gets the songs to come ready again, as when a song starts (see `Engine::ahead`):
    /// listening along, the party's queue changed while the song plays.
    pub fn fetch_ahead(&self) {
        let _ = self.tx.send(Cmd::Ahead);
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
    fn load_chosen(&self) {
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
        self.mixer.set_volume((loudness(v.clamp(0.0, 1.0)) * u16::MAX as f32) as u16);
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
        self.tx.send(Cmd::Session(tx)).map_err(|e| e.to_string())?;
        let (session, runtime) = rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())??;
        // However it goes, it ends: a request that never answers would otherwise leave
        // a page loading for good.
        runtime.block_on(async { tokio::time::timeout(std::time::Duration::from_secs(120), ask(session)).await }).map_err(|_| "Spotify took too long to answer. Try again in a moment.".to_owned())
    }

    /// An artist: picture, most played songs, and which releases there are.
    pub fn artist(&self, id: &str) -> Result<Artist, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Artist(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The artists listened to alongside this one (`named` is `Artist::related`).
    pub fn similar(&self, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Similar(id.to_owned(), named, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// The releases with these ids, in that order, each with its year and kind.
    pub fn albums(&self, ids: &[String]) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Albums(ids.to_vec(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn album(&self, id: &str) -> Result<Album, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Album(id.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    /// An artist's albums and singles, newest first, through the playback session.
    pub fn releases(&self, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Releases(id.to_owned(), most, tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(30)).map_err(|_| "Spotify did not answer".to_owned())?
    }

    pub fn radio(&self, uri: &str) -> Result<Vec<Track>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx.send(Cmd::Radio(uri.to_owned(), tx)).map_err(|e| e.to_string())?;
        rx.recv_timeout(std::time::Duration::from_secs(25)).map_err(|_| "Spotify radio did not answer".to_owned())?
    }
}

struct Engine {
    tx: UnboundedSender<Cmd>,
    /// How many times the current song was asked for (see `Cmd::LoadCurrent`).
    loads: Arc<AtomicU64>,
    chosen: Arc<AtomicU64>,
    volume: Arc<AtomicU32>,
    /// The YouTube video playing now, with its number.
    yt: Option<(u64, youtube::Playback)>,
    yt_count: u64,
    api: Option<Api>,
    /// Spotify refused to stream to this app, so Spotify songs take their audio from
    /// YouTube and SoundCloud from then on.
    refused: bool,
    state: Arc<Mutex<State>>,
    mixer: Arc<dyn Mixer>,
    /// Demo mode: never contact Spotify.
    offline: bool,
    notify: Notify,
    session: Option<Session>,
    player: Option<Arc<Player>>,
    events: Option<PlayerEventChannel>,
    /// Songs asked of Spotify's player, and its answers so far (each load names its
    /// play request): how many, and the newest's id. Only the newest's events count:
    /// one still coming from a song since replaced (its place, its end) isn't this one's.
    spotify_loads: u64,
    spotify_heard: (u64, Option<u64>),
    /// The load whose song hasn't started yet (see `Cmd::Overdue`).
    waiting: Option<u64>,
}

async fn next_event(events: &mut Option<PlayerEventChannel>) -> Option<PlayerEvent> {
    match events {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

impl Engine {
    async fn run(mut self, mut rx: UnboundedReceiver<Cmd>) {
        loop {
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    Some(cmd) => self.command(cmd).await,
                    None => break,
                },
                ev = next_event(&mut self.events) => match ev {
                    Some(ev) => self.event(ev),
                    None => {
                        self.events = None;
                        self.player = None;
                    }
                },
            }
            (self.notify)();
        }
    }

    fn fail(&self, msg: String) {
        let mut s = self.state.locked();
        s.error = Some(msg);
        s.slow = None;
        s.loading = false;
        s.playing = false;
        s.failed = true;
    }

    /// Makes sure there is a live session and player, reconnecting if the old one dropped.
    async fn connect(&mut self) -> Result<Arc<Player>, String> {
        let alive = self.session.as_ref().is_some_and(|s| !s.is_invalid());
        if let (true, Some(p)) = (alive, &self.player) {
            return Ok(p.clone());
        }
        if self.offline {
            return Err("Spotify is not connected".into());
        }
        // (Asking for the token may go to Spotify for a fresh one, which must not hold up the others at work here.)
        let api = self.api.clone();
        let token = tokio::task::spawn_blocking(move || api.ok_or("Spotify is not connected".to_owned()).and_then(|api| api.token())).await.map_err(|e| e.to_string())?;
        let session = crate::session::open(token).await?;
        let player = match &self.player {
            Some(p) if !p.is_invalid() => {
                p.set_session(session.clone());
                p.clone()
            }
            _ => {
                let backend = audio_backend::find(None).ok_or("No audio output backend available")?;
                // Spotify's best ("Very high", 320 kbps Ogg Vorbis), as its desktop app
                // plays it for Premium (which streaming through librespot needs anyway);
                // librespot goes down the list when a song has no such file.
                let p = Player::new(
                    PlayerConfig { bitrate: librespot_playback::config::Bitrate::Bitrate320, ..PlayerConfig::default() },
                    session.clone(),
                    self.mixer.get_soft_volume(),
                    move || backend(None, AudioFormat::default()),
                );
                self.events = Some(p.get_player_event_channel());
                // (A new player numbers its play requests afresh.)
                (self.spotify_loads, self.spotify_heard) = (0, (0, None));
                p
            }
        };
        self.session = Some(session);
        self.player = Some(player.clone());
        Ok(player)
    }

    async fn command(&mut self, cmd: Cmd) {
        match cmd {
            // (Without a Spotify account there is nothing to connect to, and no fault in that.)
            Cmd::Connect if self.offline => {}
            // Connecting ahead, so the first song starts sooner. Nothing is playing yet,
            // so a failure here is no song's: the sidebar says when Spotify can't be
            // reached, and the first song played connects (and says why not) itself.
            Cmd::Connect => {
                if let Err(e) = self.connect().await {
                    log::warn!("connecting ahead to spotify: {e}");
                }
            }
            Cmd::LoadCurrent(n) => {
                if n != self.loads.load(Ordering::SeqCst) {
                    return; // a newer ask is on its way, for the song landed on
                }
                self.load().await;
                self.top_up().await;
            }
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
                let (tx, loads, state, notify) = (self.tx.clone(), self.loads.clone(), self.state.clone(), self.notify.clone());
                std::thread::spawn(move || {
                    if let Err(e) = youtube::use_version(&track, want) {
                        state.locked().error = Some(e);
                    }
                    // Started again to be heard as chosen: the version that came takes the
                    // old one's place as it starts (if it is still the song on).
                    let still = state.locked().current().is_some_and(|t| t.uri == track.uri);
                    if current && (!plays_on || still && youtube::swap_waits(&track)) {
                        load_current(&tx, &loads);
                    }
                    notify();
                });
            }
            Cmd::Revoice(uri, at) => {
                if self.state.locked().current().is_none_or(|t| t.uri != uri) {
                    return;
                }
                self.load().await;
                if let Some((_, yt)) = &self.yt {
                    yt.seek(at);
                    self.state.locked().set_pos(at);
                }
            }
            Cmd::Session(reply) => {
                let session = self.connect().await.and_then(|_| self.session.clone().ok_or("Not connected to Spotify".to_owned()));
                let _ = reply.send(session.map(|s| (s, tokio::runtime::Handle::current())));
            }
            Cmd::Artist(id, reply) => {
                let _ = reply.send(self.artist(&id).await);
            }
            Cmd::Similar(id, named, reply) => {
                let _ = reply.send(self.similar(&id, named).await);
            }
            Cmd::Albums(ids, reply) => {
                let _ = reply.send(self.albums(&ids, false).await);
            }
            Cmd::Album(id, reply) => {
                let _ = reply.send(self.album(&id).await);
            }
            Cmd::Releases(id, most, reply) => {
                let _ = reply.send(self.releases(&id, most).await);
            }
            Cmd::Radio(uri, reply) => {
                let _ = reply.send(self.radio(&uri).await);
            }
            Cmd::Yt(number, ev) => self.youtube_event(number, ev),
            Cmd::Overdue(n, _) if self.waiting != Some(n) || n != self.loads.load(Ordering::SeqCst) => {}
            Cmd::Overdue(_, last) => {
                // (A song that failed meanwhile has said why already.)
                let track = {
                    let s = self.state.locked();
                    s.current().filter(|_| s.loading && !s.failed).cloned()
                };
                let Some(track) = track else { return };
                let why = match self.youtube_source(&track) {
                    Some(_) => youtube::why_slow(),
                    None => "Spotify is slow to start this song".to_owned(),
                };
                if !last {
                    self.state.locked().slow = Some(why);
                } else {
                    // Stopped for good (a download still trying is let go of), so the
                    // song can be played again afresh, or another version picked.
                    crate::trace(&format!("player: gave up on {} after {} s: {why}", track.uri, LIMIT.as_secs()));
                    self.waiting = None;
                    self.yt = None;
                    if let Some(p) = &self.player {
                        p.stop();
                    }
                    self.fail(format!("{why}, so noobify stopped waiting. Play it again, or right-click it for Wrong version?"));
                }
                (self.notify)();
            }
            // Meant for a song since replaced (or started over).
            Cmd::Seek(n, _) if n != self.loads.load(Ordering::SeqCst) => {}
            Cmd::Play | Cmd::Pause | Cmd::Seek(..) => {
                if let Some((_, yt)) = &self.yt {
                    match cmd {
                        Cmd::Seek(_, ms) => yt.seek(ms),
                        other => yt.pause(matches!(other, Cmd::Pause)),
                    }
                    return;
                }
                match (self.connect().await, cmd) {
                    (Err(e), _) => self.fail(e),
                    (Ok(p), Cmd::Play) => p.play(),
                    (Ok(p), Cmd::Pause) => p.pause(),
                    (Ok(p), Cmd::Seek(_, ms)) => p.seek(ms),
                    _ => {}
                }
            }
        }
    }

    /// Starts the current queue entry, from Spotify or YouTube.
    async fn load(&mut self) {
        started_now();
        self.yt = None;
        let Some(track) = self.state.locked().current().cloned() else { return };
        {
            let mut s = self.state.locked();
            s.loading = true;
            s.ended = false;
            s.error = None;
            s.failed = false;
            s.slow = None;
            s.set_pos(0);
        }
        let n = self.loads.load(Ordering::SeqCst);
        // A song of someone's own file, in a listening party: the same song as found
        // here plays, in its place in the queue (see `along::look_for`), once looked for.
        let mut track = track;
        if crate::along::is_private(&track.uri) {
            match crate::along::found(&track) {
                None => {
                    let (tx, loads) = (self.tx.clone(), self.loads.clone());
                    std::thread::spawn(move || {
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
                    self.fail(format!("Can't play {}: no copy of it was found on this PC or online", track.name));
                    return;
                }
            }
        }
        // However the song comes, it either starts, fails with why, or is given up on
        // at the limit, saying why: a song never just loads for ever.
        self.waiting = Some(n);
        let tx = self.tx.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SLOW).await;
            if tx.send(Cmd::Overdue(n, false)).is_ok() {
                tokio::time::sleep(LIMIT - SLOW).await;
                let _ = tx.send(Cmd::Overdue(n, true));
            }
        });
        // Spotify songs also go to YouTube once Spotify has refused this app the audio.
        // A song whose music video is shown with its own sound plays that.
        let voice = crate::video::voice(&track);
        self.state.locked().voice = voice.as_ref().map(|(id, ms)| (track.uri.clone(), id.clone(), *ms));
        let mut source = match voice {
            Some((id, ms)) => {
                crate::trace(&format!("audio: the music video's own sound, {id} ({ms} ms)"));
                Some(youtube::Source::Video(id, None))
            }
            None => self.youtube_source(&track),
        };
        // While YouTube limits noobify, a song that would have to come from it plays
        // its stand-in: Spotify's through Spotify, a file here where it is. (One from
        // SoundCloud comes through the bank under the song's own name: see `ensure`.)
        let stand = source.as_ref().filter(|_| !youtube::is_banked(&track)).and_then(|_| crate::standin::ready(&track)).filter(|s| !matches!(s, crate::standin::StandIn::SoundCloud(_)));
        crate::standin::playing(&track.uri, stand.as_ref());
        let mut spotify_uri = None;
        match &stand {
            Some(crate::standin::StandIn::Spotify(uri)) => (source, spotify_uri) = (None, Some(uri.clone())),
            Some(crate::standin::StandIn::Local(uri)) => source = crate::local::path(uri).map(youtube::Source::File),
            _ => {}
        }
        if let Some(stand) = &stand {
            crate::trace(&format!("audio: {} plays from its stand-in, {}", track.uri, stand.uri()));
        }
        // In a listening party a new song is got ready and held at its start, so that
        // everyone in it starts it together (see `along::hold_start`).
        let held = crate::along::hold_start(&track.uri);
        if let Some(source) = source {
            if let Some(p) = &self.player {
                p.stop();
            }
            self.yt_count += 1;
            // Its music video, when shown, is on its way with the sound, which waits a
            // moment for its first pictures (see `video::starting`).
            let wake = self.notify.clone();
            let coming = crate::video::starting(&track, self.state.locked().voiced().is_some(), move || wake());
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
            self.ahead(&track);
            return;
        }
        match (self.connect().await, SpotifyUri::from_uri(spotify_uri.as_deref().unwrap_or(&track.uri))) {
            (Ok(player), Ok(uri)) => {
                self.spotify_loads += 1;
                player.load(uri, !held, 0);
            }
            (Err(e), _) => self.fail(e),
            (_, Err(e)) => self.fail(format!("Cannot play this track: {e}")),
        }
    }

    /// Fetches the next few songs into the bank as `track` plays, so they start without
    /// a wait. Two: enough to start each next song at once, without asking YouTube for
    /// songs that may well be skipped.
    fn ahead(&self, track: &Track) {
        let next = self.coming(2);
        youtube::ahead(self.source_now(track).as_ref(), next.iter().filter_map(|t| self.source_now(t)).collect());
        // (While YouTube refuses this computer, stand-ins for the songs to come are
        // looked for: see `State::wanted_stand_ins`.)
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
        match crate::video::voice(track) {
            Some((id, _)) => Some(youtube::Source::Video(id, None)),
            None => self.youtube_source(track),
        }
    }

    /// Where to get this track's audio from YouTube, or `None` for Spotify's own
    /// streaming. Spotify songs go to YouTube once Spotify has refused this app the audio.
    fn youtube_source(&self, track: &Track) -> Option<youtube::Source> {
        SPOTIFY_STREAMS.store(self.session.is_some() && !self.refused && !self.free(), Ordering::Relaxed);
        youtube::source_for(track, self.refused || self.free())
    }

    /// Whether the account is a free one: Spotify streams its audio to Premium only, so
    /// its songs go to YouTube from the start rather than after a refusal. (librespot
    /// itself ended the process for these accounts; see vendor/librespot-core.)
    fn free(&self) -> bool {
        self.session.as_ref().and_then(|s| s.get_user_attribute("type")).is_some_and(|t| t != "premium")
    }

    fn youtube_event(&mut self, number: u64, ev: youtube::Event) {
        if self.yt.as_ref().is_none_or(|(n, _)| *n != number) {
            return; // from a video that was already replaced
        }
        let state = self.state.clone();
        let mut s = state.locked();
        match ev {
            youtube::Event::Playing(ms) => {
                (s.playing, s.loading, s.slow) = (true, false, None);
                self.waiting = None;
                s.set_pos(ms);
                // A song started from a cover comes without its length: the audio
                // itself says how long it is, as soon as enough of it is here.
                if let Some(track) = s.current().filter(|t| t.duration_ms == 0).cloned() {
                    let (state, notify) = (self.state.clone(), self.notify.clone());
                    std::thread::spawn(move || {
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
                    std::thread::spawn(move || {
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
            youtube::Event::Paused(ms) => {
                s.playing = false;
                s.set_pos(ms);
                // Paused before it started: held at its start for a listening party, and
                // ready (still getting ready, as far as the screen goes, till it starts).
                if s.loading
                    && let Some(t) = s.current()
                {
                    crate::along::primed(&t.uri);
                }
            }
            youtube::Event::Ended => {
                if s.advance(true) {
                    load_current(&self.tx, &self.loads);
                } else {
                    (s.playing, s.loading, s.ended) = (false, false, true);
                    s.set_pos(0);
                }
            }
            youtube::Event::Failed(e) => {
                (s.playing, s.loading, s.error, s.failed, s.slow) = (false, false, Some(e), true, None);
                self.waiting = None;
                drop(s);
                self.yt = None;
            }
        }
    }

    /// When the song now starting is the last one queued, adds a few similar songs
    /// behind it so the music carries on (and they can be fetched ahead of time).
    async fn top_up(&mut self) {
        const ADD: usize = 10;
        let cur = {
            let s = self.state.locked();
            if s.repeat != Repeat::Off || !s.coming(1).is_empty() {
                return;
            }
            s.current().cloned()
        };
        // Not while listening along: the friend's next song comes instead.
        let Some(cur) = cur.filter(|_| crate::config::load().autoplay && crate::along::following().is_none()) else { return };
        // Only if that song is still the one playing when the answer arrives.
        let playing = cur.uri.clone();
        let add = move |state: &Mutex<State>, found: Vec<Track>| {
            let mut s = state.locked();
            if s.current().is_some_and(|t| t.uri == playing) {
                // (Each counts as itself, not as the list that ran out: see `jump`.)
                let fresh: Vec<Track> = found.into_iter().filter(|t| !s.queue.iter().any(|q| q.uri == t.uri) && !crate::dig::unwanted(t)).take(ADD).map(|t| Track { from: None, ..t }).collect();
                s.auto.extend(fresh.iter().map(|t| t.uri.clone()));
                s.append(fresh);
            }
        };
        // Spotify's station for its own songs; it can answer with nothing, and a song
        // of the listener's own has none, so the catalogue's neighbours carry on either
        // way (see `dig::radio`).
        let spotify = if cur.uri.starts_with("spotify:track:") { self.radio(&cur.uri).await.unwrap_or_default() } else { Vec::new() };
        // YouTube's answer takes a few seconds; the player must stay responsive.
        let (state, notify) = (self.state.clone(), self.notify.clone());
        std::thread::spawn(move || {
            let similar = if youtube::is_track(&cur.uri) { crate::dig::similar(&cur) } else { spotify };
            add(&state, crate::dig::radio(&cur, similar));
            notify();
        });
    }

    /// The session, and an artist as it describes one.
    async fn told(&mut self, id: &str) -> Result<(Session, librespot_metadata::Artist), String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let uri = SpotifyUri::from_uri(&format!("spotify:artist:{id}")).map_err(|e| e.to_string())?;
        let artist = librespot_metadata::Artist::get(&session, &uri).await.map_err(|e| e.to_string())?;
        Ok((session, artist))
    }

    /// An artist read through the playback session: the picture, the most played songs
    /// and every release by id (Spotify's Web API no longer gives these to apps like
    /// this one). The releases are only listed here; `albums` looks them up.
    async fn artist(&mut self, id: &str) -> Result<Artist, String> {
        use librespot_metadata::artist::ActivityPeriod;
        let (session, artist) = self.told(id).await?;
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
    async fn similar(&mut self, id: &str, named: Vec<(String, String)>) -> Result<Vec<Card>, String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
        let mut similar = named;
        if similar.is_empty() {
            for t in self.radio(&format!("spotify:artist:{id}")).await.unwrap_or_default() {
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
    async fn albums(&mut self, ids: &[String], by: bool) -> Result<Vec<Card>, String> {
        use librespot_metadata::album::AlbumType;
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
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
                Some((i, Card { id, name: album.name.clone(), sub, art: Some(format!("https://i.scdn.co/image/{}", cover.id.to_base16().ok()?)), date, by, added: 0 }))
            });
        }
        let mut cards: Vec<(usize, Card)> = jobs.join_all().await.into_iter().flatten().collect();
        cards.sort_by_key(|c| c.0);
        Ok(cards.into_iter().map(|c| c.1).collect())
    }

    /// An artist's latest albums and singles (`most` of each), newest first, each
    /// saying who made it.
    async fn releases(&mut self, id: &str, most: usize) -> Result<Vec<Card>, String> {
        let (_, artist) = self.told(id).await?;
        let ids: Vec<String> = [&artist.albums, &artist.singles].into_iter().flat_map(|group| listed(group).into_iter().take(most)).collect();
        let mut cards = self.albums(&ids, true).await?;
        cards.sort_by(|a, b| b.date.cmp(&a.date));
        cards.dedup_by(|a, b| a.id == b.id);
        Ok(cards)
    }

    /// An album and its songs through the playback session, for when the Web API refuses.
    async fn album(&mut self, id: &str) -> Result<Album, String> {
        use librespot_metadata::Metadata;
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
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
        };
        Ok(Album { card, tracks })
    }

    async fn radio(&mut self, uri: &str) -> Result<Vec<Track>, String> {
        self.connect().await?;
        let session = self.session.clone().ok_or("Not connected to Spotify")?;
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
                })
            })
            .collect())
    }

    fn event(&mut self, ev: PlayerEvent) {
        let Some(player) = self.player.clone() else { return };
        // (Heard even while a video plays, so the count stays true.)
        if let PlayerEvent::PlayRequestIdChanged { play_request_id } = ev {
            self.spotify_heard = (self.spotify_heard.0 + 1, Some(play_request_id));
            return;
        }
        if self.yt.is_some() {
            return; // Spotify is idle while a YouTube video plays
        }
        let request = match &ev {
            PlayerEvent::PositionChanged { play_request_id, .. } => Some(*play_request_id),
            ev => ev.get_play_request_id(),
        };
        if request.is_some() && (self.spotify_heard.0 != self.spotify_loads || request != self.spotify_heard.1) {
            return; // from a song since replaced, or before the newest was taken up
        }
        let mut s = self.state.locked();
        match ev {
            PlayerEvent::Loading { .. } => s.loading = true,
            PlayerEvent::Playing { position_ms, .. } => {
                s.playing = true;
                (s.loading, s.slow, self.waiting) = (false, None, None);
                s.set_pos(position_ms);
            }
            PlayerEvent::Paused { position_ms, .. } => {
                s.playing = false;
                // (Held at its start for a listening party: ready, and getting ready still
                // as far as the screen goes, till it starts. See `along::hold_start`.)
                let held = s.loading && s.current().is_some_and(|t| crate::along::primed(&t.uri));
                (s.loading, s.slow, self.waiting) = (held, None, None);
                s.set_pos(position_ms);
            }
            PlayerEvent::Seeked { position_ms, .. }
            | PlayerEvent::PositionCorrection { position_ms, .. }
            | PlayerEvent::PositionChanged { position_ms, .. } => s.set_pos(position_ms),
            PlayerEvent::Stopped { .. } => s.playing = false,
            PlayerEvent::TrackChanged { audio_item } => {
                // Radio tracks arrive without a length.
                if let Some(t) = s.index.and_then(|i| s.queue.get_mut(i)).filter(|t| t.uri == audio_item.uri) {
                    t.duration_ms = audio_item.duration_ms;
                }
            }
            PlayerEvent::TimeToPreloadNextTrack { .. } => {
                if s.repeat != Repeat::Track {
                    let next = s.coming(1).first().and_then(|t| SpotifyUri::from_uri(&t.uri).ok());
                    if let Some(uri) = next {
                        player.preload(uri);
                    }
                }
            }
            PlayerEvent::Unavailable { .. } if self.api.is_some() => {
                // Spotify would not hand this app the audio: find it elsewhere.
                self.refused = true;
                load_current(&self.tx, &self.loads);
            }
            PlayerEvent::EndOfTrack { .. } | PlayerEvent::Unavailable { .. } => {
                let unavailable = matches!(ev, PlayerEvent::Unavailable { .. });
                let name = s.current().map(|t| t.name.clone()).unwrap_or_default();
                let more = s.advance(!unavailable);
                drop(s);
                if more {
                    load_current(&self.tx, &self.loads);
                } else {
                    let mut s = self.state.locked();
                    s.playing = false;
                    s.loading = false;
                    s.ended = true;
                    s.set_pos(0);
                }
                if unavailable {
                    let mut s = self.state.locked();
                    s.error = Some(format!("\"{name}\" is not available to play"));
                    // (Nothing came on in its place: it is the song now, unplayed.)
                    s.failed |= !more;
                }
            }
            _ => {}
        }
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
        std::thread::spawn(|| {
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
#[cfg(windows)]
static HOTKEY_PLAYER: Mutex<Option<(PlayerHandle, Box<dyn Fn() + Send>)>> = Mutex::new(None);
/// The thread holding the keys, to tell when Settings change.
#[cfg(windows)]
static HOTKEY_THREAD: AtomicU32 = AtomicU32::new(0);
/// The shortcuts that work anywhere which another program already holds, as shown.
pub static TAKEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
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
#[cfg(windows)]
pub fn drive(act: impl FnOnce(&PlayerHandle)) {
    if let Some((player, woke)) = HOTKEY_PLAYER.locked().as_ref() {
        act(player);
        woke();
    }
}

/// The gain for a volume slider at `v` (0 to 1), the same for every source. Squared, as
/// before, the bottom third was all but silent (10% was 40 dB down); to the power 1.5
/// it is 30 dB down there and 9 dB at half, closer to how Spotify's slider feels.
pub fn loudness(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.5)
}

/// Settings changed which keys noobify holds: take them again, at once.
pub fn hotkeys_changed() {
    KEYS_GEN.fetch_add(1, Ordering::Relaxed);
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
}

/// Holds the media keys and `keys::GLOBAL` as Settings say, and carries them out.
#[cfg(windows)]
fn hotkeys() {
    use crate::keys::{Anywhere, GLOBAL};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP};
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
        let mut taken = Vec::new();
        if cfg.global_keys {
            for (n, g) in GLOBAL.iter().enumerate() {
                let mods = MOD_CONTROL | MOD_ALT | if g.repeat { 0 } else { MOD_NOREPEAT };
                if RegisterHotKey(std::ptr::null_mut(), (MEDIA.len() + n) as i32 + 1, mods, g.vk as u32) == 0 {
                    taken.push(g.keys);
                }
            }
        }
        *TAKEN.lock().unwrap() = taken;
    };
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // The thread's message queue, made before anyone is told where to post.
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        HOTKEY_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        take();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_APP {
                take();
                continue;
            }
            if msg.message != WM_HOTKEY {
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
                    None => {}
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

#[cfg(test)]
mod tests {
    use super::*;

    fn state(n: usize) -> State {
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
            ended: false,
            pos_ms: 0,
            pos_at: Instant::now(),
            order: Vec::new(),
            at: 0,
            rng: 0x9e3779b97f4a7c15,
            auto: Default::default(),
            mine: Default::default(),
            voice: None,
        }
    }

    fn song(uri: &str) -> Track {
        Track { uri: uri.into(), ..Default::default() }
    }

    fn up_next(s: &State) -> Vec<String> {
        s.coming(20).into_iter().map(|t| t.uri).collect()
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
}
