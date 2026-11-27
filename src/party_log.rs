//! What played in a listening party while this noobify was in it, kept here and
//! nowhere else: each song, who in the party picked it, when it played and how long it
//! was heard here. Nothing of it goes to the relay or to anyone.
//!
//! A stretch begins once someone else is in the party with this noobify (a host alone
//! in a party it started has none yet), and ends when this noobify is out of it, however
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
}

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

/// A count of someone's (picks, reactions), the most first.
#[derive(Clone, Debug, PartialEq)]
pub struct Tally {
    pub who: Person,
    pub n: usize,
}

/// The song of the party: the one most reacted to, or, with no reactions, the one
/// heard longest.
#[derive(Clone, Debug, PartialEq)]
pub struct Anthem {
    /// Which of `Stretch::plays` (its first play, when it played more than once).
    pub play: usize,
    /// The reactions it got in all, and its most sent emoji.
    pub reactions: u32,
    pub emoji: Option<String>,
    /// How long it was heard in all (ms).
    pub heard: u64,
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
            self.end();
            step = Step::Ended;
        }
        let Some(s) = seen else { return step };
        if self.now.is_none() {
            if s.others == 0 {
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
                Some(c) => changed |= c,
                None => self.early.push(e),
            }
        }
        changed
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
    fn end(&mut self) {
        if let Some(now) = self.now.take() {
            self.past.insert(0, Recap { stretch: now, name: crate::along::room_name(), saved: false });
            self.past.truncate(KEPT);
        }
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

    /// Counts by person (`(their id, how many)`, as often as each comes), told apart by
    /// name (one id can change hands): the most first, then in the order they first came.
    fn tally<'a>(&self, items: impl Iterator<Item = (&'a str, usize)>) -> Vec<Tally> {
        let mut all: Vec<Tally> = Vec::new();
        for (id, n) in items {
            let name = self.name_of(id);
            match all.iter_mut().find(|t| t.who.name == name) {
                Some(t) => t.n += n,
                None => all.push(Tally { who: Person { id: id.to_owned(), name }, n }),
            }
        }
        all.sort_by(|a, b| b.n.cmp(&a.n));
        all
    }

    /// How many songs each one picked (see `tally`).
    pub fn pickers(&self) -> Vec<Tally> {
        self.tally(self.plays.iter().map(|p| (p.by.as_str(), 1)))
    }

    /// How many reactions each one sent (see `tally`).
    pub fn reactors(&self) -> Vec<Tally> {
        self.tally(self.reactions.iter().map(|r| (r.from.as_str(), r.n as usize)))
    }

    /// The party's DJ: who picked the most, with how many. Tied, they share it.
    pub fn dj(&self) -> Option<(Vec<Person>, usize)> {
        first_place(self.pickers())
    }

    /// Who reacted the most, with how many. Tied, they share it.
    pub fn top_reactors(&self) -> Option<(Vec<Person>, usize)> {
        first_place(self.reactors())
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

    /// The emoji of the night: the one sent most, with how many; on a tie, the one sent
    /// first.
    pub fn emoji_of_the_night(&self) -> Option<(String, u64)> {
        self.emoji_counts(|_| true).into_iter().next()
    }

    /// The reactions a play got, by emoji, the most first.
    pub fn reactions_on(&self, play: usize) -> Vec<(String, u64)> {
        self.emoji_counts(|p| p == play)
    }

    /// The party's anthem: the song most reacted to; with no reactions at all, the one
    /// heard longest. A song played twice counts as one; on a tie, the one played first.
    pub fn anthem(&self) -> Option<Anthem> {
        let mut songs: Vec<Anthem> = Vec::new();
        let mut of_play: Vec<usize> = Vec::with_capacity(self.plays.len());
        for (i, p) in self.plays.iter().enumerate() {
            let at = match songs.iter().position(|a| self.plays[a.play].key == p.key) {
                Some(at) => at,
                None => {
                    songs.push(Anthem { play: i, reactions: 0, emoji: None, heard: 0 });
                    songs.len() - 1
                }
            };
            songs[at].heard += p.heard;
            of_play.push(at);
        }
        for r in &self.reactions {
            if let Some(&at) = of_play.get(r.play) {
                songs[at].reactions = songs[at].reactions.saturating_add(r.n);
            }
        }
        let reacted = songs.iter().any(|a| a.reactions > 0);
        let score = |a: &Anthem| if reacted { a.reactions as u64 } else { a.heard };
        let best = songs.iter().map(score).max()?;
        let mut anthem = songs.iter().find(|a| score(a) == best)?.clone();
        if reacted {
            let key = &self.plays[anthem.play].key;
            anthem.emoji = self.emoji_counts(|p| self.plays.get(p).is_some_and(|p| p.key == *key)).into_iter().next().map(|(e, _)| e);
        }
        Some(anthem)
    }

    /// Someone's picture as it was last seen in the party, if they had one.
    pub fn face(&self, id: &str) -> Option<Vec<u8>> {
        self.faces.iter().find(|(i, _)| i == id).and_then(|(_, text)| crate::along::unbase64(text))
    }

    /// The artist most played in it, by its songs' lead artists, with how many of
    /// theirs played; the first to get there on a tie.
    pub fn top_artist(&self) -> Option<(String, usize)> {
        let mut count: Vec<(String, usize)> = Vec::new();
        for p in &self.plays {
            let lead = crate::stats::first_artist(&p.track);
            let lead = lead.as_str();
            if lead.is_empty() {
                continue;
            }
            match count.iter_mut().find(|(a, _)| a.eq_ignore_ascii_case(lead)) {
                Some(a) => a.1 += 1,
                None => count.push((lead.to_owned(), 1)),
            }
        }
        let most = count.iter().map(|(_, n)| *n).max()?;
        count.into_iter().find(|(_, n)| *n == most)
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

/// Who is first in `tally` (the most first) and with how many: everyone tied for it,
/// as people share a first place; nobody when none has any.
fn first_place(tally: Vec<Tally>) -> Option<(Vec<Person>, usize)> {
    let most = tally.first().map(|t| t.n).filter(|n| *n > 0)?;
    Some((tally.into_iter().take_while(|t| t.n == most).map(|t| t.who).collect(), most))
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
        let ended = left.is_some();
        if let Some(left) = left {
            log.now = Some(left);
            log.end();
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
/// party, shown (and kept only in memory). `rich`: six people, 24 songs and reactions;
/// `small`: two minutes, one song, nobody reacting; `old`: one kept before reactions
/// were (and pictures); `crowd`: ten people with long names, songs without covers, you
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

/// The made-up recap `demo_recap` shows, ending at `end`.
pub(crate) fn demo(songs: &[Track], how: &str, end: u64) -> Recap {
    // (The showcase's friends and pictures, when a test run has them: see `show_set`.)
    let shown: Vec<(String, Option<Vec<u8>>)> = crate::show_set().map(|s| s.party.iter().map(|f| (f.name.clone(), crate::show_bytes(&f.picture).and_then(|b| crate::profile::shrunk(&b, u32::MAX)))).collect()).unwrap_or_default();
    let names: Vec<String> = match how {
        "crowd" => ["Maximilian Alexander-Featherstone", "Anastasia Wolkonsky-Bergström", "Jules", "Bartholomew \"Bart\" Okonkwo-Lindqvist", "Theo", "Priyanka Ramaswamy-Delacroix", "Sam", "Christopher-Jean Montgomery III", "Ines"].map(str::to_owned).to_vec(),
        _ if shown.len() >= 5 => shown.iter().map(|(n, _)| n.clone()).collect(),
        _ => ["Mara", "Jules", "Theo", "Priya", "Sam"].map(str::to_owned).to_vec(),
    };
    let ids: Vec<String> = std::iter::once("host".to_owned()).chain((1..names.len()).map(|i| format!("f{i}"))).collect();
    let mut people: Vec<(String, String)> = ids.iter().cloned().zip(names.iter().cloned()).collect();
    people.insert(1, ("me".to_owned(), "You".to_owned()));
    let faces = if how == "old" { Vec::new() } else { ids.iter().zip(&shown).filter_map(|(id, (_, pic))| Some((id.clone(), crate::along::base64(pic.as_ref()?)))).collect() };
    // Who picked each song, and how long it was heard (s).
    let (by, heard): (Vec<&str>, Vec<u64>) = match how {
        "small" => (vec!["host"], vec![110]),
        "old" => (vec!["host", "f1", "me", "host", "f2", "host", "f1", "host"], vec![200; 8]),
        "crowd" => ((0..14).map(|i| ["host", "f1", "f2", "me", "f3", "f4", "f5", "f6", "f7", "f8"][i % 10]).collect(), (0..14).map(|i| if i == 5 { 20 } else { 180 }).collect()),
        _ => {
            let by = ["host", "f1", "me", "host", "f2", "f3", "host", "f1", "f4", "me", "host", "f2", "f1", "host", "f3", "me", "f4", "host", "f1", "f2", "host", "me", "f3", "host"];
            (by.to_vec(), (0..24).map(|i| if i == 6 || i == 15 { 24 } else { 150 + (i as u64 * 37) % 90 }).collect())
        }
    };
    let length: u64 = if how == "small" { 120_000 } else { heard.iter().sum::<u64>() * 1000 + 60_000 };
    let start = end - length;
    let mut at = start + 5_000;
    let count = songs.len().max(1);
    let plays = by.iter().zip(&heard).enumerate().map(|(i, (by, secs))| {
        let mut t = songs.get(i % count).cloned().unwrap_or_else(|| Track { uri: format!("youtube:demo{i}"), name: format!("Song {i}"), artists: "Someone".into(), ..Default::default() });
        if how == "crowd" {
            t.art = None;
        }
        let mix = (i != 4).then(|| t.clone());
        let p = Play { key: format!("{}#{}", t.uri, i % count), track: t, mix, by: (*by).to_owned(), at, heard: secs * 1000 };
        at += secs * 1000 + 2000;
        p
    }).collect();
    let mut reactions = Vec::new();
    if how == "rich" || how.is_empty() {
        // A night of reactions: fire for the ninth song most of all.
        let words = ["fire", "heart", "laugh", "hands", "skull", "wow", "notes", "cry"];
        for play in 0..by.len() {
            for (k, from) in ["host", "me", "f1", "f2", "f3", "f4"].iter().enumerate() {
                let roll = (play * 7 + k * 13) % 11;
                if roll < 4 {
                    let emoji = words[(play + k * 3 + roll) % if play % 3 == 0 { 3 } else { 8 }];
                    let n = 1 + ((play + k) % 3) as u32 + if *from == "f1" { 2 } else { 0 };
                    reactions.push(Reacted { play, from: (*from).to_owned(), emoji: emoji.to_owned(), n });
                }
            }
        }
        reactions.push(Reacted { play: 8, from: "f2".into(), emoji: "fire".into(), n: 14 });
        reactions.push(Reacted { play: 8, from: "me".into(), emoji: "fire".into(), n: 6 });
    }
    let stretch = Stretch { room: "noobify-demo".into(), me: "me".into(), hosted: false, host: names[0].clone(), host_id: String::new(), people, unnamed: 0, start, last: end, plays, reactions, reacts_kept: how != "old", faces };
    Recap { stretch, name: None, saved: false }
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
        Seen { room: room.into(), me: "me1".into(), hosting: false, host: "Ana".into(), host_id: String::new(), people, unnamed: 0, faces: Vec::new(), others, song, playing: true }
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
        assert_eq!(r.stretch.top_artist(), Some(("Artist a".to_owned(), 1)));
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
        assert_eq!(picks(&log.past[0].stretch), [("Ana".to_owned(), 4), ("Bo".to_owned(), 3), ("You".to_owned(), 1)]);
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

    fn picks(s: &Stretch) -> Vec<(String, usize)> {
        s.pickers().into_iter().map(|t| (t.who.name, t.n)).collect()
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
    fn the_dj_picked_the_most_and_a_tie_is_shared() {
        let s = stretch(&[("a", "host", 60), ("b", "bo1", 60), ("c", "host", 60), ("d", "me1", 60), ("e", "bo1", 60)]);
        let (djs, n) = s.dj().unwrap();
        assert_eq!((names(&djs), n), (vec!["Ana", "Bo"], 2));
        assert_eq!(picks(&s), [("Ana".to_owned(), 2), ("Bo".to_owned(), 2), ("You".to_owned(), 1)]);
        let s = stretch(&[("a", "me1", 60), ("b", "me1", 60), ("c", "host", 60)]);
        let (djs, n) = s.dj().unwrap();
        assert_eq!((names(&djs), n), (vec!["You"], 2));
        assert_eq!(stretch(&[]).dj(), None);
        // Everyone, the host first and you among them, picks or not.
        assert_eq!(names(&s.everyone()), ["Ana", "You", "Bo", "Cy"]);
    }

    #[test]
    fn the_anthem_is_the_song_most_reacted_to_else_the_one_heard_longest() {
        let mut s = stretch(&[("a", "host", 200), ("b", "bo1", 100), ("a", "me1", 50), ("c", "cy1", 300)]);
        // Nobody reacted: the one heard longest, a song played twice as one.
        assert_eq!(s.anthem(), Some(Anthem { play: 3, reactions: 0, emoji: None, heard: 300_000 }));
        let mut again = s.clone();
        again.plays[2].heard = 120_000;
        assert_eq!(again.anthem().map(|a| (a.play, a.heard)), Some((0, 320_000)));
        // Reactions: the song with the most, wherever they landed on it, and its emoji.
        react(&mut s, 0, "bo1", "heart", 2);
        react(&mut s, 2, "cy1", "fire", 3);
        react(&mut s, 2, "bo1", "fire", 1);
        react(&mut s, 1, "host", "laugh", 5);
        assert_eq!(s.anthem(), Some(Anthem { play: 0, reactions: 6, emoji: Some("fire".into()), heard: 250_000 }));
        // A tie goes to the song played first.
        react(&mut s, 1, "host", "wow", 1);
        assert_eq!(s.anthem().map(|a| (a.play, a.emoji)), Some((0, Some("fire".into()))));
        assert_eq!(stretch(&[]).anthem(), None);
    }

    #[test]
    fn the_emoji_of_the_night_and_who_reacted_most() {
        let mut s = stretch(&[("a", "host", 60), ("b", "bo1", 60)]);
        assert_eq!((s.emoji_of_the_night(), s.top_reactors(), s.reactions_total()), (None, None, 0));
        react(&mut s, 0, "bo1", "skull", 3);
        react(&mut s, 0, "me1", "heart", 2);
        react(&mut s, 1, "me1", "heart", 1);
        react(&mut s, 1, "cy1", "fire", 1);
        // Skulls and hearts tie at three: the one sent first.
        assert_eq!(s.emoji_of_the_night(), Some(("skull".to_owned(), 3)));
        // You and Bo tie at three: you share it.
        let (who, n) = s.top_reactors().unwrap();
        assert_eq!((names(&who), n), (vec!["Bo", "You"], 3));
        react(&mut s, 1, "me1", "fire", 1);
        let (who, n) = s.top_reactors().unwrap();
        assert_eq!((names(&who), n), (vec!["You"], 4));
        assert_eq!(s.reactions_total(), 8);
        assert_eq!(s.reactions_on(1), [("fire".to_owned(), 2), ("heart".to_owned(), 1)]);
        // Someone the relay couldn't name counts, as someone.
        react(&mut s, 1, "", "notes", 9);
        assert_eq!(names(&s.top_reactors().unwrap().0), ["Someone"]);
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
        // Its anthem is the song heard longest; nothing of reactions.
        assert_eq!(r.stretch.anthem().map(|a| (a.play, a.reactions)), Some((0, 0)));
        assert_eq!((r.stretch.emoji_of_the_night(), r.stretch.top_reactors()), (None, None));
        assert_eq!(names(&r.stretch.dj().unwrap().0), ["Ana", "You"]);
        // The one left in the middle of a party: an empty recap, not a broken one.
        let r = &log.past[0].stretch;
        assert!(r.plays.is_empty() && r.anthem().is_none() && r.dj().is_none());
        assert_eq!(names(&r.everyone()), ["You"]);
    }

    #[test]
    fn the_made_up_recaps_hold_together() {
        let songs: Vec<Track> = (0..30).map(|i| Track { uri: format!("youtube:s{i}"), name: format!("Song {i}"), artists: format!("Artist {}", i % 3), ..Default::default() }).collect();
        let rich = demo(&songs, "rich", 10_000_000);
        assert_eq!((rich.stretch.plays.len(), rich.stretch.people_count()), (24, 6));
        assert_eq!(rich.stretch.emoji_of_the_night().map(|e| e.0), Some("fire".to_owned()));
        assert_eq!(rich.stretch.anthem().map(|a| a.play), Some(8));
        let small = demo(&songs, "small", 10_000_000);
        assert_eq!((small.stretch.plays.len(), small.stretch.length(), small.stretch.reactions_total()), (1, 120_000, 0));
        assert!(!demo(&songs, "old", 10_000_000).stretch.reacts_kept);
        assert_eq!(demo(&songs, "crowd", 10_000_000).stretch.people_count(), 10);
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
        // This noobify hosts Bo...
        for _ in 0..30 {
            log.step(Some(&seen_as("you123456789", true, ("you123456789", "Me"), &[("you123456789", "Me"), ("bob123456789", "Bo")], song("a1", "you123456789"))), at);
            at += 1000;
        }
        // ...hands the party to Bo (an update), and is back in it as a member.
        for _ in 0..30 {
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
        // Begun as a noobify before kept it, by the ids of the party then...
        for _ in 0..20 {
            log.step(Some(&seen("r", 2, Some(song("a1", "me1")))), at);
            at += 1000;
        }
        // ...and on by who everyone is.
        for _ in 0..20 {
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
}
