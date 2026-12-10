//! What played in a listening party while this noobify was in it, kept here and
//! nowhere else: each song, who in the party picked it, when it played and how long it
//! was heard here. Nothing of it goes to the relay or to anyone.
//!
//! A stretch begins once someone else is in the party with this noobify, or as soon as
//! its own party is started (a host alone has a recap too: of what played, if a song was
//! heard; see `Log::end`), and ends when this noobify is out of it, however
//! that came about: the party ended, it left (the host too, handing it on), noobify
//! closed, or its connection to the room was gone for good. What it was is then a recap
//! (see `Recap`), shown at once, with the party's mix to save as a playlist if wanted.
//! Someone who came in late has theirs from when they came; one back in the same party
//! within `REJOIN` of being out of it carries on the stretch they had.
//!
//! The stretch is written down as it goes (`party-now.json`, beside the settings), so a
//! crash or a closed noobify still has its recap, on the next start. The last few
//! recaps are kept too (`parties.json`), for the party's view to show again.

use crate::api::Track;
use crate::genres::Genres;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

/// Back in the same party within this long (ms), it is the same stretch.
pub const REJOIN: u64 = 120_000;
/// A song heard less than this (ms) was skipped, not played: not in the mix, unless it
/// was the last one.
pub const SKIPPED: u64 = 30_000;
/// How many recaps are kept.
pub const KEPT: usize = 5;
/// The longest step (ms) counted as heard between two looks: a PC that slept between
/// them heard nothing meanwhile.
const LONGEST_STEP: u64 = 5_000;
/// How often (ms) the stretch is written down while nothing else about it changes.
const SAVE_EVERY: u64 = 10_000;

/// One song as it played in the party, here.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Play {
    /// The song as the room names it: the same song played again has the same.
    pub key: String,
    /// The song as the party knows it (its title, artist and cover).
    pub track: Track,
    /// What goes in the party's mix for it: the song as it played here (a file of
    /// someone's found here as a file or record of this PC's own), or `None` for a file
    /// of someone's that nothing here stood for.
    pub mix: Option<Track>,
    /// Who in the party picked it, by their id in it (see `along::Member`).
    pub by: String,
    /// When it began playing here (ms since 1970), and how long it was heard (ms).
    pub at: u64,
    pub heard: u64,
}

/// One stretch of a party, as this noobify was in it.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stretch {
    /// The party, as Discord's party id names it (never the room itself, which lets
    /// anyone in: see `along::party_id`).
    pub room: String,
    /// This noobify's id in the party, and whether it was the host.
    pub me: String,
    pub hosted: bool,
    /// The host's name, as last seen.
    pub host: String,
    /// Who the host was, as last seen (empty in a recap kept before people were kept by
    /// who they are: its host is `along::HOST`).
    pub host_id: String,
    /// Everyone named in it at any time, by their id in it, with the name they last had,
    /// in the order they were first seen.
    ///
    /// Ids, here and in plays, reactions and pictures, are who each one is in the party
    /// (`along::who_of`), the same whatever its role or connection: the host that hands
    /// it on and comes back as a member is one person, and so is this noobify. (Recaps
    /// kept before, and people on older noobifys, go by their id in the party then:
    /// `along::HOST` for its host.)
    pub people: Vec<(String, String)>,
    /// The most there were at once that weren't named (older noobifys).
    pub unnamed: usize,
    /// The party's own name, as last seen (see `along::room_name`): kept as it goes, so
    /// the recap has it however the party ends.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When it began and when this noobify was last seen in it (ms since 1970).
    pub start: u64,
    pub last: u64,
    pub plays: Vec<Play>,
    /// The reactions seen in it (sent by anyone, this noobify too), counted by who sent
    /// them, which, and the song they landed on (the one they were sent on: see
    /// `Log::react_at`): one entry for each, not one for each sent, and `MOST_REACTED`
    /// entries at most.
    pub reactions: Vec<Reacted>,
    /// Whether its reactions were kept: a recap from before they were has none, which
    /// isn't the same as nobody reacting.
    pub reacts_kept: bool,
    /// The others' pictures as last seen in it (small JPEGs, as text: see
    /// `along::base64`), by their id in it, for its recap once the party is gone.
    pub faces: Vec<(String, String)>,
    /// How long each one was in it (ms), by their id in it, this noobify too: all the
    /// time they were seen in it, however often they left and came back. Empty in a
    /// recap kept before it was counted.
    pub time_in: Vec<(String, u64)>,
    /// The songs liked in it while they played or after (saved to someone's library):
    /// (the song's key, see `Play::key`; who liked it, by their id in it), each once.
    pub likes: Vec<(String, String)>,
    /// When its reactions came: (the `BEAT` since `start` they came in, how many).
    pub beats: Vec<(u32, u32)>,
}

/// How long (ms) each of `Stretch::beats` is.
pub const BEAT: u64 = 10_000;
/// The most likes and beats a stretch keeps.
const MOST_LIKES: usize = 500;
const MOST_BEATS: usize = 2000;

/// Reactions of one kind one person sent while one song played.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reacted {
    /// Which of `Stretch::plays` it landed on.
    pub play: usize,
    /// Who sent them, by their id in the party (empty: someone the relay couldn't name).
    pub from: String,
    /// Which, by the word the room knows it by (see `reactions::KINDS`).
    pub emoji: String,
    pub n: u32,
}

/// The most reaction entries a stretch keeps (each a song, a sender and an emoji, with
/// a count): past it, only the counts of those already there go up.
pub const MOST_REACTED: usize = 3000;

/// Someone in a party, as its recap shows them: their id, and their name ("You" for
/// this noobify).
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub id: String,
    pub name: String,
}

/// A stretch that ended: what the recap card shows.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recap {
    pub stretch: Stretch,
    /// The party's own name, when it had one (see `along::room_name`).
    pub name: Option<String>,
    /// Whether its mix was saved as a playlist. Until it is, the recap still offers it.
    pub saved: bool,
}

/// What this noobify sees of the party it is in, each second.
#[derive(Clone, Default)]
pub struct Seen {
    pub room: String,
    pub me: String,
    pub hosting: bool,
    pub host: String,
    /// Who the host is (see `Stretch::people`).
    pub host_id: String,
    pub people: Vec<(String, String)>,
    pub unnamed: usize,
    /// The party's own name, if it has one.
    pub name: Option<String>,
    /// The others' pictures, by their id in it, as this noobify has them now.
    pub faces: Vec<(String, std::sync::Arc<Vec<u8>>)>,
    /// How many others are in it now.
    pub others: usize,
    pub song: Option<Song>,
    pub playing: bool,
}

/// The party's song playing here.
#[derive(Clone, Default)]
pub struct Song {
    pub key: String,
    pub track: Track,
    pub mix: Option<Track>,
    pub by: String,
}

/// What a step of the log came to.
#[derive(Debug, PartialEq)]
pub enum Step {
    Nothing,
    /// The stretch changed: worth writing down now.
    Changed,
    /// The stretch ended: its recap is the newest of `past`.
    Ended,
    /// A stretch ended just before was taken up again (back within `REJOIN`): its recap
    /// is no longer one.
    Resumed,
}

/// The stretch going on, and the recaps of those before, the newest first.
#[derive(Default, Serialize, Deserialize)]
pub struct Log {
    pub now: Option<Stretch>,
    pub past: Vec<Recap>,
    /// Reactions seen before the stretch or their song was noted (that is at the next
    /// look, up to a second on): kept for it, by when they came (ms since 1970).
    #[serde(skip)]
    early: Vec<Early>,
}

/// A reaction waiting for its stretch's song to be noted (see `Log::early`).
#[derive(Clone, Debug, PartialEq)]
struct Early {
    from: String,
    emoji: String,
    n: u32,
    at: u64,
    /// The song it was sent on (`None`: an older noobify's, for whatever song plays).
    song: Option<String>,
}

/// How long a reaction waits for its stretch, or the song it was sent on, to be noted:
/// past it, it came before this noobify was in the party (or as it left), and is for no
/// song of its stretch.
const EARLY_WAIT: u64 = 5000;

impl Log {
    /// One look at the party (`None`: not in one) at `at` (ms since 1970).
    pub fn step(&mut self, seen: Option<&Seen>, at: u64) -> Step {
        let mut step = Step::Nothing;
        // Out of it, or in another party now: the stretch is over.
        if self.now.as_ref().is_some_and(|now| seen.is_none_or(|s| s.room != now.room)) {
            // (Only a host alone, nothing heard: no recap, nothing to tell.)
            step = if self.end() { Step::Ended } else { Step::Changed };
        }
        let Some(s) = seen else { return step };
        if self.now.is_none() {
            // In someone else's party only once someone is in it; its own, from the start.
            if s.others == 0 && !s.hosting {
                return step;
            }
            match self.past.first().filter(|r| step == Step::Nothing && r.stretch.room == s.room && at.saturating_sub(r.stretch.last) <= REJOIN) {
                Some(_) => {
                    self.now = Some(self.past.remove(0).stretch);
                    step = Step::Resumed;
                }
                None => {
                    self.now = Some(Stretch { room: s.room.clone(), me: s.me.clone(), hosted: s.hosting, start: at, last: at, reacts_kept: true, ..Default::default() });
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        let now = self.now.as_mut().expect("a stretch");
        let dt = at.saturating_sub(now.last).min(LONGEST_STEP);
        now.last = at;
        // This noobify is one person all through: should it go by another id now (a
        // stretch begun by a noobify before this one kept people by who they are), what
        // was its is still its.
        if !now.me.is_empty() && !s.me.is_empty() && now.me != s.me {
            let (was, is) = (std::mem::take(&mut now.me), s.me.clone());
            now.rename(&was, &is);
        }
        now.me.clone_from(&s.me);
        // (Not known yet, back in a party a moment ago: as last seen meanwhile.)
        if !s.host.is_empty() {
            now.host.clone_from(&s.host);
        }
        if !s.host_id.is_empty() {
            now.host_id.clone_from(&s.host_id);
        }
        now.unnamed = now.unnamed.max(s.unnamed);
        // (Renamed along the way: the last name it had. Never taken away by a moment
        // that says none, on the way back in.)
        if s.name.is_some() {
            now.name.clone_from(&s.name);
        }
        for (id, name) in &s.people {
            match now.people.iter_mut().find(|(i, _)| i == id) {
                Some(p) => p.1.clone_from(name),
                None => {
                    now.people.push((id.clone(), name.clone()));
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        // Everyone in it now was in it since the last look, this noobify too.
        if dt > 0 {
            let mut here: Vec<&str> = s.people.iter().map(|(i, _)| i.as_str()).collect();
            if !s.me.is_empty() && !here.contains(&s.me.as_str()) {
                here.push(&s.me);
            }
            for id in here {
                match now.time_in.iter_mut().find(|(i, _)| i == id) {
                    Some(t) => t.1 += dt,
                    None => now.time_in.push((id.to_owned(), dt)),
                }
            }
        }
        // (Their pictures are kept for the recap: the party's go with it.)
        for (id, pic) in &s.faces {
            let text = crate::along::base64(pic);
            match now.faces.iter_mut().find(|(i, _)| i == id) {
                Some(f) if f.1 == text => {}
                Some(f) => f.1 = text,
                None => now.faces.push((id.clone(), text)),
            }
        }
        if let Some(song) = &s.song {
            match now.plays.last_mut().filter(|p| p.key == song.key) {
                Some(p) => {
                    if s.playing {
                        p.heard += dt;
                    }
                    // (What stands for it here may be found after it began.)
                    if p.mix.is_none() && song.mix.is_some() {
                        p.mix.clone_from(&song.mix);
                    }
                }
                None => {
                    now.plays.push(Play { key: song.key.clone(), track: song.track.clone(), mix: song.mix.clone(), by: song.by.clone(), at, heard: 0 });
                    if step == Step::Nothing {
                        step = Step::Changed;
                    }
                }
            }
        }
        step
    }

    /// `n` reactions `emoji` from `from` (their id in the party), seen now: on the song
    /// playing. True when kept (there is a stretch, with a song in it).
    pub fn react(&mut self, from: &str, emoji: &str, n: u32) -> bool {
        let Some(now) = self.now.as_mut() else { return false };
        let Some(play) = now.plays.len().checked_sub(1) else { return false };
        Self::kept(now, play, from, emoji, n)
    }

    /// `n` reactions `emoji` from `from`, seen at `at`, sent on `song` (the key of the
    /// song the sender heard as they sent them): on the latest play of that song in this
    /// stretch, wherever this noobify has got to since. One whose song isn't noted (yet)
    /// waits for it (see `early`), and is let go if it never is: it was sent before this
    /// noobify was in the party. Without a song (an older noobify's), on the song playing
    /// here, as `react`, waiting only for a stretch with a song in it. Whether the
    /// stretch changed.
    pub fn react_at(&mut self, from: &str, emoji: &str, n: u32, at: u64, song: Option<&str>) -> bool {
        let landed = match song {
            Some(key) => self.react_on(from, emoji, n, key),
            None => self.now.as_ref().is_some_and(|now| !now.plays.is_empty()).then(|| self.react(from, emoji, n)),
        };
        if let Some(changed) = landed {
            if changed {
                self.beat(at, n);
            }
            return changed;
        }
        if self.early.len() < 64 {
            self.early.push(Early { from: from.to_owned(), emoji: emoji.to_owned(), n, at, song: song.map(str::to_owned) });
        }
        false
    }

    /// `n` reactions on the latest play of the song `key` in the stretch; `None` when
    /// it has none (yet), else whether they were kept.
    fn react_on(&mut self, from: &str, emoji: &str, n: u32, key: &str) -> Option<bool> {
        let now = self.now.as_mut()?;
        let play = now.plays.iter().rposition(|p| p.key == key)?;
        Some(Self::kept(now, play, from, emoji, n))
    }

    /// The reactions waiting (see `early`) go where `react_at` would put them now, if
    /// they came no longer than `EARLY_WAIT` before; the rest wait on, and are let go
    /// once too old. Whether the stretch changed.
    fn take_early(&mut self, at: u64) -> bool {
        let early = std::mem::take(&mut self.early);
        let mut changed = false;
        for e in early {
            if at.saturating_sub(e.at) > EARLY_WAIT {
                continue;
            }
            let landed = match &e.song {
                Some(key) => self.react_on(&e.from, &e.emoji, e.n, key),
                None => self.now.as_ref().is_some_and(|now| !now.plays.is_empty()).then(|| self.react(&e.from, &e.emoji, e.n)),
            };
            match landed {
                Some(c) => {
                    if c {
                        self.beat(e.at, e.n);
                    }
                    changed |= c;
                }
                None => self.early.push(e),
            }
        }
        changed
    }

    /// `n` reactions kept, that came at `at`: counted in their beat (see `Stretch::beats`).
    fn beat(&mut self, at: u64, n: u32) {
        let Some(now) = self.now.as_mut() else { return };
        let slot = (at.saturating_sub(now.start) / BEAT).min(u32::MAX as u64) as u32;
        match now.beats.iter().position(|(b, _)| *b == slot) {
            Some(i) => now.beats[i].1 = now.beats[i].1.saturating_add(n),
            None if now.beats.len() < MOST_BEATS => now.beats.push((slot, n)),
            None => {}
        }
    }

    /// `from` (their id in the party) liked the song `key` (see `Play::key`): kept when
    /// it played in the stretch, once for each one. Whether the stretch changed.
    pub fn like(&mut self, from: &str, key: &str) -> bool {
        let Some(now) = self.now.as_mut() else { return false };
        if from.is_empty() || !now.plays.iter().any(|p| p.key == key) || now.likes.len() >= MOST_LIKES || now.likes.iter().any(|(k, f)| k == key && f == from) {
            return false;
        }
        now.likes.push((key.to_owned(), from.to_owned()));
        true
    }

    fn kept(now: &mut Stretch, play: usize, from: &str, emoji: &str, n: u32) -> bool {
        match now.reactions.iter().position(|r| r.play == play && r.from == from && r.emoji == emoji) {
            Some(i) => now.reactions[i].n = now.reactions[i].n.saturating_add(n),
            None if now.reactions.len() < MOST_REACTED => now.reactions.push(Reacted { play, from: from.to_owned(), emoji: emoji.to_owned(), n }),
            None => return false,
        }
        true
    }

    /// The stretch going on ends, its recap the newest.
    /// The stretch is over: kept as a recap, unless this noobify was alone in it all
    /// through and no song was heard past `SKIPPED` (a party started and ended, or
    /// opened by mistake). Whether it was kept.
    fn end(&mut self) -> bool {
        let Some(now) = self.now.take() else { return false };
        // (A stretch written before time in it was kept began with others in it.)
        let alone = !now.time_in.is_empty() && now.time_in.iter().all(|(id, _)| *id == now.me) && now.people.iter().all(|(id, _)| *id == now.me);
        if alone && now.plays.iter().all(|p| p.heard < SKIPPED) {
            return false;
        }
        let name = now.name.clone().or_else(crate::along::room_name);
        self.past.insert(0, Recap { stretch: now, name, saved: false });
        self.past.truncate(KEPT);
        true
    }
}

impl Stretch {
    /// Someone kept as `was` is `is`, everywhere in it.
    fn rename(&mut self, was: &str, is: &str) {
        for p in self.plays.iter_mut().filter(|p| p.by == was) {
            p.by = is.to_owned();
        }
        for r in self.reactions.iter_mut().filter(|r| r.from == was) {
            r.from = is.to_owned();
        }
        if self.host_id == was {
            self.host_id = is.to_owned();
        }
        for (key, from) in std::mem::take(&mut self.likes) {
            let from = if from == was { is.to_owned() } else { from };
            if !self.likes.iter().any(|(k, f)| *k == key && *f == from) {
                self.likes.push((key, from));
            }
        }
        if let Some(at) = self.time_in.iter().position(|(i, _)| i == was) {
            let (_, ms) = self.time_in.remove(at);
            match self.time_in.iter_mut().find(|(i, _)| i == is) {
                Some(t) => t.1 += ms,
                None => self.time_in.push((is.to_owned(), ms)),
            }
        }
        for list in [&mut self.people, &mut self.faces] {
            if list.iter().any(|(i, _)| i == is) {
                list.retain(|(i, _)| i != was);
            } else if let Some(p) = list.iter_mut().find(|(i, _)| i == was) {
                p.0 = is.to_owned();
            }
        }
    }

    /// The host's id in it (see `host_id`).
    fn host_key(&self) -> &str {
        if self.host_id.is_empty() { crate::along::HOST } else { &self.host_id }
    }

    /// The name of someone in it, by their id: "You" for this noobify.
    pub fn name_of(&self, id: &str) -> String {
        if id == self.me {
            return "You".to_owned();
        }
        if id == crate::along::HOST && !self.host.is_empty() {
            return self.host.clone();
        }
        self.people.iter().find(|(i, _)| i == id).map_or_else(|| "Someone".to_owned(), |(_, n)| n.clone())
    }

    /// Everyone else in it, by name: the host first.
    pub fn others(&self) -> Vec<String> {
        let host = self.people.iter().filter(|(i, _)| i == self.host_key());
        let rest = self.people.iter().filter(|(i, _)| i != self.host_key());
        let mut names: Vec<String> = Vec::new();
        for (_, name) in host.chain(rest).filter(|(i, _)| *i != self.me) {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        names
    }

    /// How many were in it, this noobify too.
    pub fn people_count(&self) -> usize {
        1 + self.others().len() + self.unnamed
    }

    /// How long this noobify was in it (ms).
    pub fn length(&self) -> u64 {
        self.last.saturating_sub(self.start)
    }


    /// Everyone in it, each once: the host first, then in the order they were first
    /// seen, this noobify ("You") among them.
    pub fn everyone(&self) -> Vec<Person> {
        let host = self.people.iter().filter(|(i, _)| i == self.host_key());
        let rest = self.people.iter().filter(|(i, _)| i != self.host_key());
        let mut all: Vec<Person> = Vec::new();
        for (id, _) in host.chain(rest) {
            let name = self.name_of(id);
            if !all.iter().any(|p| p.name == name) {
                all.push(Person { id: id.clone(), name });
            }
        }
        if !all.iter().any(|p| p.name == "You") {
            all.push(Person { id: self.me.clone(), name: "You".to_owned() });
        }
        all
    }

    /// How many reactions there were in all.
    pub fn reactions_total(&self) -> u64 {
        self.reactions.iter().map(|r| r.n as u64).sum()
    }

    /// Reactions as (emoji, how many), the most first, then the first sent: of the
    /// whole party, or of the plays `only` says.
    fn emoji_counts(&self, only: impl Fn(usize) -> bool) -> Vec<(String, u64)> {
        let mut all: Vec<(String, u64)> = Vec::new();
        for r in self.reactions.iter().filter(|r| only(r.play)) {
            match all.iter_mut().find(|(e, _)| *e == r.emoji) {
                Some(e) => e.1 += r.n as u64,
                None => all.push((r.emoji.clone(), r.n as u64)),
            }
        }
        all.retain(|(_, n)| *n > 0);
        all.sort_by(|a, b| b.1.cmp(&a.1));
        all
    }

    /// The reactions a play got, by emoji, the most first.
    pub fn reactions_on(&self, play: usize) -> Vec<(String, u64)> {
        self.emoji_counts(|p| p == play)
    }

    /// Someone's picture as it was last seen in the party, if they had one.
    pub fn face(&self, id: &str) -> Option<Vec<u8>> {
        self.faces.iter().find(|(i, _)| i == id).and_then(|(_, text)| crate::along::unbase64(text))
    }

    /// Whether play `i` counts in the recap's figures, picks, favourites and sound: heard
    /// `SKIPPED` or more, or the last one (cut off by the party's end, not skipped). As
    /// the mix leaves skips out, so do they: a song skipped in ten seconds isn't one of
    /// the night's songs, nor its artist one of its artists.
    pub fn counted(&self, i: usize) -> bool {
        self.plays.get(i).is_some_and(|p| p.heard >= SKIPPED) || (i + 1 == self.plays.len())
    }

    /// How many plays count (see `counted`).
    pub fn counted_len(&self) -> usize {
        (0..self.plays.len()).filter(|&i| self.counted(i)).count()
    }

    /// The party's mix: the songs in the order they played, each once, but for those
    /// skipped (heard under `SKIPPED`, the last one aside); and how many songs had to be
    /// left out, files of someone's that nothing here stood for.
    pub fn mix(&self) -> (Vec<Track>, usize) {
        let (mut songs, mut keys, mut left): (Vec<Track>, Vec<&str>, Vec<&str>) = Default::default();
        let last = self.plays.len().saturating_sub(1);
        for (i, p) in self.plays.iter().enumerate() {
            if (p.heard < SKIPPED && i != last) || keys.contains(&p.key.as_str()) {
                continue;
            }
            match &p.mix {
                Some(t) if !songs.iter().any(|s| s.uri == t.uri) => {
                    keys.push(&p.key);
                    left.retain(|k| *k != p.key);
                    songs.push(t.clone());
                }
                Some(_) => keys.push(&p.key),
                None if !left.contains(&p.key.as_str()) => left.push(&p.key),
                None => {}
            }
        }
        (songs, left.len())
    }
}

impl Recap {
    /// The name its mix is saved by: the party's own, or who it was with and when.
    pub fn mix_name(&self) -> String {
        if let Some(name) = self.name.as_ref().filter(|n| !n.trim().is_empty()) {
            return name.clone();
        }
        let day = crate::stats::day_of(self.stretch.start / 1000);
        let date = crate::stats::short_day(day, crate::stats::day_of(now_ms() / 1000));
        match with_names(&self.stretch.others()) {
            Some(names) => format!("Party with {names} \u{b7} {date}"),
            None => format!("Listening party \u{b7} {date}"),
        }
    }

    /// Which recap this is (they are told apart by when they began).
    pub fn id(&self) -> u64 {
        self.stretch.start
    }
}

/// "Ana", "Ana and Bo", "Ana, Bo and Cy", "Ana, Bo and 3 others".
pub fn with_names(names: &[String]) -> Option<String> {
    Some(match names {
        [] => return None,
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} and {} others", rest.len()),
    })
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

// ---- Kept on disk ----

fn now_file(dir: &Path) -> PathBuf {
    dir.join("party-now.json")
}

fn past_file(dir: &Path) -> PathBuf {
    dir.join("parties.json")
}

impl Log {
    /// The log as kept in `dir`. A stretch left there (noobify closed in a party, or
    /// crashed) ended when it was last written down: its recap is the newest, and
    /// `true` says so, to show it. `hold`: noobify was started again to go back into
    /// that party (an update, see `along::rejoin`): the stretch goes on meanwhile, not
    /// ended (and ends at the next look should that not come about).
    pub fn read(dir: &Path, hold: bool) -> (Log, bool) {
        let past = std::fs::read(past_file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut log = Log { now: None, past, early: Vec::new() };
        let left: Option<Stretch> = std::fs::read(now_file(dir)).ok().and_then(|b| serde_json::from_slice(&b).ok());
        if hold {
            log.now = left;
            return (log, false);
        }
        let mut ended = false;
        if let Some(left) = left {
            log.now = Some(left);
            ended = log.end();
            log.write_past(dir);
            let _ = std::fs::remove_file(now_file(dir));
        }
        (log, ended)
    }

    /// Writes down the stretch going on (or that there is none).
    pub fn write_now(&self, dir: &Path) {
        match &self.now {
            Some(now) => {
                let _ = std::fs::create_dir_all(dir);
                if let Ok(json) = serde_json::to_vec(now) {
                    let _ = crate::config::save(now_file(dir), json);
                }
            }
            None => drop(std::fs::remove_file(now_file(dir))),
        }
    }

    pub fn write_past(&self, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(json) = serde_json::to_vec(&self.past) {
            let _ = crate::config::save(past_file(dir), json);
        }
    }
}

// ---- This noobify's own log ----

struct Kept {
    log: Log,
    /// When the stretch going on was last written down.
    written: u64,
    /// The recap shown now, by its id.
    showing: Option<u64>,
    /// The invite to the party a recap is of, while that party may still be on (this
    /// noobify left it, others still in it): its recap offers it. Never written down.
    link: Option<(u64, String)>,
    /// The invite as last seen in the party, and whether others were in it then.
    last_link: Option<String>,
    others: bool,
    /// Kept only in memory (a test run's made-up recap).
    memory_only: bool,
    /// The stretch changed between looks (a reaction): written down at the next.
    dirty: bool,
}

static KEPT_LOG: Mutex<Option<Kept>> = Mutex::new(None);

/// The party ended, for everyone (not only this noobify left it): its recap offers no
/// invite to it.
static ENDED: AtomicBool = AtomicBool::new(false);

fn with_log<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    let mut kept = KEPT_LOG.lock().unwrap();
    let kept = kept.get_or_insert_with(|| {
        let (log, ended) = if cfg!(test) { (Log::default(), false) } else { Log::read(&crate::config::dir(), crate::along::rejoined()) };
        let showing = ended.then(|| log.past.first().map(Recap::id)).flatten();
        Kept { log, written: 0, showing, link: None, last_link: None, others: false, memory_only: cfg!(test), dirty: false }
    });
    f(kept)
}

/// noobify is closing: the stretch going on is written down as it is now, to be its
/// recap on the next start (not ended here: back in the party soon after, it carries on).
pub fn closing() {
    if let Some(k) = KEPT_LOG.lock().unwrap().as_ref().filter(|k| !k.memory_only && k.log.now.is_some()) {
        k.log.write_now(&crate::config::dir());
    }
}

/// The party this noobify is in ended for everyone (see `ENDED`).
pub fn party_ended() {
    ENDED.store(true, Ordering::Relaxed);
}

/// Looks at the party this noobify is in, each second (see `along::start`).
pub fn tick() {
    if crate::along::is_demo() {
        return;
    }
    let seen = seen();
    // On the way back into the party (see `along::rejoin`): its stretch waits, not ended.
    if seen.is_none() && crate::along::rejoining() {
        return;
    }
    let link = seen.as_ref().filter(|s| s.others > 0).and_then(|_| crate::discord::invite_link());
    let at = now_ms();
    let dir = crate::config::dir();
    let shown = with_log(|k| {
        let step = k.log.step(seen.as_ref(), at);
        if seen.is_some() {
            k.others = seen.as_ref().is_some_and(|s| s.others > 0);
            if link.is_some() {
                k.last_link = link;
            }
        }
        let write = !k.memory_only;
        match step {
            Step::Ended => {
                let id = k.log.past.first().map(Recap::id);
                let on = k.others && !ENDED.swap(false, Ordering::Relaxed);
                k.link = id.zip(k.last_link.take().filter(|_| on));
                k.showing = id;
                k.others = false;
                if write {
                    k.log.write_past(&dir);
                }
                // (Ended and joined another at once: that one is written down below.)
            }
            Step::Resumed => {
                if k.showing == k.log.now.as_ref().map(|n| n.start) {
                    k.showing = None;
                }
                k.link = None;
                ENDED.store(false, Ordering::Relaxed);
                if write {
                    k.log.write_past(&dir);
                }
            }
            Step::Changed | Step::Nothing => {}
        }
        // (Ended while this noobify had no stretch of it: nothing to tell.)
        if k.log.now.is_none() && step != Step::Ended {
            ENDED.store(false, Ordering::Relaxed);
        }
        if k.log.take_early(at) {
            k.dirty = true;
        }
        let due = step != Step::Nothing || std::mem::take(&mut k.dirty) || (k.log.now.is_some() && at.saturating_sub(k.written) >= SAVE_EVERY);
        if write && due {
            k.log.write_now(&dir);
            k.written = at;
        }
        step == Step::Ended
    });
    if shown {
        crate::remote::repaint();
    }
}

/// `n` reactions of kind `kind` (see `reactions::KINDS`) from `from` (their id in the
/// party), seen here now, sent on `song` (see `song_key`; `None` from an older noobify):
/// kept with that song (see `Log::react_at`), and written down at the next look.
pub fn reacted(from: &str, kind: usize, n: usize, song: Option<&str>) {
    let Some((emoji, _)) = crate::reactions::KINDS.get(kind) else { return };
    if n == 0 || crate::along::is_demo() {
        return;
    }
    // (Kept by who they are in the party, as everyone in it is: see `Stretch::people`.)
    let from = if from.is_empty() { String::new() } else { crate::along::who_of(from) };
    with_log(|k| {
        if k.log.react_at(&from, emoji, n.min(u32::MAX as usize) as u32, now_ms(), song) {
            k.dirty = true;
        }
    });
}

/// `from` (their id in the party) liked the song `key` (see `Play::key`), seen here now
/// (see `reactions::heard`): kept for the recap's "Saved by", and written down at the
/// next look.
pub fn liked(from: &str, key: &str) {
    if from.is_empty() || crate::along::is_demo() {
        return;
    }
    keep_like(&crate::along::who_of(from), key);
}

/// A like kept, from `who` (who they are in the party, see `Stretch::people`).
fn keep_like(who: &str, key: &str) {
    with_log(|k| {
        if k.log.like(who, key) {
            k.dirty = true;
        }
    });
}

/// `track` was liked here. While in a party, and the song played in it while this
/// noobify was there, it is kept for the recap, and the others in the party are told
/// (see `reactions::like`), for theirs: nothing else liked is said to anyone.
pub fn like_here(track: &Track) {
    if crate::along::is_demo() {
        return;
    }
    if crate::along::following().is_none() && !crate::along::started() {
        return;
    }
    let key = key_of(&crate::along::room_song(track));
    let played = with_log(|k| k.log.now.as_ref().is_some_and(|n| n.plays.iter().any(|p| p.key == key)));
    if key.is_empty() || !played {
        return;
    }
    keep_like(&crate::along::my_who(), &key);
    crate::reactions::like(&key);
}

/// The song playing here now, as the party's log names it (`Play::key`, as `seen` has
/// it): what a reaction sent now is sent on. `None` when nothing plays.
pub fn song_key() -> Option<String> {
    let player = crate::remote::player()?;
    let here = crate::lock(&player.state).current().cloned()?;
    Some(key_of(&crate::along::room_song(&here))).filter(|k| !k.is_empty())
}

/// A song's key in the log, from the song as the room names it (`along::room_song`).
fn key_of(room_song: &Track) -> String {
    room_song.uri.clone()
}

/// What this noobify sees of its party now (`None`: not in one).
fn seen() -> Option<Seen> {
    use crate::along;
    let following = along::following().is_some();
    if !following && !along::started() {
        return None;
    }
    let room = along::party_id(&along::room().door);
    let others = along::party_size().saturating_sub(1);
    let mut s = Seen { room, others, hosting: !following, ..Default::default() };
    // Everyone by who they are in the party (see `Stretch::people`), this noobify too.
    s.me = along::my_who();
    match along::party() {
        Some(p) => {
            s.host = p.host.name.clone();
            s.host_id = along::who_of(&p.host.id);
            s.people = std::iter::once(&p.host).chain(&p.members).filter(|m| !m.name.is_empty()).map(|m| (along::who_of(&m.id), m.name.clone())).collect();
            s.faces = std::iter::once(&p.host).chain(&p.members).filter(|m| m.id != p.me).filter_map(|m| Some((along::who_of(&m.id), along::face(&m.id)?))).collect();
            s.unnamed = p.unnamed;
            s.name = p.title.clone();
        }
        // (An older host says nothing of who is in its party. Nor has the room said
        // anything yet, on the way back into it: who is in it is as last seen.)
        None if others > 0 => {
            s.host = "Your friend".into();
            s.host_id = along::HOST.into();
            s.people = vec![(along::HOST.into(), s.host.clone())];
            s.unnamed = others.saturating_sub(1);
        }
        None => {}
    }
    let player = crate::remote::player()?;
    let st = crate::lock(&player.state);
    let here = st.current().cloned();
    s.playing = st.playing && !st.loading;
    drop(st);
    s.song = here.map(|t| {
        let room_song = along::room_song(&t);
        // A file of someone's: what stands for it here, if anything was found; a song
        // still under the room's name for it is unheard here.
        let mix = if along::is_private(&t.uri) { along::found(&t).flatten() } else { Some(t.clone()) };
        Song { key: key_of(&room_song), by: along::who_of(&along::picked_by(&t.uri)), track: room_song, mix }
    });
    Some(s)
}

/// For a test run: the stretch going on, and the newest recap, as who is in them (their
/// names, "You" for this noobify), how many plays each has, and whether the newest
/// recap offers its party's link.
#[cfg(feature = "e2e")]
pub fn e2e_status() -> serde_json::Value {
    with_log(|k| {
        let of = |s: &Stretch| serde_json::json!({ "people": s.everyone().into_iter().map(|p| p.name).collect::<Vec<_>>(), "plays": s.plays.len(), "host": s.host_key() == s.me || s.hosted });
        let last = k.log.past.first();
        serde_json::json!({
            "now": k.log.now.as_ref().map(of),
            "last": last.map(|r| of(&r.stretch)),
            "recaps": k.log.past.len(),
            "last_link": last.is_some_and(|r| k.link.as_ref().is_some_and(|(i, _)| *i == r.id())),
        })
    })
}

/// The recaps kept, the newest first.
pub fn past() -> Vec<Recap> {
    with_log(|k| k.log.past.clone())
}

/// The recap to show now, if any.
pub fn showing() -> Option<Recap> {
    with_log(|k| k.showing.and_then(|id| k.log.past.iter().find(|r| r.id() == id).cloned()))
}

/// Shows a recap kept (`None`: closes it).
pub fn show(id: Option<u64>) {
    with_log(|k| k.showing = id);
}

/// The invite to the party a recap is of, while it may still be on.
pub fn link(id: u64) -> Option<String> {
    with_log(|k| k.link.as_ref().filter(|(i, _)| *i == id).map(|(_, l)| l.clone()))
}

/// A recap's mix was saved as a playlist.
pub fn saved(id: u64) {
    with_log(|k| {
        if let Some(r) = k.log.past.iter_mut().find(|r| r.id() == id) {
            r.saved = true;
        }
        if !k.memory_only {
            k.log.write_past(&crate::config::dir());
        }
    });
}

/// `--party-recap [rich|small|old|crowd] [past|mix]`: a recap to look at, of a made-up
/// party, shown (and kept only in memory). `rich`: six people, over two hours and 30
/// songs in three sounds, reactions, likes and a song played twice; `small`: two people,
/// 25 minutes, six songs; `old`: one kept before reactions were (and pictures, and how
/// long each was in it); `crowd`: ten people with long names, songs without covers, you
/// alone at the end. `past` keeps it among the past ones without showing it.
pub fn demo_recap(songs: &[Track], how: &str, show: bool) {
    let recap = demo(songs, how, now_ms());
    let id = recap.id();
    with_log(|k| {
        k.memory_only = true;
        k.log.past.insert(0, recap);
        k.log.past.truncate(KEPT);
        if show {
            k.showing = Some(id);
            k.link = Some((id, format!("{}/demo", crate::along::site())));
        }
    });
}

/// The made-up recap's sounds, by the lead artist of the showcase's songs (see
/// `show_set`): (artist, style, broad genre). Made up for the picture, as the rest is.
const DEMO_SOUNDS: [(&str, &str, &str); 20] = [
    ("frank ocean", "Neo Soul", "Funk / Soul"),
    ("sza", "Neo Soul", "Funk / Soul"),
    ("daniel caesar", "Neo Soul", "Funk / Soul"),
    ("steve lacy", "Neo Soul", "Funk / Soul"),
    ("brent faiyaz", "Neo Soul", "Funk / Soul"),
    ("tame impala", "Psychedelic Rock", "Rock"),
    ("travis scott", "Trap", "Hip Hop"),
    ("playboi carti", "Trap", "Hip Hop"),
    ("lil uzi vert", "Trap", "Hip Hop"),
    ("ken carson", "Trap", "Hip Hop"),
    ("metro boomin", "Trap", "Hip Hop"),
    ("21 savage", "Trap", "Hip Hop"),
    ("destroy lonely", "Trap", "Hip Hop"),
    ("don toliver", "Trap", "Hip Hop"),
    ("kendrick lamar", "Conscious", "Hip Hop"),
    ("jid", "Conscious", "Hip Hop"),
    ("denzel curry", "Conscious", "Hip Hop"),
    ("baby keem", "Conscious", "Hip Hop"),
    ("mac miller", "Conscious", "Hip Hop"),
    ("tyler, the creator", "Conscious", "Hip Hop"),
];

/// The made-up recap's three sounds, in the order the night has them, and what a song
/// with no artist of `DEMO_SOUNDS` (the demo's own songs) is in each.
const DEMO_PHASES: [&str; 3] = ["Neo Soul", "Trap", "Conscious"];

fn demo_sound(t: &Track) -> Option<(&'static str, &'static str)> {
    let lead = crate::stats::first_artist(t).to_lowercase();
    DEMO_SOUNDS.iter().find(|(a, ..)| *a == lead).map(|(_, s, g)| (*s, *g))
}

/// The made-up recap's genres, as `Recap::genres` has a real one's: the showcase's songs
/// by `DEMO_SOUNDS`, the demo's own by where in the night they played; a few with none,
/// one only by its broad genre and one told from its artist.
fn demo_genres(s: &Stretch) -> Vec<Option<Genres>> {
    let n = s.plays.len().max(1);
    s.plays
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i % 9 == 4 {
                return None;
            }
            let (style, genre) = demo_sound(&p.track).unwrap_or_else(|| {
                let phase = (i * 3 / n).min(2);
                (DEMO_PHASES[phase], if phase == 0 { "Funk / Soul" } else { "Hip Hop" })
            });
            let weak = style == "Psychedelic Rock" || i % 11 == 7;
            Some(if i % 13 == 6 {
                Genres { styles: Vec::new(), genres: vec![(genre.to_owned(), 1.0)], basis: crate::genres::Basis::Release }
            } else if weak {
                Genres { styles: vec![(style.to_owned(), 0.6), ("Alternative Rock".to_owned(), 0.25)], genres: vec![(genre.to_owned(), 0.7), ("Rock".to_owned(), 0.3)], basis: crate::genres::Basis::Artist }
            } else {
                Genres { styles: vec![(style.to_owned(), 1.0)], genres: Vec::new(), basis: crate::genres::Basis::Release }
            })
        })
        .collect()
}

/// The made-up party's people (the host first), as people name themselves: made up,
/// never real people's (a showcase set's own come first, see `show_set`).
const DEMO_NAMES: [&str; 5] = ["jas \u{1f319}", "tobiii", "Wren", "M1LO", "noodle"];

/// When each was in the made-up night, by play (`from..to`; past the last play: to
/// the end): the host all of it, you from the second song, f1 away for three, f2 gone
/// before the halfway, f3 in late, f4 in after a few and out before the end.
const DEMO_IN: [(&str, usize, usize); 7] = [("host", 0, usize::MAX), ("me", 1, usize::MAX), ("f1", 0, 19), ("f1", 22, usize::MAX), ("f2", 0, 16), ("f3", 9, usize::MAX), ("f4", 3, 24)];

/// Who picked each song of the made-up night, each while in it (see `DEMO_IN`).
const DEMO_PICKS: [&str; 30] = [
    "host", "host", "f1", "me", "f2", "f1", "host", "f4", "f1", "f2", "me", "f3", "f2", "f1", "host", //
    "f2", "f3", "f1", "me", "host", "f3", "f4", "f1", "host", "f3", "me", "f1", "host", "f3", "f1",
];

/// The made-up recap `demo_recap` shows, ending at `end`.
pub(crate) fn demo(songs: &[Track], how: &str, end: u64) -> Recap {
    // (The showcase's friends and pictures, when a test run has them: see `show_set`.)
    let shown: Vec<(String, Option<Vec<u8>>)> = crate::show_set().map(|s| s.party.iter().map(|f| (f.name.clone(), crate::show_bytes(&f.picture).and_then(|b| crate::profile::shrunk(&b, u32::MAX)))).collect()).unwrap_or_default();
    let names: Vec<String> = match how {
        // (Long names, as some people's are, for the layout: within the 32 characters
        // a party keeps of one.)
        "crowd" => ["Sofía Valentina Ramírez-Ortega", "kenji", "lowkey.just.here.for.the.music", "Oluwaseun Adebayo-Williams", "dani \u{2661}", "xX_midnight_drives_Xx", "Nguyễn Thị Minh Anh", "Ines", "Jean-Baptiste Lefebvre-Moreau"].map(str::to_owned).to_vec(),
        "small" => vec![shown.first().map_or_else(|| DEMO_NAMES[0].to_owned(), |(n, _)| n.clone())],
        _ if shown.len() >= 5 => shown.iter().map(|(n, _)| n.clone()).collect(),
        _ => DEMO_NAMES.map(str::to_owned).to_vec(),
    };
    let ids: Vec<String> = std::iter::once("host".to_owned()).chain((1..names.len()).map(|i| format!("f{i}"))).collect();
    let mut people: Vec<(String, String)> = ids.iter().cloned().zip(names.iter().cloned()).collect();
    people.insert(1, ("me".to_owned(), "You".to_owned()));
    let faces = if how == "old" { Vec::new() } else { ids.iter().zip(&shown).filter_map(|(id, (_, pic))| Some((id.clone(), crate::along::base64(pic.as_ref()?)))).collect() };
    let count = songs.len().max(1);
    let song = |i: usize| songs.get(i % count).cloned().unwrap_or_else(|| Track { uri: format!("youtube:demo{i}"), name: format!("Song {i}"), artists: "Someone".into(), ..Default::default() });
    // A song's own length (s); the demo's own songs, a made-up one of 2 to 5 minutes.
    let whole = |i: usize| match song(i).duration_ms / 1000 {
        0 => 140 + (i as u64 * 53) % 150,
        s => u64::from(s),
    };
    // Which song each play is, who picked it, and how long it was heard (s).
    let (order, by, heard): (Vec<usize>, Vec<&str>, Vec<u64>) = match how {
        "small" => ((0..6).collect(), vec!["host", "me", "host", "me", "host", "me"], vec![250, 236, 262, 241, 228, 214]),
        "old" => ((0..8).collect(), vec!["host", "f1", "me", "host", "f2", "host", "f1", "host"], vec![200; 8]),
        "crowd" => ((0..14).collect(), (0..14).map(|i| ["host", "f1", "f2", "me", "f3", "f4", "f5", "f6", "f7", "f8"][i % 10]).collect(), (0..14).map(|i| if i == 5 { 20 } else { whole(i) }).collect()),
        _ => {
            // The night in three sounds, by the showcase's songs when there are some of
            // each (else the demo's own, in turn), a song of the third heard early, and
            // one of the second's played again at the end.
            let pool = |style: &str| (0..songs.len()).filter(|&i| demo_sound(&songs[i]).is_some_and(|(s, _)| s == style)).collect::<Vec<_>>();
            let pools: Vec<Vec<usize>> = DEMO_PHASES.iter().map(|s| pool(s)).collect();
            let order: Vec<usize> = if pools[0].len() >= 5 && pools[1].len() >= 12 && pools[2].len() >= 6 {
                let mut o: Vec<usize> = pools[0].iter().take(8).copied().collect();
                let trap: Vec<usize> = pools[1].iter().take(12).copied().collect();
                o.extend(&trap[..6]);
                o.push(pools[2][0]);
                o.extend(&trap[6..]);
                o.extend(pools[2].iter().skip(1).take(8));
                o.push(trap[trap.len() - 2]);
                o
            } else {
                (0..30).collect()
            };
            // Each picked by someone in the party by then (see `DEMO_IN`), some far more
            // than others.
            let by: Vec<&str> = (0..order.len()).map(|i| DEMO_PICKS[i % DEMO_PICKS.len()]).collect();
            // Most heard whole; two skipped early, one cut off halfway.
            let heard = order.iter().enumerate().map(|(i, &k)| match i { 10 => 24, 21 => 41, 17 => whole(k) / 2, _ => whole(k) }).collect();
            (order, by, heard)
        }
    };
    let length: u64 = heard.iter().sum::<u64>() * 1000 + heard.len() as u64 * 2000 + 60_000;
    let start = end - length;
    let mut at = start + 5_000;
    let plays: Vec<Play> = order
        .iter()
        .zip(by.iter().zip(&heard))
        .enumerate()
        .map(|(i, (&k, (by, secs)))| {
            let mut t = song(k);
            if how == "crowd" {
                t.art = None;
            }
            let mix = (i != 4).then(|| t.clone());
            let p = Play { key: format!("{}#{}", t.uri, k % count), track: t, mix, by: (*by).to_owned(), at, heard: secs * 1000 };
            at += secs * 1000 + 2000;
            p
        })
        .collect();
    let mut reactions = Vec::new();
    let mut beats: Vec<(u32, u32)> = Vec::new();
    let mut beat = |at: u64, n: u32| {
        let slot = ((at - start) / BEAT) as u32;
        match beats.iter_mut().find(|(b, _)| *b == slot) {
            Some(b) => b.1 += n,
            None => beats.push((slot, n)),
        }
    };
    let mut likes: Vec<(String, String)> = Vec::new();
    let mut time_in: Vec<(String, u64)> = Vec::new();
    match how {
        "small" => {
            for (play, from, emoji, n) in [(1, "host", "heart", 2), (3, "host", "fire", 3), (3, "me", "fire", 1), (4, "me", "laugh", 1)] {
                reactions.push(Reacted { play, from: from.into(), emoji: emoji.into(), n });
                beat(plays[play].at + 60_000, n);
            }
            time_in = vec![("host".into(), length), ("me".into(), length - 20_000)];
        }
        "old" => {}
        "crowd" => {
            // Some came late, some left early, one went and came back: all their time
            // in it, counted (the part of the night each missed, in hundredths).
            let missed = [0, 6, 47, 13, 71, 22, 34, 58, 9];
            time_in = ids.iter().enumerate().map(|(i, id)| (id.clone(), length * (100 - missed[i % missed.len()]) / 100)).collect();
            time_in.push(("me".to_owned(), length - 2 * 60_000));
        }
        _ => {
            let n_plays = plays.len();
            let here = |who: &str, play: usize| DEMO_IN.iter().any(|(w, from, to)| *w == who && (*from..*to).contains(&play));
            // Who reacts how much, and with what: one sends a lot, one hardly ever,
            // most now and then; more in the night's middle, none on a song skipped.
            let habits: [(&str, u64, u32, [&str; 3]); 6] = [
                ("host", 30, 2, ["headphones", "fire", "heart"]),
                ("me", 38, 2, ["heart", "fire", "hundred"]),
                ("f1", 55, 3, ["fire", "skull", "mindblown"]),
                ("f2", 48, 3, ["heart", "hundred", "fire"]),
                ("f3", 18, 1, ["mindblown", "fire", "headphones"]),
                // (One on an older noobify, which sends what it always did.)
                ("f4", 4, 1, ["laugh", "laugh", "laugh"]),
            ];
            for play in (0..n_plays).filter(|&p| plays[p].heard >= 60_000) {
                let loud = (n_plays / 4..n_plays * 3 / 5).contains(&play);
                for (k, (from, chance, most, words)) in habits.iter().enumerate() {
                    if !here(from, play) {
                        continue;
                    }
                    let roll = ((play as u64 * 7919 + k as u64 * 104_729 + 31).wrapping_mul(2_654_435_761) >> 9) % 100;
                    if roll < chance + if loud { 12 } else { 0 } {
                        let n = 1 + (roll as u32 * 7) % most;
                        reactions.push(Reacted { play, from: (*from).to_owned(), emoji: words[(play + k + roll as usize) % 3].to_owned(), n });
                        beat(plays[play].at + (roll * 1_900) % plays[play].heard.max(1), n);
                    }
                }
            }
            // The song of the night, picked by the one who loved it most: a burst of fire.
            let anthem = 12;
            if n_plays > anthem {
                for (from, emoji, n) in [("f2", "fire", 9u32), ("f1", "fire", 6), ("me", "fire", 3), ("host", "hundred", 2)] {
                    reactions.push(Reacted { play: anthem, from: from.into(), emoji: emoji.into(), n });
                    beat(plays[anthem].at + 70_000, n);
                }
            }
            // Saved here by some, while they were in it.
            for (key, who) in [(anthem, ["me", "f1", "f2"].as_slice()), (3, &["f4", "host"]), (20, &["f3", "me"]), (8, &["host"]), (26, &["f1"])] {
                for w in who.iter().filter(|w| key < n_plays && here(w, key)) {
                    likes.push((plays[key].key.clone(), (*w).to_owned()));
                }
            }
            // Their time in it: from the song they came in on to the one they left
            // before (one stepped away for a few songs).
            let edge = |play: usize| if play == 0 { start } else if play >= n_plays { end } else { plays[play].at };
            for id in ids.iter().map(String::as_str).chain(["me"]) {
                let ms = DEMO_IN.iter().filter(|(w, ..)| *w == id).map(|(_, from, to)| edge(*to).saturating_sub(edge(*from))).sum();
                time_in.push((id.to_owned(), ms));
            }
        }
    }
    let stretch = Stretch { room: "noobify-demo".into(), me: "me".into(), hosted: false, host: names[0].clone(), host_id: String::new(), people, unnamed: 0, name: None, start, last: end, plays, reactions, reacts_kept: how != "old", faces, time_in, likes, beats };
    Recap { stretch, name: None, saved: false }
}

// ---- What the recap tells of the night ----

/// A chapter of the night is at least about this long, and this many songs: shorter, a
/// change of sound is a moment of the one around it, not a chapter of its own.
pub const CHAPTER_MS: u64 = 18 * 60_000;
pub const CHAPTER_SONGS: usize = 4;
/// The most chapters a night is told in.
pub const MOST_CHAPTERS: usize = 4;
/// How many songs either side of one its sound is judged with.
const AROUND: usize = 2;

/// Plays `from..to` of a stretch, of one sound: its style (`None`: not known).
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub from: usize,
    pub to: usize,
    pub style: Option<String>,
}

/// The name most of `names` have, the first to get there on a tie, unless `keep` is
/// among those tied (the sound so far holds until another has more).
fn most_of<'a>(names: impl Iterator<Item = &'a str>, keep: Option<&str>) -> Option<String> {
    let mut count: Vec<(&str, usize)> = Vec::new();
    for n in names {
        match count.iter_mut().find(|(c, _)| *c == n) {
            Some(c) => c.1 += 1,
            None => count.push((n, 1)),
        }
    }
    let most = count.iter().map(|(_, n)| *n).max()?;
    if let Some(k) = keep.filter(|k| count.iter().any(|(c, n)| c == k && *n == most)) {
        return Some(k.to_owned());
    }
    count.into_iter().find(|(_, n)| *n == most).map(|(c, _)| c.to_owned())
}

/// The night split where its sound changed and held: each play's sound is the style
/// most of the songs around it have (`AROUND` either side; on a tie, the sound so far),
/// and a run of one sound is a chapter once it is `CHAPTER_SONGS` songs and `CHAPTER_MS`
/// long. A shorter one goes into the longer chapter beside it, and so does the shortest
/// while there are more than `MOST_CHAPTERS`; each is then named by the style most of
/// its own songs have, and two of one name side by side are one. With too few songs of
/// a known style (under four, or under half of them), it is one chapter of no style.
///
/// `bounds`: when each play began, then when the last ended (ms); `styles`: each play's
/// main style, when known.
pub fn chapters(bounds: &[u64], styles: &[Option<String>]) -> Vec<Span> {
    let n = styles.len();
    if n == 0 || bounds.len() != n + 1 {
        return Vec::new();
    }
    let known = styles.iter().flatten().count();
    if known < CHAPTER_SONGS || known * 2 < n {
        return vec![Span { from: 0, to: n, style: None }];
    }
    let mut sound: Vec<Option<String>> = Vec::with_capacity(n);
    for i in 0..n {
        let around = &styles[i.saturating_sub(AROUND)..(i + AROUND + 1).min(n)];
        let before = sound.last().cloned().flatten();
        sound.push(most_of(around.iter().flatten().map(String::as_str), before.as_deref()).or(before));
    }
    // (None known before the first that is: of its sound.)
    let first = sound.iter().flatten().next().cloned();
    for s in sound.iter_mut().take_while(|s| s.is_none()) {
        s.clone_from(&first);
    }
    let mut spans: Vec<Span> = Vec::new();
    for (i, s) in sound.into_iter().enumerate() {
        match spans.last_mut().filter(|sp| sp.style == s) {
            Some(sp) => sp.to = i + 1,
            None => spans.push(Span { from: i, to: i + 1, style: s }),
        }
    }
    let size = |sp: &Span| (sp.to - sp.from, bounds[sp.to].saturating_sub(bounds[sp.from]));
    let whole = |sp: &Span| sp.to - sp.from >= CHAPTER_SONGS && bounds[sp.to].saturating_sub(bounds[sp.from]) >= CHAPTER_MS;
    while spans.len() > 1 {
        let smallest = |only_short: bool| spans.iter().enumerate().filter(|(_, sp)| !only_short || !whole(sp)).min_by_key(|(_, sp)| size(sp)).map(|(i, _)| i);
        let Some(i) = smallest(true).or_else(|| (spans.len() > MOST_CHAPTERS).then(|| smallest(false)).flatten()) else { break };
        let into = if i == 0 {
            1
        } else if i + 1 == spans.len() || size(&spans[i - 1]) >= size(&spans[i + 1]) {
            i - 1
        } else {
            i + 1
        };
        let (a, b) = (i.min(into), i.max(into));
        let keep = spans[into].style.clone();
        let (from, to) = (spans[a].from, spans[b].to);
        spans.remove(b);
        spans[a] = Span { from, to, style: most_of(styles[from..to].iter().flatten().map(String::as_str), keep.as_deref()).or(keep) };
        // Side by side and of one name: one.
        let mut k = 1;
        while k < spans.len() {
            if spans[k].style == spans[k - 1].style {
                spans[k - 1].to = spans[k].to;
                spans.remove(k);
            } else {
                k += 1;
            }
        }
    }
    spans
}

/// One chapter of the night as the recap shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    /// Its plays, `from..to` of `Stretch::plays`.
    pub from: usize,
    pub to: usize,
    /// When it began and ended (ms since 1970).
    pub start: u64,
    pub end: u64,
    pub style: Option<String>,
    /// The reactions in it, and the most sent of them.
    pub reactions: u64,
    pub emoji: Option<String>,
    /// The one with the most reactions a minute (of two or more chapters).
    pub peak: bool,
}

/// One person in the recap's "Who was there".
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub who: Person,
    /// All their time in it (ms); `None` in a recap kept before it was counted.
    pub time_in: Option<u64>,
    pub picks: usize,
    pub reacts: u64,
    /// The reaction they sent most.
    pub go_to: Option<String>,
    /// Their pick that got the most reactions: (its play, its most sent reaction, how
    /// many it got in all).
    pub pleaser: Option<(usize, String, u64)>,
}

/// The sound of the night.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// The lead artists played most, with how many of their songs: five at most.
    pub artists: Vec<(String, usize)>,
    /// The styles, with their share of the songs that have one, and whether that was
    /// told only from the artists (`Genres::weak`); the largest first, six at most.
    pub styles: Vec<(String, f32, bool)>,
    /// The broad genres, with their share of the songs that have one: three at most.
    pub genres: Vec<(String, f32)>,
    /// How many songs had no style found.
    pub unknown: usize,
}

/// The favourites of the night.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Favourites {
    /// The song most reacted to: (its first play, how many reactions, the most sent,
    /// from how many people).
    pub loved: Option<(usize, u64, Option<String>, usize)>,
    /// The song played most often, more than once: (its first play, how often, who
    /// picked it).
    pub again: Option<(usize, usize, Vec<Person>)>,
    /// The songs liked in it, the most liked first: (its first play, who liked it).
    pub saved: Vec<(usize, Vec<Person>)>,
}

/// What the recap tells of the night, from its stretch and its songs' genres.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Night {
    pub chapters: Vec<Chapter>,
    /// The most reactions in two minutes: when they began (ms since 1970), and how many.
    pub peak: Option<(u64, u64)>,
    pub rows: Vec<Row>,
    pub sound: Sound,
    pub favourites: Favourites,
}

/// The fewest reactions in two minutes that are a peak.
const PEAK_LEAST: u64 = 3;

impl Stretch {
    /// When it ended: when this noobify was last seen in it, or its last song ended.
    pub fn end(&self) -> u64 {
        self.plays.last().map_or(self.last, |p| self.last.max(p.at + p.heard)).max(self.start)
    }

    /// What the recap tells of it, `genres` being its plays' (see `Recap::genres`).
    pub fn night(&self, genres: &[Option<Genres>]) -> Night {
        let mut chapters = self.chapters(genres);
        let sound = self.sound(genres);
        // One chapter is the night's sound: named as the sound of the night's first style.
        if let [one] = chapters.as_mut_slice()
            && one.style.is_some()
            && let Some((top, ..)) = sound.styles.first()
        {
            one.style = Some(top.clone());
        }
        Night { chapters, peak: self.peak(), rows: self.rows(), sound, favourites: self.favourites() }
    }

    fn chapters(&self, genres: &[Option<Genres>]) -> Vec<Chapter> {
        let n = self.plays.len();
        if n == 0 {
            return Vec::new();
        }
        let end = self.end();
        let mut bounds: Vec<u64> = self.plays.iter().map(|p| p.at).collect();
        bounds[0] = bounds[0].min(self.start);
        bounds.push(end);
        // (A skip, see `counted`, says nothing of the night's sound.)
        let styles: Vec<Option<String>> = (0..n).map(|i| genres.get(i).filter(|_| self.counted(i)).cloned().flatten().and_then(|g| g.styles.first().map(|(s, _)| s.clone()))).collect();
        let mut out: Vec<Chapter> = chapters(&bounds, &styles)
            .into_iter()
            .map(|sp| {
                let in_it = |p: usize| (sp.from..sp.to).contains(&p);
                let reactions = self.reactions.iter().filter(|r| in_it(r.play)).map(|r| r.n as u64).sum();
                let emoji = self.emoji_counts(in_it).into_iter().next().map(|(e, _)| e);
                Chapter { from: sp.from, to: sp.to, start: bounds[sp.from], end: bounds[sp.to], style: sp.style, reactions, emoji, peak: false }
            })
            .collect();
        if out.len() > 1 {
            let rate = |c: &Chapter| c.reactions as f64 / ((c.end.saturating_sub(c.start)) as f64 / 60_000.0).max(1.0);
            if let Some(best) = out.iter().enumerate().filter(|(_, c)| c.reactions > 0).max_by(|a, b| rate(a.1).total_cmp(&rate(b.1)).then(b.0.cmp(&a.0))).map(|(i, _)| i) {
                out[best].peak = true;
            }
        }
        out
    }

    /// The most reactions in any two minutes (see `beats`), when there were at least
    /// `PEAK_LEAST`: from the first beat of them.
    fn peak(&self) -> Option<(u64, u64)> {
        let span = (120_000 / BEAT) as u32;
        let mut best: Option<(u32, u64)> = None;
        for &(at, _) in &self.beats {
            let n: u64 = self.beats.iter().filter(|(b, _)| (at..at + span).contains(b)).map(|(_, n)| *n as u64).sum();
            if best.is_none_or(|(b, m)| n > m || (n == m && at < b)) {
                best = Some((at, n));
            }
        }
        best.filter(|(_, n)| *n >= PEAK_LEAST).map(|(at, n)| (self.start + at as u64 * BEAT, n))
    }

    /// Everyone in it, by who they are ("You" once), with their time in it, picks and
    /// reactions: the longest in it first.
    fn rows(&self) -> Vec<Row> {
        let mut ids: Vec<String> = Vec::new();
        let named = self.people.iter().map(|(i, _)| i.as_str());
        let picked = self.plays.iter().map(|p| p.by.as_str());
        for id in std::iter::once(self.me.as_str()).chain(named).chain(picked) {
            if !id.is_empty() && !ids.iter().any(|i| i == id) && (id == self.me || self.name_of(id) != "You") {
                ids.push(id.to_owned());
            }
        }
        let counted = !self.time_in.is_empty();
        let mut rows: Vec<Row> = ids
            .into_iter()
            .map(|id| {
                // (Their picks that were heard, not skipped: see `counted`.)
                let mine = |p: usize| self.counted(p) && self.plays.get(p).is_some_and(|p| p.by == id);
                let go_to = {
                    let mut count: Vec<(&str, u64)> = Vec::new();
                    for r in self.reactions.iter().filter(|r| r.from == id) {
                        match count.iter_mut().find(|(e, _)| *e == r.emoji) {
                            Some(c) => c.1 += r.n as u64,
                            None => count.push((&r.emoji, r.n as u64)),
                        }
                    }
                    let most = count.iter().map(|(_, n)| *n).max().filter(|n| *n > 0);
                    most.and_then(|m| count.iter().find(|(_, n)| *n == m)).map(|(e, _)| (*e).to_owned())
                };
                // Their pick that got the most, a song played twice counted as one.
                let mut pleaser: Option<(usize, String, u64)> = None;
                for (i, p) in self.plays.iter().enumerate().filter(|(i, _)| mine(*i)) {
                    if pleaser.as_ref().is_some_and(|(q, ..)| self.plays[*q].key == p.key) {
                        continue;
                    }
                    let same = |q: usize| mine(q) && self.plays[q].key == p.key;
                    let counts = self.emoji_counts(same);
                    let total: u64 = counts.iter().map(|(_, n)| n).sum();
                    if total > 0 && pleaser.as_ref().is_none_or(|(.., n)| total > *n) {
                        pleaser = Some((i, counts[0].0.clone(), total));
                    }
                }
                Row {
                    who: Person { id: id.clone(), name: self.name_of(&id) },
                    time_in: counted.then(|| self.time_in.iter().find(|(i, _)| *i == id).map_or(0, |(_, ms)| *ms)).filter(|ms| *ms > 0),
                    picks: (0..self.plays.len()).filter(|&i| mine(i)).count(),
                    reacts: self.reactions.iter().filter(|r| r.from == id).map(|r| r.n as u64).sum(),
                    go_to,
                    pleaser,
                }
            })
            .collect();
        rows.sort_by(|a, b| b.time_in.unwrap_or(0).cmp(&a.time_in.unwrap_or(0)).then(b.picks.cmp(&a.picks)).then(b.reacts.cmp(&a.reacts)));
        rows
    }

    fn sound(&self, genres: &[Option<Genres>]) -> Sound {
        // (Skips left out: see `counted`.)
        let mut artists: Vec<(String, usize)> = Vec::new();
        for p in self.plays.iter().enumerate().filter(|(i, _)| self.counted(*i)).map(|(_, p)| p) {
            let lead = crate::stats::first_artist(&p.track);
            if lead.is_empty() {
                continue;
            }
            match artists.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(&lead)) {
                Some(a) => a.1 += 1,
                None => artists.push((lead, 1)),
            }
        }
        artists.sort_by(|a, b| b.1.cmp(&a.1));
        artists.truncate(5);
        // Each song's styles (and broad genres) shared out by their weight in it.
        let mut styles: Vec<(String, f32, bool)> = Vec::new();
        let mut broad: Vec<(String, f32)> = Vec::new();
        let (mut with_style, mut with_genre) = (0usize, 0usize);
        let mut unknown: Vec<&str> = Vec::new();
        for (i, p) in self.plays.iter().enumerate().filter(|(i, _)| self.counted(*i)) {
            let g = genres.get(i).cloned().flatten();
            let Some(g) = g.filter(|g| !g.styles.is_empty() || !g.genres.is_empty()) else {
                if !unknown.contains(&p.key.as_str()) {
                    unknown.push(&p.key);
                }
                continue;
            };
            let total: f32 = g.styles.iter().map(|(_, w)| w).sum();
            if total > 0.0 {
                with_style += 1;
                for (name, w) in &g.styles {
                    match styles.iter_mut().find(|(s, ..)| s == name) {
                        Some(s) => {
                            s.1 += w / total;
                            s.2 &= g.weak();
                        }
                        None => styles.push((name.clone(), w / total, g.weak())),
                    }
                }
            }
            let total: f32 = g.genres.iter().map(|(_, w)| w).sum();
            if total > 0.0 {
                with_genre += 1;
                for (name, w) in &g.genres {
                    match broad.iter_mut().find(|(s, _)| s == name) {
                        Some(s) => s.1 += w / total,
                        None => broad.push((name.clone(), w / total)),
                    }
                }
            }
        }
        // (A song whose only names are broad genres has no style either.)
        let no_style = self.plays.iter().enumerate().filter(|(i, _)| self.counted(*i) && genres.get(*i).cloned().flatten().is_some_and(|g| g.styles.is_empty() && !g.genres.is_empty())).map(|(_, p)| p.key.as_str());
        for key in no_style {
            if !unknown.contains(&key) {
                unknown.push(key);
            }
        }
        // (One played again has a style if any play of it had.)
        let styled = |key: &str| self.plays.iter().enumerate().any(|(i, p)| self.counted(i) && p.key == key && genres.get(i).cloned().flatten().is_some_and(|g| !g.styles.is_empty()));
        unknown.retain(|key| !styled(key));
        for s in &mut styles {
            s.1 /= with_style.max(1) as f32;
        }
        for g in &mut broad {
            g.1 /= with_genre.max(1) as f32;
        }
        styles.sort_by(|a, b| b.1.total_cmp(&a.1));
        styles.truncate(6);
        broad.sort_by(|a, b| b.1.total_cmp(&a.1));
        broad.truncate(3);
        Sound { artists, styles, genres: broad, unknown: unknown.len() }
    }

    fn favourites(&self) -> Favourites {
        // Each song once, by its first play; skips left out (see `counted`).
        let mut songs: Vec<usize> = Vec::new();
        for (i, p) in self.plays.iter().enumerate().filter(|(i, _)| self.counted(*i)) {
            if !songs.iter().any(|&s| self.plays[s].key == p.key) {
                songs.push(i);
            }
        }
        let of = |s: usize| self.plays.iter().enumerate().filter(move |(i, p)| self.counted(*i) && p.key == self.plays[s].key).map(|(i, _)| i);
        let person = |id: &str| Person { id: id.to_owned(), name: self.name_of(id) };
        let mut loved: Option<(usize, u64, Option<String>, usize)> = None;
        for &s in &songs {
            let plays: Vec<usize> = of(s).collect();
            let counts = self.emoji_counts(|p| plays.contains(&p));
            let total: u64 = counts.iter().map(|(_, n)| n).sum();
            if total > 0 && loved.as_ref().is_none_or(|(_, n, ..)| total > *n) {
                let mut from: Vec<&str> = self.reactions.iter().filter(|r| plays.contains(&r.play) && !r.from.is_empty()).map(|r| r.from.as_str()).collect();
                from.sort_unstable();
                from.dedup();
                loved = Some((s, total, counts.first().map(|(e, _)| e.clone()), from.len()));
            }
        }
        let mut again: Option<(usize, usize, Vec<Person>)> = None;
        for &s in &songs {
            let times = of(s).count();
            if times > 1 && again.as_ref().is_none_or(|(_, t, _)| times > *t) {
                let mut by: Vec<Person> = Vec::new();
                for i in of(s) {
                    let p = person(&self.plays[i].by);
                    if !self.plays[i].by.is_empty() && !by.contains(&p) {
                        by.push(p);
                    }
                }
                again = Some((s, times, by));
            }
        }
        let mut saved: Vec<(usize, Vec<Person>)> = Vec::new();
        for (key, from) in &self.likes {
            let Some(&s) = songs.iter().find(|&&s| self.plays[s].key == *key) else { continue };
            let p = person(from);
            match saved.iter_mut().find(|(t, _)| *t == s) {
                Some((_, who)) if !who.contains(&p) => who.push(p),
                Some(_) => {}
                None => saved.push((s, vec![p])),
            }
        }
        saved.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        Favourites { loved, again, saved }
    }
}

impl Recap {
    /// Its songs' genres, as kept here (see `genres::of`: nothing is asked for them),
    /// by the room's name for each, else what played here for it.
    pub fn genres(&self) -> Vec<Option<Genres>> {
        if self.stretch.room == "noobify-demo" {
            return demo_genres(&self.stretch);
        }
        self.stretch.plays.iter().map(|p| crate::genres::of(&p.track).or_else(|| p.mix.as_ref().and_then(crate::genres::of))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, by: &str) -> Song {
        let t = Track { uri: format!("youtube:{id}"), name: format!("Song {id}"), artists: format!("Artist {}", &id[..1]), duration_ms: 200_000, ..Default::default() };
        Song { key: t.uri.clone(), mix: Some(t.clone()), track: t, by: by.into() }
    }

    fn seen(room: &str, others: usize, song: Option<Song>) -> Seen {
        let people = vec![("host".to_owned(), "Ana".to_owned()), ("me1".to_owned(), "Me".to_owned()), ("bo1".to_owned(), "Bo".to_owned())];
        Seen { room: room.into(), me: "me1".into(), hosting: false, host: "Ana".into(), host_id: String::new(), people, unnamed: 0, name: None, faces: Vec::new(), others, song, playing: true }
    }

    /// Plays `songs` one after another for `secs` each, a look every second from `at`.
    fn play(log: &mut Log, at: &mut u64, room: &str, songs: &[(Song, u64)]) {
        for (s, secs) in songs {
            for _ in 0..*secs {
                log.step(Some(&seen(room, 2, Some(s.clone()))), *at);
                *at += 1000;
            }
        }
    }

    #[test]
    fn a_late_joiner_has_the_party_from_when_they_came() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        // Nobody else in it yet: nothing kept.
        log.step(Some(&seen("r", 0, Some(song("a0", "host")))), at);
        assert!(log.now.is_none());
        at += 1000;
        play(&mut log, &mut at, "r", &[(song("b1", "host"), 40), (song("c2", "bo1"), 60)]);
        assert_eq!(log.step(None, at), Step::Ended);
        let r = &log.past[0].stretch;
        assert_eq!(r.start, 1_001_000);
        assert_eq!(r.plays.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["youtube:b1", "youtube:c2"]);
        assert_eq!(r.plays[0].heard, 39_000);
        assert_eq!(picks(r), [("Ana".to_owned(), 1), ("Bo".to_owned(), 1)]);
        assert_eq!(r.others(), ["Ana", "Bo"]);
        assert_eq!(r.people_count(), 3);
    }

    #[test]
    fn leaving_early_keeps_only_what_played_while_in_it() {
        let mut log = Log::default();
        let mut at = 5_000;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 50), (song("b2", "me1"), 45)]);
        assert_eq!(log.step(None, at), Step::Ended);
        // The party plays on without this noobify: nothing more is kept.
        at += 1000;
        assert_eq!(log.step(None, at), Step::Nothing);
        let r = &log.past[0];
        assert_eq!(r.stretch.plays.len(), 2);
        assert_eq!(r.stretch.name_of("me1"), "You");
        assert_eq!(r.stretch.night(&[]).sound.artists, [("Artist a".to_owned(), 1), ("Artist b".to_owned(), 1)]);
        assert!(r.mix_name().starts_with("Party with Ana and Bo \u{b7} "));
    }

    #[test]
    fn back_within_two_minutes_is_the_same_stretch() {
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40)]);
        assert_eq!(log.step(None, at), Step::Ended);
        at += 90_000;
        assert_eq!(log.step(Some(&seen("r", 2, Some(song("a1", "host")))), at), Step::Resumed);
        assert!(log.past.is_empty());
        play(&mut log, &mut at, "r", &[(song("b2", "host"), 40)]);
        log.step(None, at);
        assert_eq!(log.past.len(), 1);
        assert_eq!(log.past[0].stretch.start, 0);
        assert_eq!(log.past[0].stretch.plays.len(), 2);
        // Later than that, or in another party: a stretch of its own.
        at += REJOIN + 1000;
        play(&mut log, &mut at, "r", &[(song("c3", "host"), 5)]);
        log.step(None, at);
        play(&mut log, &mut at, "other", &[(song("d4", "host"), 5)]);
        log.step(None, at);
        assert_eq!(log.past.len(), 3);
    }

    #[test]
    fn the_mix_is_in_order_each_song_once_without_skips() {
        let mut log = Log::default();
        let mut at = 0;
        let mut lost = song("p5", "bo1");
        lost.mix = None;
        let mut lost_again = lost.clone();
        lost_again.track.name = "again".into();
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40), (song("b2", "host"), 10), (song("c3", "bo1"), 31), (song("a1", "me1"), 60), (lost, 40), (song("d4", "host"), 3), (lost_again, 40), (song("e5", "host"), 4)]);
        log.step(None, at);
        let (songs, left) = log.past[0].stretch.mix();
        // b2 and d4 skipped; a1 once; e5 last, so kept however short.
        assert_eq!(songs.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["youtube:a1", "youtube:c3", "youtube:e5"]);
        assert_eq!(left, 1);
        // (Nor are the skips anyone's picks: Ana's a1 and e5, not b2 and d4.)
        assert_eq!(picks(&log.past[0].stretch), [("Bo".to_owned(), 3), ("Ana".to_owned(), 2), ("You".to_owned(), 1)]);
    }

    #[test]
    fn heard_counts_only_while_playing_and_not_across_a_sleep() {
        let mut log = Log::default();
        let s = song("a1", "host");
        log.step(Some(&seen("r", 1, Some(s.clone()))), 0);
        log.step(Some(&seen("r", 1, Some(s.clone()))), 1000);
        let mut paused = seen("r", 1, Some(s.clone()));
        paused.playing = false;
        log.step(Some(&paused), 2000);
        log.step(Some(&seen("r", 1, Some(s))), 3_600_000);
        assert_eq!(log.now.as_ref().unwrap().plays[0].heard, 1000 + LONGEST_STEP);
    }

    #[test]
    fn a_stretch_written_down_is_a_recap_on_the_next_start() {
        let dir = std::env::temp_dir().join(format!("noobify-party-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40)]);
        log.step(None, at);
        log.past[0].saved = true;
        play(&mut log, &mut at, "r2", &[(song("b2", "bo1"), 35), (song("c3", "me1"), 2)]);
        log.write_past(&dir);
        log.write_now(&dir);
        // noobify closed (or crashed) mid-party.
        let (read, ended) = Log::read(&dir, false);
        assert!(ended && read.now.is_none());
        assert_eq!(read.past.len(), 2);
        let r = &read.past[0];
        assert_eq!(r.stretch.room, "r2");
        assert!(!r.saved && read.past[1].saved);
        assert_eq!(r.stretch.plays.len(), 2);
        assert_eq!(r.stretch.plays[0].heard, 34_000);
        assert_eq!(r.stretch.plays[1].by, "me1");
        assert_eq!(r.stretch.mix().0.len(), 2);
        // Read again, nothing is left over: no recap to show.
        let (again, ended) = Log::read(&dir, false);
        assert!(!ended && again.past.len() == 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_last_few_recaps_are_kept() {
        let mut log = Log::default();
        let mut at = 0;
        for i in 0..KEPT + 2 {
            play(&mut log, &mut at, &format!("room{i}"), &[(song("a1", "host"), 2)]);
            log.step(None, at);
        }
        assert_eq!(log.past.len(), KEPT);
        assert_eq!(log.past[0].stretch.room, format!("room{}", KEPT + 1));
    }

    #[test]
    fn names_read_naturally() {
        let n = |v: &[&str]| with_names(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(n(&[]), None);
        assert_eq!(n(&["Ana", "Bo", "Cy"]).unwrap(), "Ana, Bo and Cy");
        assert_eq!(n(&["Ana", "Bo", "Cy", "Di", "Ed"]).unwrap(), "Ana, Bo and 3 others");
    }

    /// Who picked songs, and how many, as the recap's "Who was there" has them.
    fn picks(s: &Stretch) -> Vec<(String, usize)> {
        s.night(&[]).rows.into_iter().filter(|r| r.picks > 0).map(|r| (r.who.name, r.picks)).collect()
    }

    fn names(people: &[Person]) -> Vec<&str> {
        people.iter().map(|p| p.name.as_str()).collect()
    }

    /// A stretch with these songs (key, who picked it, seconds heard) played in it.
    fn stretch(plays: &[(&str, &str, u64)]) -> Stretch {
        let people = vec![("host".to_owned(), "Ana".to_owned()), ("me1".to_owned(), "Me".to_owned()), ("bo1".to_owned(), "Bo".to_owned()), ("cy1".to_owned(), "Cy".to_owned())];
        let plays = plays.iter().enumerate().map(|(i, (key, by, secs))| Play { key: (*key).into(), track: Track { uri: (*key).into(), name: (*key).into(), ..Default::default() }, mix: None, by: (*by).into(), at: i as u64, heard: secs * 1000 }).collect();
        Stretch { room: "r".into(), me: "me1".into(), host: "Ana".into(), people, plays, reacts_kept: true, ..Default::default() }
    }

    fn react(s: &mut Stretch, play: usize, from: &str, emoji: &str, n: u32) {
        s.reactions.push(Reacted { play, from: from.into(), emoji: emoji.into(), n });
    }

    #[test]
    fn a_reaction_before_the_song_is_noted_waits_for_it_and_an_old_one_is_let_go() {
        let mut log = Log::default();
        // Not in a stretch yet (it is noted at the next look): kept waiting.
        assert!(!log.react_at("bo1", "heart", 2, 10_000, None));
        assert!(!log.react_at("bo1", "heart", 1, 10_500, None));
        // Still nothing to put them on: they wait on.
        assert!(!log.take_early(11_000));
        log.now = Some(stretch(&[("a", "host", 60)]));
        assert!(log.take_early(11_200));
        let now = log.now.as_ref().unwrap();
        assert_eq!(now.reactions.iter().map(|r| (r.play, r.from.as_str(), r.n)).collect::<Vec<_>>(), [(0, "bo1", 3)]);
        assert!(log.early.is_empty());
        // Once the song is noted, one goes straight to it.
        assert!(log.react_at("cy1", "fire", 1, 12_000, None));
        // One that waited too long came before this noobify was in it: let go.
        let mut log = Log::default();
        log.react_at("bo1", "heart", 1, 10_000, None);
        log.now = Some(stretch(&[("a", "host", 60)]));
        assert!(!log.take_early(10_000 + EARLY_WAIT + 1));
        assert!(log.now.as_ref().unwrap().reactions.is_empty() && log.early.is_empty());
    }

    /// Each reaction kept, by the key of the song it landed on, who sent it and which.
    fn landed(log: &Log) -> Vec<(String, String, String, u32)> {
        let now = log.now.as_ref().unwrap();
        let mut out: Vec<_> = now.reactions.iter().map(|r| (now.plays[r.play].key.clone(), r.from.clone(), r.emoji.clone(), r.n)).collect();
        out.sort();
        out
    }

    #[test]
    fn a_reaction_sent_on_a_song_lands_on_it_after_the_next_is_noted() {
        let mut log = Log::default();
        let mut at = 100_000;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 3), (song("b2", "host"), 1)]);
        // Sent as A ended, here only after B is noted: on A, at once.
        assert!(log.react_at("bo1", "heart", 2, at, Some("youtube:a1")));
        // An older noobify's, with no song, goes on what plays now, as it always did.
        assert!(log.react_at("cy1", "fire", 1, at, None));
        assert_eq!(landed(&log), [("youtube:a1".into(), "bo1".into(), "heart".into(), 2), ("youtube:b2".into(), "cy1".into(), "fire".into(), 1)]);
        assert!(log.early.is_empty());
    }

    #[test]
    fn a_reaction_sent_on_a_song_not_yet_noted_here_waits_for_it() {
        let mut log = Log::default();
        let mut at = 100_000;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 3)]);
        // The sender is on B already; here A still plays.
        assert!(!log.react_at("bo1", "wow", 3, at, Some("youtube:b2")));
        assert!(!log.take_early(at + 300));
        assert!(log.now.as_ref().unwrap().reactions.is_empty(), "not on A meanwhile");
        // B is noted at the next look: it lands there.
        log.step(Some(&seen("r", 2, Some(song("b2", "host")))), at + 900);
        assert!(log.take_early(at + 900));
        assert_eq!(landed(&log), [("youtube:b2".into(), "bo1".into(), "wow".into(), 3)]);
        assert!(log.early.is_empty());
        // So too before the stretch itself is noted.
        let mut log = Log::default();
        assert!(!log.react_at("bo1", "heart", 1, 50_000, Some("youtube:a1")));
        log.step(Some(&seen("r", 2, Some(song("a1", "host")))), 50_400);
        assert!(log.take_early(50_400));
        assert_eq!(landed(&log), [("youtube:a1".into(), "bo1".into(), "heart".into(), 1)]);
    }

    #[test]
    fn a_reaction_on_a_song_played_again_lands_on_its_latest_play() {
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 3), (song("b2", "host"), 3), (song("a1", "bo1"), 3), (song("c3", "host"), 1)]);
        assert!(log.react_at("bo1", "heart", 1, at, Some("youtube:a1")));
        let now = log.now.as_ref().unwrap();
        assert_eq!(now.reactions.iter().map(|r| r.play).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_reaction_on_a_song_from_before_this_noobify_came_is_let_go() {
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("b2", "host"), 3)]);
        // Sent on A, which ended before this noobify was in the party.
        let sent = at;
        assert!(!log.react_at("bo1", "heart", 2, sent, Some("youtube:a1")));
        play(&mut log, &mut at, "r", &[(song("b2", "host"), 5)]);
        assert!(!log.take_early(sent + EARLY_WAIT));
        assert_eq!(log.early.len(), 1, "waits while it may yet be noted");
        assert!(!log.take_early(sent + EARLY_WAIT + 1));
        assert!(log.early.is_empty(), "then let go");
        // Never on another song meanwhile.
        assert!(log.now.as_ref().unwrap().reactions.is_empty());
    }

    #[test]
    fn the_senders_recap_and_a_friends_agree_across_a_song_change() {
        // The sender notes B at 3 s; a friend, a little behind, at 3.8 s. Reactions sent
        // on A just before the change, and on B just after, reach the friend 300 ms on.
        let (mut sender, mut friend) = (Log::default(), Log::default());
        let start = 1_000_000;
        let taps = [(2_900, "youtube:a1", "heart"), (2_950, "youtube:a1", "fire"), (3_050, "youtube:b2", "heart"), (3_100, "youtube:b2", "heart")];
        for t in (0..6_000).step_by(100) {
            let at = start + t;
            let on = |lag: u64| if t >= 3_000 + lag { song("b2", "host") } else { song("a1", "host") };
            if t % 1000 == 0 {
                sender.step(Some(&seen("r", 2, Some(on(0)))), at);
                sender.take_early(at);
            }
            if (t + 200) % 1000 == 0 {
                friend.step(Some(&seen("r", 2, Some(on(800)))), at);
                friend.take_early(at);
            }
            for (tap, key, emoji) in taps {
                if t == tap / 100 * 100 {
                    sender.react_at("me1", emoji, 1, at, Some(key));
                }
                if t == (tap + 300) / 100 * 100 {
                    friend.react_at("me1", emoji, 1, at, Some(key));
                }
            }
        }
        assert_eq!(landed(&sender), landed(&friend));
        assert_eq!(landed(&sender), [("youtube:a1".into(), "me1".into(), "fire".into(), 1), ("youtube:a1".into(), "me1".into(), "heart".into(), 1), ("youtube:b2".into(), "me1".into(), "heart".into(), 2)]);
        assert!(sender.early.is_empty() && friend.early.is_empty());
    }

    #[test]
    fn who_was_there_is_everyone_by_who_they_are_with_their_picks_and_reactions() {
        let s = stretch(&[("a", "host", 60), ("b", "bo1", 60), ("c", "host", 60), ("d", "me1", 60), ("e", "bo1", 60)]);
        assert_eq!(picks(&s), [("Ana".to_owned(), 2), ("Bo".to_owned(), 2), ("You".to_owned(), 1)]);
        // Everyone, you once, those who picked nothing too.
        let rows = s.night(&[]).rows;
        assert_eq!(rows.iter().map(|r| r.who.name.as_str()).collect::<Vec<_>>(), ["Ana", "Bo", "You", "Cy"]);
        assert!(rows.iter().all(|r| r.time_in.is_none() && r.reacts == 0 && r.go_to.is_none() && r.pleaser.is_none()));
        // Everyone, the host first and you among them, picks or not.
        assert_eq!(names(&s.everyone()), ["Ana", "You", "Bo", "Cy"]);
        // Two people of one name are two rows: they are kept by who they are.
        let mut twins = stretch(&[("a", "host", 60), ("b", "cy1", 60)]);
        twins.people.push(("cy2".into(), "Cy".into()));
        twins.plays[0].by = "cy2".into();
        assert_eq!(picks(&twins), [("Cy".to_owned(), 1), ("Cy".to_owned(), 1)]);
    }

    #[test]
    fn each_ones_go_to_reaction_and_crowd_pleaser_are_their_own() {
        let mut s = stretch(&[("a", "host", 60), ("b", "bo1", 60), ("a", "bo1", 60), ("c", "bo1", 60)]);
        react(&mut s, 0, "bo1", "skull", 3);
        react(&mut s, 0, "me1", "heart", 2);
        react(&mut s, 1, "me1", "heart", 1);
        react(&mut s, 1, "cy1", "fire", 4);
        react(&mut s, 2, "host", "laugh", 2);
        react(&mut s, 3, "host", "wow", 1);
        react(&mut s, 3, "", "notes", 9);
        let rows = s.night(&[]).rows;
        let row = |name: &str| rows.iter().find(|r| r.who.name == name).unwrap().clone();
        assert_eq!((row("You").reacts, row("You").go_to), (3, Some("heart".into())));
        assert_eq!((row("Bo").reacts, row("Bo").go_to), (3, Some("skull".into())));
        // Bo's picks: "b" got 5 (fire most), "c" 10, "a" (played again, by Bo once) 2.
        assert_eq!(row("Bo").pleaser, Some((3, "notes".into(), 10)));
        // Ana's "a": only the reactions on her play of it.
        assert_eq!(row("Ana").pleaser, Some((0, "skull".into(), 5)));
        assert_eq!(row("Cy").pleaser, None);
        // Someone the relay couldn't name is nobody's row.
        assert!(rows.iter().all(|r| !r.who.id.is_empty()));
        assert_eq!(s.reactions_total(), 22);
        assert_eq!(s.reactions_on(1), [("fire".to_owned(), 4), ("heart".to_owned(), 1)]);
    }

    #[test]
    fn the_favourites_are_the_most_loved_the_played_again_and_the_saved() {
        let mut s = stretch(&[("a", "host", 200), ("b", "bo1", 100), ("a", "me1", 50), ("c", "cy1", 300)]);
        let f = s.night(&[]).favourites;
        assert_eq!((f.loved, f.saved.len()), (None, 0));
        // Played again: by both who picked it.
        let (play, times, by) = f.again.unwrap();
        assert_eq!((play, times, names(&by)), (0, 2, vec!["Ana", "You"]));
        // Most loved: the song with the most, wherever they landed on it; its emoji and
        // how many sent them.
        react(&mut s, 0, "bo1", "heart", 2);
        react(&mut s, 2, "cy1", "fire", 3);
        react(&mut s, 2, "bo1", "fire", 1);
        react(&mut s, 1, "host", "laugh", 5);
        assert_eq!(s.night(&[]).favourites.loved, Some((0, 6, Some("fire".into()), 2)));
        // A tie goes to the song played first.
        react(&mut s, 1, "host", "wow", 1);
        assert_eq!(s.night(&[]).favourites.loved.map(|l| l.0), Some(0));
        // Saved: the most liked first, each with who liked it.
        s.likes = vec![("c".into(), "bo1".into()), ("a".into(), "me1".into()), ("a".into(), "cy1".into()), ("gone".into(), "bo1".into())];
        let saved = s.night(&[]).favourites.saved;
        assert_eq!(saved.iter().map(|(p, who)| (*p, names(who))).collect::<Vec<_>>(), [(0, vec!["You", "Cy"]), (3, vec!["Bo"])]);
        let empty = stretch(&[]).night(&[]);
        assert_eq!((empty.favourites, empty.chapters.len(), empty.rows.len()), (Favourites::default(), 0, 4));
    }

    fn styled(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|n| (!n.is_empty()).then(|| (*n).to_owned())).collect()
    }

    /// `n` plays, each `min` minutes, from 0: when each began, then when the last ended.
    fn every(n: usize, min: u64) -> Vec<u64> {
        (0..=n as u64).map(|i| i * min * 60_000).collect()
    }

    fn spans(c: &[Span]) -> Vec<(usize, usize, Option<&str>)> {
        c.iter().map(|s| (s.from, s.to, s.style.as_deref())).collect()
    }

    #[test]
    fn a_steady_night_is_one_chapter_of_its_style() {
        let s = styled(&["House"; 30]);
        assert_eq!(spans(&chapters(&every(30, 4), &s)), [(0, 30, Some("House"))]);
        // A song or two of another sound (and some of none) along the way: still one.
        let s = styled(&["House", "House", "Techno", "House", "", "House", "House", "Trap", "Trap", "House", "House", "House", "", "House", "House", "Disco", "House", "House"]);
        assert_eq!(spans(&chapters(&every(s.len(), 4), &s)), [(0, 18, Some("House"))]);
        assert!(chapters(&[0], &[]).is_empty());
    }

    #[test]
    fn two_clear_halves_are_two_chapters_split_where_it_changed() {
        let mut s = styled(&["Deep House"; 10]);
        s.extend(styled(&["Trap"; 10]));
        assert_eq!(spans(&chapters(&every(20, 4), &s)), [(0, 10, Some("Deep House")), (10, 20, Some("Trap"))]);
        // A change that doesn't hold long enough (three songs, or under 20 minutes) is a
        // moment of the chapter it is in, never "A → B".
        let mut s = styled(&["Deep House"; 10]);
        s.extend(styled(&["Trap"; 3]));
        s.extend(styled(&["Deep House"; 10]));
        assert_eq!(spans(&chapters(&every(23, 4), &s)), [(0, 23, Some("Deep House"))]);
        let mut s = styled(&["Deep House"; 10]);
        s.extend(styled(&["Trap"; 6]));
        assert_eq!(spans(&chapters(&every(16, 2), &s)), [(0, 16, Some("Deep House"))], "six songs in twelve minutes");
        // Four sounds at most, however many the night had.
        let s: Vec<Option<String>> = (0..60).map(|i| Some(format!("Style {}", i / 6))).collect();
        let c = chapters(&every(60, 5), &s);
        assert_eq!(c.len(), MOST_CHAPTERS);
        assert!(c.windows(2).all(|w| w[0].to == w[1].from && w[0].style != w[1].style) && c[0].from == 0 && c[3].to == 60);
    }

    #[test]
    fn a_noisy_night_is_one_chapter() {
        let s: Vec<Option<String>> = (0..24).map(|i| Some(["Trap", "House", "Jazz"][i % 3].to_owned())).collect();
        assert_eq!(chapters(&every(24, 4), &s).len(), 1);
        let s: Vec<Option<String>> = (0..24).map(|i| Some(if i % 2 == 0 { "Trap" } else { "House" }.to_owned())).collect();
        assert_eq!(chapters(&every(24, 4), &s).len(), 1);
    }

    #[test]
    fn with_few_genres_known_the_night_is_one_sound() {
        // Three of twelve songs with a style: one chapter, of no style.
        let s = styled(&["Trap", "", "", "", "House", "", "", "", "Jazz", "", "", ""]);
        assert_eq!(spans(&chapters(&every(12, 5), &s)), [(0, 12, None)]);
        assert_eq!(spans(&chapters(&every(3, 5), &styled(&["Trap"; 3]))), [(0, 3, None)]);
        // Half known is enough.
        let s = styled(&["Trap", "", "Trap", "", "Trap", "", "Trap", ""]);
        assert_eq!(spans(&chapters(&every(8, 5), &s)), [(0, 8, Some("Trap"))]);
    }

    fn g(style: &str, weak: bool) -> Option<Genres> {
        Some(Genres { styles: vec![(style.into(), 1.0)], genres: vec![], basis: if weak { crate::genres::Basis::Artist } else { crate::genres::Basis::Release } })
    }

    #[test]
    fn the_night_marks_its_peak_chapter_and_moment_from_data_alone() {
        let mut s = stretch(&[]);
        for i in 0..16u64 {
            s.plays.push(Play { key: format!("k{i}"), by: "host".into(), at: i * 300_000, heard: 290_000, ..Default::default() });
        }
        s.start = 0;
        s.last = 16 * 300_000;
        let genres: Vec<Option<Genres>> = (0..16).map(|i| g(if i < 8 { "Neo Soul" } else { "Trap" }, false)).collect();
        // No reactions: no peak.
        let n = s.night(&genres);
        assert_eq!(n.chapters.iter().map(|c| (c.from, c.to, c.style.clone(), c.peak)).collect::<Vec<_>>(), [(0, 8, Some("Neo Soul".into()), false), (8, 16, Some("Trap".into()), false)]);
        assert_eq!((n.chapters[0].start, n.chapters[0].end, n.chapters[1].end), (0, 8 * 300_000, 16 * 300_000));
        assert_eq!(n.peak, None);
        react(&mut s, 2, "bo1", "heart", 5);
        react(&mut s, 9, "bo1", "fire", 3);
        react(&mut s, 10, "cy1", "fire", 3);
        let n = s.night(&genres);
        assert_eq!(n.chapters.iter().map(|c| (c.reactions, c.emoji.clone(), c.peak)).collect::<Vec<_>>(), [(5, Some("heart".into()), false), (6, Some("fire".into()), true)]);
        // The peak moment: the most in any two minutes, as the beats have them.
        s.beats = vec![(3, 2), (30, 1), (31, 3), (40, 2), (42, 1)];
        assert_eq!(s.night(&genres).peak, Some((30 * BEAT, 6)));
        s.beats = vec![(3, 2)];
        assert_eq!(s.night(&genres).peak, None, "two reactions are no peak");
    }

    #[test]
    fn the_sound_of_the_night_marks_guesses_and_counts_what_has_none() {
        let mut s = stretch(&[("a", "host", 60), ("b", "bo1", 60), ("c", "host", 60), ("d", "me1", 60), ("e", "bo1", 60), ("a", "me1", 60)]);
        for (i, artist) in ["X", "Y", "X", "Z", "Y", "X"].iter().enumerate() {
            s.plays[i].track.artists = (*artist).into();
        }
        let broad = Some(Genres { styles: vec![], genres: vec![("Electronic".into(), 1.0)], basis: crate::genres::Basis::Release });
        let both = Some(Genres { styles: vec![("House".into(), 0.6), ("Techno".into(), 0.4)], genres: vec![("Electronic".into(), 0.5), ("Pop".into(), 0.5)], basis: crate::genres::Basis::Artist });
        let genres = vec![g("House", false), both, broad, None, g("Techno", true), None];
        let sound = s.night(&genres).sound;
        assert_eq!(sound.artists, [("X".to_owned(), 3), ("Y".to_owned(), 2), ("Z".to_owned(), 1)]);
        // House: 1 + 0.6 of three songs with styles, not only guessed; Techno: only guessed.
        let styles: Vec<(String, u32, bool)> = sound.styles.iter().map(|(n, s, w)| (n.clone(), (s * 100.0).round() as u32, *w)).collect();
        assert_eq!(styles, [("House".to_owned(), 53, false), ("Techno".to_owned(), 47, true)]);
        assert_eq!(sound.genres.iter().map(|(n, s)| (n.as_str(), (s * 100.0).round() as u32)).collect::<Vec<_>>(), [("Electronic", 75), ("Pop", 25)]);
        // "c" (only a broad genre) and "d" have no style; "a" played again has one.
        assert_eq!(sound.unknown, 2);
    }

    #[test]
    fn a_small_party_has_only_what_it_had() {
        let songs: Vec<Track> = (0..30).map(|i| Track { uri: format!("youtube:s{i}"), name: format!("Song {i}"), artists: format!("Artist {}", i % 3), ..Default::default() }).collect();
        let r = demo(&songs, "small", 10_000_000);
        let s = &r.stretch;
        assert_eq!((s.plays.len(), s.people_count()), (6, 2));
        assert!((24..=26).contains(&(s.length() / 60_000)));
        let n = s.night(&r.genres());
        // One chapter, of its one sound; nothing played twice, nothing saved, no peak.
        assert_eq!(n.chapters.len(), 1);
        assert_eq!(n.favourites.again, None);
        assert!(n.favourites.saved.is_empty());
        assert_eq!(n.peak, Some((n.peak.unwrap().0, 4)));
        assert_eq!(n.rows.iter().map(|r| r.who.name.as_str()).collect::<Vec<_>>(), ["jas \u{1f319}", "You"]);
        // An old recap: no time in it, no reactions, no likes; those are left out, not 0.
        let old = demo(&songs, "old", 10_000_000);
        let n = old.stretch.night(&[]);
        assert!(n.rows.iter().all(|r| r.time_in.is_none()) && n.peak.is_none() && n.favourites.loved.is_none() && n.favourites.saved.is_empty());
    }

    #[test]
    fn reactions_are_kept_by_song_sender_and_emoji_within_a_cap() {
        let mut log = Log::default();
        let mut at = 0;
        // No stretch (or no song in it) yet: nothing to land on.
        assert!(!log.react("bo1", "heart", 1));
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 3)]);
        assert!(log.react("bo1", "heart", 2) && log.react("bo1", "heart", 3) && log.react("me1", "heart", 1));
        play(&mut log, &mut at, "r", &[(song("b2", "bo1"), 3)]);
        assert!(log.react("bo1", "heart", 1));
        let now = log.now.as_ref().unwrap();
        assert!(now.reacts_kept);
        assert_eq!(now.reactions, [Reacted { play: 0, from: "bo1".into(), emoji: "heart".into(), n: 5 }, Reacted { play: 0, from: "me1".into(), emoji: "heart".into(), n: 1 }, Reacted { play: 1, from: "bo1".into(), emoji: "heart".into(), n: 1 }]);
        // Past the cap, only what is there counts up.
        let now = log.now.as_mut().unwrap();
        now.reactions.extend((0..MOST_REACTED).map(|i| Reacted { play: 1, from: format!("x{i}"), emoji: "fire".into(), n: 1 }));
        now.reactions.truncate(MOST_REACTED);
        assert!(!log.react("cy1", "wow", 1));
        assert!(log.react("bo1", "heart", 1));
        // And they go with the stretch to its recap, written down and read back.
        log.step(None, at);
        let back: Vec<Recap> = serde_json::from_slice(&serde_json::to_vec(&log.past).unwrap()).unwrap();
        assert_eq!(back[0].stretch.reactions.len(), MOST_REACTED);
        assert_eq!(back[0].stretch.reactions_total(), log.past[0].stretch.reactions_total());
    }

    #[test]
    fn pictures_seen_in_the_party_are_kept_for_its_recap() {
        let mut log = Log::default();
        let mut s = seen("r", 2, Some(song("a1", "host")));
        s.faces = vec![("bo1".into(), std::sync::Arc::new(vec![1, 2, 3, 250]))];
        log.step(Some(&s), 0);
        s.faces = vec![("bo1".into(), std::sync::Arc::new(vec![9, 9]))];
        log.step(Some(&s), 1000);
        s.faces.clear();
        log.step(Some(&s), 2000);
        log.step(None, 3000);
        let r = &log.past[0].stretch;
        assert_eq!(r.face("bo1"), Some(vec![9, 9]));
        assert_eq!(r.face("host"), None);
    }

    #[test]
    fn recaps_kept_before_reactions_still_read() {
        // As 0.5.0-beta.8 wrote them: no reactions, pictures or `reacts_kept`.
        let old = r#"[{"stretch":{"room":"r","me":"me1","hosted":false,"host":"Ana","people":[["host","Ana"],["me1","Me"]],"unnamed":0,"start":1000,"last":400000,
            "plays":[{"key":"youtube:a","track":{"uri":"youtube:a","name":"A","artists":"X"},"mix":null,"by":"host","at":1000,"heard":200000},
                     {"key":"youtube:b","track":{"uri":"youtube:b","name":"B","artists":"Y"},"mix":null,"by":"me1","at":201000,"heard":90000}]},
            "name":null,"saved":true}]"#;
        let now = r#"{"room":"r2","me":"me1","hosted":true,"host":"Me","people":[],"unnamed":0,"start":500000,"last":560000,"plays":[]}"#;
        let dir = std::env::temp_dir().join(format!("noobify-party-log-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("parties.json"), old).unwrap();
        std::fs::write(dir.join("party-now.json"), now).unwrap();
        let (log, ended) = Log::read(&dir, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ended);
        assert_eq!(log.past.len(), 2);
        let r = &log.past[1];
        assert!(r.saved && !r.stretch.reacts_kept && r.stretch.reactions.is_empty() && r.stretch.faces.is_empty());
        // Nothing of reactions, time in it or likes: left out, not counted as none.
        let n = r.stretch.night(&[]);
        assert!(r.stretch.time_in.is_empty() && r.stretch.likes.is_empty() && r.stretch.beats.is_empty());
        assert!(n.peak.is_none() && n.favourites.loved.is_none() && n.rows.iter().all(|r| r.time_in.is_none()));
        assert_eq!(picks(&r.stretch), [("You".to_owned(), 1), ("Ana".to_owned(), 1)]);
        assert_eq!(n.chapters.iter().map(|c| (c.from, c.to, c.style.clone())).collect::<Vec<_>>(), [(0, 2, None)]);
        // The one left in the middle of a party: an empty recap, not a broken one.
        let r = &log.past[0].stretch;
        let n = r.night(&[]);
        assert!(r.plays.is_empty() && n.chapters.is_empty() && n.favourites == Favourites::default());
        assert_eq!(names(&r.everyone()), ["You"]);
    }

    #[test]
    fn each_ones_time_in_the_party_is_their_total_however_often_they_left() {
        let mut log = Log::default();
        let mut at = 0;
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 60)]);
        // Bo leaves for a minute and comes back; no count of it is kept.
        let mut away = seen("r", 1, Some(song("a1", "host")));
        away.people.retain(|(id, _)| id != "bo1");
        for _ in 0..60 {
            log.step(Some(&away), at);
            at += 1000;
        }
        play(&mut log, &mut at, "r", &[(song("b2", "bo1"), 30)]);
        // A sleep counts for no more than a step.
        at += 3_600_000;
        play(&mut log, &mut at, "r", &[(song("b2", "bo1"), 1)]);
        let now = log.now.as_ref().unwrap();
        let ms = |id: &str| now.time_in.iter().find(|(i, _)| i == id).map(|(_, ms)| *ms);
        assert_eq!((ms("host"), ms("me1"), ms("bo1")), (Some(149_000 + LONGEST_STEP), Some(149_000 + LONGEST_STEP), Some(89_000 + LONGEST_STEP)));
        // One who turns out to be another is one total.
        let mut s = now.clone();
        s.rename("bo1", "host");
        assert_eq!(s.time_in, [("host".to_owned(), 238_000 + 2 * LONGEST_STEP), ("me1".to_owned(), 149_000 + LONGEST_STEP)]);
        let rows = s.night(&[]).rows;
        assert_eq!(rows.iter().map(|r| (r.who.name.as_str(), r.time_in)).collect::<Vec<_>>()[0], ("Ana", Some(238_000 + 2 * LONGEST_STEP)));
    }

    #[test]
    fn likes_in_the_party_are_kept_once_each_for_its_songs() {
        let mut log = Log::default();
        assert!(!log.like("bo1", "youtube:a1"), "no stretch yet");
        let mut at = 0;
        // (Each heard past a skip's 30 s: see `Stretch::counted`.)
        play(&mut log, &mut at, "r", &[(song("a1", "host"), 40), (song("b2", "bo1"), 40)]);
        assert!(log.like("bo1", "youtube:a1") && log.like("me1", "youtube:a1") && log.like("bo1", "youtube:b2"));
        assert!(!log.like("bo1", "youtube:a1"), "once each");
        assert!(!log.like("bo1", "youtube:zz"), "a song not in it");
        assert!(!log.like("", "youtube:a1"), "nobody");
        // One who turns out to be another likes it once.
        let mut s = log.now.clone().unwrap();
        s.rename("me1", "bo1");
        assert_eq!(s.likes, [("youtube:a1".to_owned(), "bo1".to_owned()), ("youtube:b2".to_owned(), "bo1".to_owned())]);
        // They go with the stretch to its recap, written down and read back.
        log.step(None, at);
        let back: Vec<Recap> = serde_json::from_slice(&serde_json::to_vec(&log.past).unwrap()).unwrap();
        let saved = back[0].stretch.night(&[]).favourites.saved;
        assert_eq!(saved.iter().map(|(p, who)| (*p, names(who))).collect::<Vec<_>>(), [(0, vec!["Bo", "You"]), (1, vec!["Bo"])]);
    }

    #[test]
    fn the_made_up_recaps_hold_together() {
        let songs: Vec<Track> = (0..30).map(|i| Track { uri: format!("youtube:s{i}"), name: format!("Song {i}"), artists: format!("Artist {}", i % 3), ..Default::default() }).collect();
        let rich = demo(&songs, "rich", 10_000_000);
        assert_eq!((rich.stretch.plays.len(), rich.stretch.people_count()), (30, 6));
        let night = rich.stretch.night(&rich.genres());
        assert!(night.chapters.len() >= 2 && night.peak.is_some() && !night.favourites.saved.is_empty());
        assert!(night.rows.iter().all(|r| r.time_in.is_some()));
        let small = demo(&songs, "small", 10_000_000);
        assert_eq!(small.stretch.plays.len(), 6);
        assert!(!demo(&songs, "old", 10_000_000).stretch.reacts_kept);
        assert_eq!(demo(&songs, "crowd", 10_000_000).stretch.people_count(), 10);
    }

    /// This noobify's own party with nobody else in it, playing `id` (hosting).
    fn alone(id: &str) -> Seen {
        Seen { room: "solo".into(), me: "me1".into(), hosting: true, host: "Me".into(), host_id: "me1".into(), people: vec![("me1".into(), "Me".into())], others: 0, song: Some(song(id, "me1")), playing: true, ..Default::default() }
    }

    #[test]
    fn a_host_alone_in_its_party_has_a_recap_of_what_played() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        for id in ["a1", "b2", "c3"] {
            for _ in 0..60 {
                log.step(Some(&alone(id)), at);
                at += 1000;
            }
        }
        assert_eq!(log.step(None, at), Step::Ended);
        let r = &log.past[0].stretch;
        assert_eq!((r.plays.len(), r.people_count()), (3, 1));
        assert!(r.others().is_empty() && r.hosted);
        assert_eq!(r.mix().0.len(), 3);
    }

    /// Skips (heard under 30 s, the last song aside) count in none of the recap's
    /// figures, picks, sound or favourites, as the mix leaves them out: ten seconds of
    /// a song is not one of the night's songs, nor its artist one of the night's.
    #[test]
    fn skips_under_thirty_seconds_count_in_none_of_the_recaps_figures() {
        let t = |id: &str, artist: &str| Track { uri: format!("youtube:{id}"), name: format!("Song {id}"), artists: artist.into(), ..Default::default() };
        let play = |id: &str, artist: &str, by: &str, at: u64, secs: u64| Play { key: format!("youtube:{id}"), track: t(id, artist), mix: Some(t(id, artist)), by: by.into(), at, heard: secs * 1000 };
        let s = Stretch {
            me: "me1".into(),
            start: 0,
            last: 2_000_000,
            people: vec![("host".into(), "Ana".into()), ("me1".into(), "Me".into())],
            plays: vec![
                play("a", "Kept", "host", 0, 200),
                play("b", "Skipped", "me1", 200_000, 9),
                play("a", "Kept", "host", 210_000, 200),
                play("b", "Skipped", "me1", 410_000, 12),
                play("c", "Last", "me1", 430_000, 20),
            ],
            likes: vec![("youtube:b".into(), "host".into())],
            ..Default::default()
        };
        assert_eq!(s.counted_len(), 3, "the two skips out, the last song in");
        let night = s.night(&[]);
        let artists: Vec<&str> = night.sound.artists.iter().map(|(a, _)| a.as_str()).collect();
        assert!(!artists.contains(&"Skipped") && artists.contains(&"Kept"), "{artists:?}");
        let mine = night.rows.iter().find(|r| r.who.id == "me1").unwrap();
        assert_eq!(mine.picks, 1, "my two skips aren't picks");
        // Played again: only the song heard both times, not the one skipped twice.
        assert_eq!(night.favourites.again.as_ref().map(|(i, n, _)| (s.plays[*i].key.as_str(), *n)), Some(("youtube:a", 2)));
        assert!(night.favourites.saved.is_empty(), "a song saved but skipped isn't among the favourites");
    }

    #[test]
    fn a_party_started_and_ended_alone_with_nothing_heard_leaves_no_recap() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        for _ in 0..10 {
            log.step(Some(&alone("a1")), at);
            at += 1000;
        }
        assert_ne!(log.step(None, at), Step::Ended);
        assert!(log.past.is_empty() && log.now.is_none());
        // Someone else's party, nobody else in it yet: nothing begins.
        log.step(Some(&seen("r", 0, Some(song("a0", "host")))), at);
        assert!(log.now.is_none());
    }

    /// What a noobify sees of its party, by who everyone is (see `Stretch::people`).
    fn seen_as(me: &str, hosting: bool, host: (&str, &str), people: &[(&str, &str)], song: Song) -> Seen {
        let people = people.iter().map(|(i, n)| (i.to_string(), n.to_string())).collect();
        Seen { room: "r".into(), me: me.into(), hosting, host: host.1.into(), host_id: host.0.into(), people, others: 1, song: Some(song), playing: true, ..Default::default() }
    }

    #[test]
    fn a_party_handed_on_counts_its_people_once_and_you_are_one_of_them() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        // This noobify hosts Bo (each song heard past a skip's 30 s)...
        for _ in 0..40 {
            log.step(Some(&seen_as("you123456789", true, ("you123456789", "Me"), &[("you123456789", "Me"), ("bob123456789", "Bo")], song("a1", "you123456789"))), at);
            at += 1000;
        }
        // ...hands the party to Bo (an update), and is back in it as a member.
        for _ in 0..40 {
            log.step(Some(&seen_as("you123456789", false, ("bob123456789", "Bo"), &[("bob123456789", "Bo"), ("you123456789", "Me")], song("b2", "bob123456789"))), at);
            at += 1000;
        }
        assert_eq!(log.step(None, at), Step::Ended);
        let r = &log.past[0].stretch;
        assert_eq!(r.people_count(), 2, "two people, whatever their roles");
        assert_eq!(r.others(), ["Bo"]);
        let mut p = picks(r);
        p.sort();
        assert_eq!(p, [("Bo".to_owned(), 1), ("You".to_owned(), 1)]);
        assert!(r.hosted, "this noobify hosted it, first");
    }

    #[test]
    fn you_are_one_person_all_through_a_stretch_begun_by_ids_of_before() {
        let mut log = Log::default();
        let mut at = 1_000_000;
        // Begun as a noobify before kept it, by the ids of the party then (each song
        // heard past a skip's 30 s)...
        for _ in 0..40 {
            log.step(Some(&seen("r", 2, Some(song("a1", "me1")))), at);
            at += 1000;
        }
        // ...and on by who everyone is.
        for _ in 0..40 {
            log.step(Some(&seen_as("you123456789", false, ("ana123456789", "Ana"), &[("ana123456789", "Ana"), ("you123456789", "Me")], song("b2", "you123456789"))), at);
            at += 1000;
        }
        log.step(None, at);
        let r = &log.past[0].stretch;
        assert_eq!(picks(r), [("You".to_owned(), 2)]);
        assert!(r.people.iter().all(|(i, _)| i != "me1"));
        assert_eq!(r.everyone().iter().filter(|p| p.name == "You").count(), 1);
    }

    #[test]
    fn a_stretch_waits_for_noobify_going_back_into_its_party() {
        let mut log = Log::default();
        log.step(Some(&seen("r", 2, Some(song("a1", "host")))), 1_000_000);
        log.step(Some(&seen("r", 2, Some(song("a1", "host")))), 1_001_000);
        let dir = std::env::temp_dir().join(format!("noobify-party-log-hold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        log.write_now(&dir);
        // Back after an update: the stretch goes on, no recap.
        let (held, ended) = Log::read(&dir, true);
        assert!(!ended && held.past.is_empty());
        assert_eq!(held.now.as_ref().map(|n| n.start), Some(1_000_000));
        // Otherwise it ended when it was last written down.
        let (read, ended) = Log::read(&dir, false);
        assert!(ended && read.now.is_none() && read.past.len() == 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The recaps and the party going on, as 0.5.0 (`update::FLOOR`) wrote them, still
    /// read: the one left going is ended into a recap, the kept one is whole.
    #[test]
    fn parties_written_by_the_oldest_kept_version_still_read() {
        let dir = std::env::temp_dir().join(format!("noobify-party-log-golden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("parties.json"), include_str!("fixtures/golden-0.5.0/parties.json")).unwrap();
        std::fs::write(dir.join("party-now.json"), include_str!("fixtures/golden-0.5.0/party-now.json")).unwrap();
        let (log, ended) = Log::read(&dir, false);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ended);
        assert_eq!(log.past.len(), 2);
        let now = &log.past[0].stretch;
        assert_eq!((now.room.as_str(), now.me.as_str(), now.host.as_str(), now.plays.len()), ("party-1234", "me-id", "Mara", 1));
        assert_eq!(now.plays[0].key, "youtube:dQw4w9WgXcQ");
        let kept = &log.past[1];
        assert_eq!((kept.name.as_deref(), kept.saved, kept.stretch.plays.len()), (Some("Friday night"), true, 1));
        assert!(kept.stretch.reacts_kept && kept.stretch.reactions.len() == 1);
        assert!(!kept.stretch.night(&[]).chapters.is_empty());
    }
}
