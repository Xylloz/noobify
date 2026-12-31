//! What a listening party says to each other: words that last as long as the party does,
//! in this noobify's memory and the relay's alone, never on a disk of either.
//!
//! The room's connection (see `along`) hands every message here once its words about the
//! song are dealt with (`heard`), which only puts it in a short queue: nothing is cleaned,
//! laid out or drawn there, so no amount of talk holds up the music. The window takes them
//! from it as it draws (`Chat::step`). What is said here goes the other way (`outgoing`),
//! after whatever that connection had to say of the song.
//!
//! What anyone says is plain words: cleaned of what hides, turns round or piles up in them
//! (`said`), here before they go and again as they come, held to `MOST` letters and to a
//! few at a time (`Bucket`), and never read as a link, a picture's address or anything
//! else to open. Only a song named beside them can be clicked, and that adds it to the
//! party's queue.
//!
//! Only a relay that says it has a chat (`"chat": true`) is sent any of it. An older
//! noobify in the party reads none of it. The words themselves:
//!
//!   out  {"chat": {"text", "track"?: {"id", "title", "artist"}, "n"}}, {"typing": true},
//!        {"chat_mod": {"mute": id, "on": bool} | {"clear": true} | {"enabled": bool}}
//!   in   {"chat": {"id", "from", "name"?, "text", "track"?, "n"?}}, {"chats": [the same]},
//!        {"typing": {"from"}}, {"chat_cleared": true}, {"chat_error", "n"?},
//!        {"chat_enabled", "chat_muted"?, "chat_mutes"?}

use crate::Locked as _;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation as _;

/// The longest one may be, in letters; and how many lines are kept here.
pub const MOST: usize = 240;
const MOST_ROWS: usize = 160;
/// How long someone is said to be typing after they last did, and how often it is said of
/// oneself.
pub const TYPING_FOR: f64 = 3.0;
const TYPING_EVERY: f64 = 1.5;
/// How long a bubble stays, and then takes to go.
pub const BUBBLE_FOR: f64 = 4.5;
pub const BUBBLE_FADE: f64 = 0.35;
/// The most bubbles waiting their turn: one shows at a time, and for this long at least.
const BUBBLES: usize = 4;
pub const TURN: f64 = 1.8;
/// How long one said here waits to be heard back before it is handed back to be sent again.
const ANSWERED_IN: f64 = 6.0;
/// The most words waiting for the window to take them.
const MOST_HEARD: usize = 256;
/// Those of one sender waiting their turn (see `Bucket`): past it, more are let go.
const MOST_HELD: usize = 12;
/// How long the room has a word of a party's mood for, before another sets it off.
const PARTY_AGAIN: f64 = 8.0;

/// Someone's words as they may be shown: nothing hidden in them, none turned round, two
/// marks at most on any letter, on one line, `most` letters long at most.
pub fn said(s: &str, most: usize) -> String {
    let head: String = s.chars().take(most * 8).collect();
    let mut out = String::new();
    let mut marks = 0;
    for c in crate::along::clean(&head, most * 4).chars() {
        marks = if mark(c) { marks + 1 } else { 0 };
        if marks <= 2 {
            out.push(c);
        }
    }
    let cut: String = out.chars().take(most).collect();
    cut.trim_end_matches(['\u{200d}', ' ']).to_owned()
}

/// Whether `c` is drawn on the letter before it.
fn mark(c: char) -> bool {
    if (c as u32) < 0x300 || c == '\u{200d}' || matches!(c, '\u{1f3fb}'..='\u{1f3ff}') {
        return false;
    }
    let mut two = String::from("a");
    two.push(c);
    two.graphemes(true).count() == 1
}

/// Three at once, and three more every two seconds: what anyone may say, here as at the relay.
#[derive(Clone, Copy, Debug)]
pub struct Bucket {
    left: f64,
    at: f64,
}

impl Default for Bucket {
    fn default() -> Self {
        Bucket { left: Self::BURST, at: 0.0 }
    }
}

impl Bucket {
    pub const BURST: f64 = 3.0;
    pub const PER_SEC: f64 = 1.5;

    pub fn take(&mut self, now: f64) -> bool {
        self.left = (self.left + (now - self.at).max(0.0) * Self::PER_SEC).min(Self::BURST);
        self.at = now;
        // (A hair less than one is one: thirds of a second don't add up.)
        let may = self.left >= 1.0 - 1e-9;
        if may {
            self.left = (self.left - 1.0).max(0.0);
        }
        may
    }
}

/// A song named beside someone's words: enough to find it again here, and nothing to fetch.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
}

impl Song {
    fn read(v: &Value) -> Option<Song> {
        let id = v["id"].as_str().filter(|id| names_song(id))?.to_owned();
        let title = said(v["title"].as_str()?, 120);
        (!title.is_empty()).then(|| Song { id, title, artist: said(v["artist"].as_str().unwrap_or_default(), 120) })
    }

    /// `t` as a song others can find too; `None` for a file of this PC's.
    pub fn of(t: &crate::api::Track) -> Option<Song> {
        Song::read(&json!({"id": t.uri, "title": t.name, "artist": t.artists}))
    }

    /// The song itself, for the party's queue.
    pub fn track(&self) -> Option<crate::api::Track> {
        crate::along::song_named(&self.id, &self.title, &self.artist)
    }
}

/// Whether `id` names a song of a service (as the relay has it), and nothing else at all.
fn names_song(id: &str) -> bool {
    ["youtube:", "soundcloud:", "spotify:track:"].iter().filter_map(|s| id.strip_prefix(s)).any(|rest| (1..=80).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-')))
}

/// Something someone said.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    id: String,
    /// Their id in the party ("" for a host who left).
    pub from: String,
    /// What they were called when they said it.
    pub name: String,
    pub text: String,
    pub song: Option<Song>,
    pub mine: bool,
    /// Said here and not heard back yet: its number, and when.
    waits: Option<(u64, f64)>,
}

impl Line {
    pub fn waiting(&self) -> bool {
        self.waits.is_some()
    }

    fn read(v: &Value) -> Option<Line> {
        let text = said(v["text"].as_str().unwrap_or_default(), MOST);
        let song = Song::read(&v["track"]);
        if text.is_empty() && song.is_none() {
            return None;
        }
        Some(Line { id: v["id"].as_str().unwrap_or_default().chars().take(40).collect(), from: who(&v["from"]), name: said(v["name"].as_str().unwrap_or_default(), 40), text, song, mine: false, waits: None })
    }
}

/// Someone's id in the party, as the relay says it.
fn who(v: &Value) -> String {
    v.as_str().filter(|f| f.len() <= 16 && f.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or_default().to_owned()
}

/// One row of the chat.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Line(Line),
    /// The party's song changed, to this one.
    Playing(String),
}

/// A word from the room for the window to take up.
#[derive(Debug)]
enum Word {
    /// In the room (again): what it says next of before is of before now.
    In,
    Line(Value),
    Lines(Vec<Value>),
    Typing(String),
    Playing(String, String),
    Cleared,
    /// The party is over for this noobify.
    Over,
    /// The party has another host.
    NewHost,
    No(&'static str, Option<u64>),
}

/// The chat's rules as the relay last said them, and what the host here had them be.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// The relay has a chat.
    pub here: bool,
    /// The host turned it off.
    pub off: bool,
    /// The host muted this noobify in it.
    pub muted: bool,
    /// Who is muted in it, for the host.
    pub mutes: Vec<String>,
    /// Back in the room as its host: as it was here goes, over what the relay has.
    again: bool,
    /// Who those muted are in the party (see `along::Member::who`), so they stay it by another id.
    who: Vec<String>,
}

static RULES: Mutex<Rules> = Mutex::new(Rules { here: false, off: false, muted: false, mutes: Vec::new(), again: false, who: Vec::new() });
static HEARD: Mutex<VecDeque<Word>> = Mutex::new(VecDeque::new());
static OUT: Mutex<Vec<(Instant, Value)>> = Mutex::new(Vec::new());

fn rules_now() -> MutexGuard<'static, Rules> {
    RULES.locked()
}

pub fn rules() -> Rules {
    rules_now().clone()
}

/// Whether there is a chat to show: in a party, on a relay that has one.
pub fn on() -> bool {
    rules_now().here && (crate::along::following().is_some() || crate::along::started())
}

fn queue(word: Word) {
    let mut heard = HEARD.locked();
    if heard.len() >= MOST_HEARD {
        // (Of the talk the oldest goes; never a word of how the chat is.)
        let old = heard.iter().position(|w| matches!(w, Word::Line(_) | Word::Lines(_) | Word::Typing(_)));
        heard.remove(old.unwrap_or(0));
    }
    heard.push_back(word);
    drop(heard);
    crate::remote::repaint();
}

/// What the room said, for anything of the chat in it (see `along`'s `heard`). Nothing here
/// waits, nor looks at the words themselves: what is after it on the connection may be the song.
pub fn heard(v: &Value) {
    if v["chat"] == true {
        rules_now().here = true;
    }
    if let Some(on) = v["chat_enabled"].as_bool() {
        rules_heard(on, v["chat_muted"] == true, v["chat_mutes"].as_array());
    }
    if v["chat"].is_object() {
        queue(Word::Line(v["chat"].clone()));
    } else if let Some(lines) = v["chats"].as_array() {
        queue(Word::Lines(lines.iter().take(8).cloned().collect()));
    } else if v["typing"].is_object() {
        queue(Word::Typing(who(&v["typing"]["from"])));
    } else if v["chat_cleared"] == true {
        queue(Word::Cleared);
    } else if let Some(why) = v["chat_error"].as_str() {
        let words = match why {
            "slow" => "One moment: three messages every two seconds",
            "muted" => "The host muted you in this chat",
            "off" => "The host turned the chat off",
            "not_host" => "Only the party's host can do that",
            "empty" => "There was nothing in that message to show",
            _ => "That message didn't go through",
        };
        queue(Word::No(words, v["n"].as_u64()));
    }
}

fn rules_heard(on: bool, muted: bool, mutes: Option<&Vec<Value>>) {
    let mutes: Vec<String> = mutes.into_iter().flatten().take(64).map(who).filter(|id| !id.is_empty()).collect();
    let mut r = rules_now();
    r.here = true;
    if std::mem::take(&mut r.again) {
        // The room may have started afresh meanwhile: as the host had it, it is again.
        let missing: Vec<String> = r.mutes.iter().filter(|id| !mutes.contains(id)).cloned().collect();
        let mut out: Vec<Value> = missing.iter().map(|id| json!({"chat_mod": {"mute": id, "on": true}})).collect();
        if r.off && on {
            out.push(json!({"chat_mod": {"enabled": false}}));
        }
        if !out.is_empty() {
            drop(r);
            return tell_all(out);
        }
    }
    let shut = !on && !r.off;
    (r.off, r.muted, r.mutes) = (!on, muted, mutes);
    drop(r);
    if shut {
        queue(Word::Cleared);
    }
    crate::remote::repaint();
}

/// In the room, on a new connection. What its relay has is heard anew.
pub fn came_in(hosting: bool) {
    let mut r = rules_now();
    r.here = false;
    r.again = hosting && (r.off || !r.mutes.is_empty());
    drop(r);
    queue(Word::In);
}

/// The party is over, or left: nothing of it stays.
pub fn over() {
    *rules_now() = Rules::default();
    OUT.locked().clear();
    HEARD.locked().clear();
    queue(Word::Over);
}

/// The party goes on with another host.
pub fn new_host() {
    queue(Word::NewHost);
}

/// The party's song is `uri` now, called `title`.
pub fn playing(uri: &str, title: &str) {
    queue(Word::Playing(uri.to_owned(), title.chars().take(400).collect()));
}

/// Someone said who they are to the host here: one it muted stays so, by whatever id.
pub fn hello(id: &str, who: &str) {
    let r = rules_now();
    if !who.is_empty() && r.who.iter().any(|w| w == who) && !r.mutes.iter().any(|m| m == id) {
        drop(r);
        tell(json!({"chat_mod": {"mute": id, "on": true}}));
    }
}

fn tell(msg: Value) {
    tell_all(vec![msg]);
}

fn tell_all(msgs: Vec<Value>) {
    let now = Instant::now();
    let mut out = OUT.locked();
    // (The demo's friends aren't there: what would go to them is heard back at once.)
    if crate::along::demo() {
        drop(out);
        return demo::echo(msgs);
    }
    out.extend(msgs.into_iter().map(|m| (now, m)));
    let extra = out.len().saturating_sub(64);
    out.drain(..extra);
    drop(out);
    crate::along::wake();
}

/// What is to be told the room: how the host has the chat, what is said, that one types. Said
/// after the song (see `along`), a few at a time; none of it once it is `ANSWERED_IN` old.
pub fn outgoing() -> Vec<String> {
    let mut out = OUT.locked();
    if out.is_empty() {
        return Vec::new();
    }
    out.retain(|(at, _)| at.elapsed() < Duration::from_secs_f64(ANSWERED_IN));
    if !rules_now().here {
        return Vec::new();
    }
    let n = out.len().min(8);
    out.drain(..n).map(|(_, m)| m.to_string()).collect()
}

/// The host's say: `id` (who they are in the party: `who`) muted in the chat, or not.
pub fn mute(id: &str, who: &str, on: bool) {
    let mut r = rules_now();
    r.who.retain(|w| w != who);
    if on && !who.is_empty() {
        r.who.push(who.to_owned());
    }
    drop(r);
    tell(json!({"chat_mod": {"mute": id, "on": on}}));
}

/// The host's say: all that was said gone, for everyone.
pub fn clear() {
    tell(json!({"chat_mod": {"clear": true}}));
}

/// The host's say: a chat for the room, or none.
pub fn enable(on: bool) {
    tell(json!({"chat_mod": {"enabled": on}}));
}

/// Whether the chat is muted here (the setting): nothing of it comes up by itself.
static MUTED: OnceLock<AtomicBool> = OnceLock::new();

fn muted_flag() -> &'static AtomicBool {
    MUTED.get_or_init(|| AtomicBool::new(crate::config::load().chat_muted))
}

pub fn muted() -> bool {
    muted_flag().load(Ordering::Relaxed)
}

pub fn set_muted(on: bool) {
    muted_flag().store(on, Ordering::Relaxed);
    crate::config::update(|c| c.chat_muted = on);
    if on {
        chat().hush();
        crate::hue::pulse(None);
    }
}

/// What someone says beside their picture.
#[derive(Clone, Debug)]
pub struct Bubble {
    pub from: String,
    pub name: String,
    pub text: String,
    pub song: Option<String>,
    pub born: f64,
}

impl Bubble {
    /// How much of it shows at `now`: all, then less, then none.
    pub fn shows(&self, now: f64) -> f32 {
        (1.0 - (now - self.born - BUBBLE_FOR) / BUBBLE_FADE).clamp(0.0, 1.0) as f32
    }
}

/// Who is in the party, for `Chat::step`.
#[derive(Default)]
pub struct People {
    pub me: String,
    pub names: Vec<(String, String)>,
}

impl People {
    fn name(&self, id: &str) -> Option<&str> {
        self.names.iter().find(|(i, _)| i == id).map(|(_, n)| n.as_str())
    }
}

/// What came of saying something (see `Chat::say`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said {
    Sent,
    /// A word for noobify itself, done here.
    Party,
    Nothing,
    Slow,
    Refused,
}

/// The chat as the window has it.
#[derive(Default)]
pub struct Chat {
    pub rows: VecDeque<Row>,
    /// Where in `rows` what was said before this noobify came in goes.
    before: usize,
    /// Said faster than anyone may: each waits its turn.
    held: VecDeque<Line>,
    buckets: HashMap<String, Bucket>,
    mine: Bucket,
    next: u64,
    song: String,
    typing: Vec<(String, String, f64)>,
    typed: Option<f64>,
    pub unread: usize,
    pub bubbles: Vec<Bubble>,
    pub draft: String,
    pub attached: Option<Song>,
    notice: Option<(&'static str, f64)>,
    /// Just opened: it is written in at once.
    pub focus: bool,
    /// The chat is in sight this frame, and was the last.
    pub open: bool,
    reading: bool,
    /// Who last set the party off, and when.
    pub party: Option<(String, f64)>,
}

static CHAT: Mutex<Option<Chat>> = Mutex::new(None);

pub struct Held(MutexGuard<'static, Option<Chat>>);

impl std::ops::Deref for Held {
    type Target = Chat;
    fn deref(&self) -> &Chat {
        // (`chat` puts one there.)
        self.0.as_ref().unwrap()
    }
}

impl std::ops::DerefMut for Held {
    fn deref_mut(&mut self) -> &mut Chat {
        self.0.get_or_insert_default()
    }
}

/// The window's own time as it was last drawn, and all there is of the chat in it.
#[cfg(feature = "e2e")]
static CLOCK: Mutex<f64> = Mutex::new(0.0);

#[cfg(feature = "e2e")]
pub fn clock() -> f64 {
    *CLOCK.locked()
}

#[cfg(feature = "e2e")]
pub fn for_a_test() -> Value {
    let (r, c) = (rules(), chat());
    let rows: Vec<Value> = c.rows.iter().map(|r| match r {
        Row::Line(l) => json!({"from": l.name, "text": l.text, "mine": l.mine, "waiting": l.waiting()}),
        Row::Playing(title) => json!({"playing": title}),
    }).collect();
    json!({"here": r.here, "off": r.off, "muted": r.muted, "mutes": r.mutes, "rows": rows, "unread": c.unread, "notice": c.notice()})
}

/// Whether nothing ever went wrong with it held.
#[cfg(test)]
pub fn sound() -> bool {
    !CHAT.is_poisoned()
}

/// The window's chat. Never held by the room's connection, nor while a bubble is drawn.
pub fn chat() -> Held {
    let mut held = CHAT.locked();
    held.get_or_insert_default();
    Held(held)
}

impl Chat {
    /// Takes up what the room said since the last frame.
    pub fn step(&mut self, now: f64, people: &People, muted: bool) {
        demo::tick(now);
        #[cfg(feature = "e2e")]
        {
            *CLOCK.locked() = now;
        }
        let words: Vec<Word> = HEARD.locked().drain(..).collect();
        self.take(words, now, people, muted);
    }

    fn take(&mut self, words: Vec<Word>, now: f64, people: &People, muted: bool) {
        for word in words {
            match word {
                Word::In => {
                    self.before = self.rows.len();
                    self.typing.clear();
                }
                Word::Line(v) => {
                    let n = v["n"].as_u64();
                    let Some(mut line) = Line::read(&v) else { continue };
                    line.mine = !people.me.is_empty() && line.from == people.me;
                    if let Some(name) = people.name(&line.from) {
                        line.name = name.to_owned();
                    }
                    if line.mine {
                        self.rows.retain(|r| !matches!(r, Row::Line(l) if l.mine && l.waits.is_some_and(|(w, _)| Some(w) == n)));
                        self.push(Row::Line(line));
                    } else if self.held.iter().filter(|l| l.from == line.from).count() < MOST_HELD {
                        self.held.push_back(line);
                    }
                }
                Word::Lines(all) => {
                    for mut line in all.iter().filter_map(Line::read) {
                        if self.rows.iter().any(|r| matches!(r, Row::Line(l) if l.id == line.id)) {
                            continue;
                        }
                        line.mine = !people.me.is_empty() && line.from == people.me;
                        if let Some(name) = people.name(&line.from) {
                            line.name = name.to_owned();
                        }
                        let at = self.before.min(self.rows.len());
                        self.rows.insert(at, Row::Line(line));
                        self.before = at + 1;
                    }
                    self.trim();
                }
                Word::Typing(from) => {
                    let name = people.name(&from).unwrap_or("Someone").to_owned();
                    self.typing.retain(|(id, ..)| *id != from);
                    if from != people.me && !from.is_empty() && self.typing.len() < 16 {
                        self.typing.push((from, name, now));
                    }
                }
                Word::Playing(uri, title) => {
                    let title = said(&title, 120);
                    if uri == self.song || title.is_empty() {
                        continue;
                    }
                    self.song = uri;
                    // (Songs gone by with nothing said on them: the last of them alone.)
                    if matches!(self.rows.back(), Some(Row::Playing(_))) {
                        self.rows.pop_back();
                    }
                    self.push(Row::Playing(title));
                }
                Word::Cleared => {
                    self.rows.clear();
                    self.held.clear();
                    self.bubbles.clear();
                    self.typing.clear();
                    (self.before, self.unread) = (0, 0);
                }
                Word::Over => *self = Chat::default(),
                Word::NewHost => {
                    for r in &mut self.rows {
                        if let Row::Line(l) = r && l.from == crate::along::HOST {
                            l.from.clear();
                        }
                    }
                    self.bubbles.retain(|b| b.from != crate::along::HOST);
                }
                Word::No(why, n) => {
                    self.notice = Some((why, now));
                    self.give_back(|l| n.is_some() && l.waits.map(|(w, _)| w) == n);
                }
            }
        }
        // Each sender's in turn, as fast as anyone may speak.
        for line in std::mem::take(&mut self.held) {
            if self.held.iter().any(|l| l.from == line.from) || !self.bucket(&line.from).take(now) {
                self.held.push_back(line);
                continue;
            }
            self.arrived(line, now, muted);
        }
        if self.give_back(|l| l.waits.is_some_and(|(_, at)| now - at > ANSWERED_IN)) {
            self.notice = Some(("That message didn't go through", now));
        }
        self.typing.retain(|(.., at)| now - at < TYPING_FOR);
        // (Whoever's turn it is; the others' time begins with theirs.)
        if self.bubbles.len() > 1 && now - self.bubbles[0].born >= TURN {
            self.bubbles.remove(0);
            self.bubbles[0].born = now;
        }
        self.bubbles.iter_mut().skip(1).for_each(|b| b.born = now);
        self.bubbles.retain(|b| b.shows(now) > 0.0);
        self.notice.take_if(|(_, at)| now - *at > 4.0);
    }

    fn bucket(&mut self, from: &str) -> &mut Bucket {
        // (Ten in a party: more than that are of parties gone by.)
        if self.buckets.len() > 32 {
            self.buckets.clear();
        }
        self.buckets.entry(from.to_owned()).or_default()
    }

    /// One said by someone else, now.
    fn arrived(&mut self, line: Line, now: f64, muted: bool) {
        self.typing.retain(|(id, ..)| *id != line.from);
        if wants_party(&line.text) {
            self.celebrate(&line.from, now, muted);
        }
        if !self.reading {
            self.unread += 1;
            if !muted {
                let b = Bubble { from: line.from.clone(), name: line.name.clone(), text: line.text.clone(), song: line.song.as_ref().map(|s| s.title.clone()), born: now };
                let alone = self.bubbles.len() == 1;
                if let Some(was) = self.bubbles.iter_mut().find(|b| b.from == line.from) {
                    // (With others waiting, saying more doesn't make one's turn any longer.)
                    *was = Bubble { born: if alone { now } else { was.born }, ..b };
                } else {
                    if self.bubbles.len() >= BUBBLES {
                        self.bubbles.remove(1);
                    }
                    self.bubbles.push(b);
                }
            }
        }
        self.push(Row::Line(line));
    }

    fn push(&mut self, row: Row) {
        self.rows.push_back(row);
        self.trim();
    }

    fn trim(&mut self) {
        while self.rows.len() > MOST_ROWS {
            self.rows.pop_front();
            self.before = self.before.saturating_sub(1);
        }
    }

    /// Takes those of one's own that `which` out again, the words back where they were
    /// written if nothing else is there by now. Whether there were any.
    fn give_back(&mut self, which: impl Fn(&Line) -> bool) -> bool {
        let mut any = false;
        let (mut words, mut song) = (None, None);
        self.rows.retain(|r| match r {
            Row::Line(l) if l.mine && l.waiting() && which(l) => {
                any = true;
                (words, song) = (Some(l.text.clone()), l.song.clone());
                false
            }
            _ => true,
        });
        if let Some(words) = words.filter(|_| self.draft.is_empty() && self.attached.is_none()) {
            (self.draft, self.attached) = (words, song);
        }
        any
    }

    /// What shows beside whoever said it, now.
    pub fn bubble(&self) -> Option<&Bubble> {
        self.bubbles.first()
    }

    /// The frame is drawn, the window itself in sight or not: whether the chat was, in it.
    pub fn drawn(&mut self, seen: bool) {
        self.reading = std::mem::take(&mut self.open) && seen;
        if self.reading {
            self.unread = 0;
            self.bubbles.clear();
        }
    }

    /// Nothing of it comes up by itself, from now.
    fn hush(&mut self) {
        self.bubbles.clear();
        self.party = None;
    }

    /// Says what is written (and the song beside it) to the party.
    pub fn say(&mut self, now: f64, me: &str, muted: bool) -> Said {
        let text = said(&self.draft, MOST);
        if text.is_empty() && self.attached.is_none() {
            return Said::Nothing;
        }
        if text.eq_ignore_ascii_case("/party") {
            self.draft.clear();
            if muted {
                self.notice = Some(("Chat is muted: unmute it to party", now));
            } else if self.party.as_ref().is_some_and(|(_, at)| now - at < PARTY_FOR) {
                // (Again while it goes: enough of it.)
                self.party = None;
                crate::hue::pulse(None);
            } else {
                self.party = None;
                self.celebrate(me, now, false);
            }
            return Said::Party;
        }
        let r = rules();
        if r.off || r.muted {
            return Said::Refused;
        }
        if !self.mine.take(now) {
            self.notice = Some(("One moment: three messages every two seconds", now));
            return Said::Slow;
        }
        self.next = self.next % 0x7fff_ffff + 1;
        let song = self.attached.take();
        self.draft.clear();
        let mut msg = json!({"text": text, "n": self.next});
        if let Some(s) = &song {
            msg["track"] = json!({"id": s.id, "title": s.title, "artist": s.artist});
        }
        if wants_party(&text) {
            self.celebrate(me, now, muted);
        }
        self.push(Row::Line(Line { id: String::new(), from: me.to_owned(), name: String::new(), text, song, mine: true, waits: Some((self.next, now)) }));
        self.typed = None;
        tell(json!({"chat": msg}));
        Said::Sent
    }

    /// Something was written: the others are told one is typing, now and then.
    pub fn wrote(&mut self, now: f64) {
        if self.draft.trim().is_empty() || self.draft.starts_with('/') || self.typed.is_some_and(|at| now - at < TYPING_EVERY) {
            return;
        }
        self.typed = Some(now);
        tell(json!({"typing": true}));
    }

    /// Who is typing, in words ("" when nobody is).
    pub fn typing_words(&self) -> String {
        match &self.typing[..] {
            [] => String::new(),
            [(_, a, _)] => format!("{a} is typing"),
            [(_, a, _), (_, b, _)] => format!("{a} and {b} are typing"),
            _ => "Several people are typing".to_owned(),
        }
    }

    pub fn notice(&self) -> Option<&'static str> {
        self.notice.map(|(words, _)| words)
    }

    /// The most time there may be before the next frame, with nothing else moving.
    pub fn wakes(&self, now: f64) -> Option<f64> {
        let typing = self.typing.iter().map(|(.., at)| at + TYPING_FOR);
        let bubbles = self.bubbles.first().map(|b| b.born + if self.bubbles.len() > 1 { TURN } else { BUBBLE_FOR });
        let held = (!self.held.is_empty()).then_some(now + 0.2);
        let waits = self.rows.iter().filter_map(|r| if let Row::Line(l) = r { l.waits } else { None }).map(|(_, at)| at + ANSWERED_IN + 0.01);
        let notice = self.notice.map(|(_, at)| at + 4.01);
        typing.chain(bubbles).chain(held).chain(waits).chain(notice).reduce(f64::min).map(|at| (at - now).max(0.0))
    }

    /// Sets off a moment of the party's (see `views::chat`): never while the chat is muted,
    /// nor again so soon.
    fn celebrate(&mut self, from: &str, now: f64, muted: bool) {
        if muted || self.party.as_ref().is_some_and(|(_, at)| now - at < PARTY_AGAIN) {
            return;
        }
        self.party = Some((from.to_owned(), now));
        crate::hue::pulse(Some(Duration::from_secs_f64(PARTY_FOR)));
    }
}

/// How long a moment of the party's lasts.
pub const PARTY_FOR: f64 = 3.6;

/// Whether `text` calls for one: "party time", however it is written, or its emoji.
pub fn wants_party(text: &str) -> bool {
    let low = text.to_lowercase();
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.contains(['\u{1f389}', '\u{1faa9}']) || low.match_indices("party time").any(|(at, w)| !word(low[..at].chars().next_back()) && !word(low[at + w.len()..].chars().next()))
}

#[path = "party_chat_demo.rs"]
mod demo;
pub use demo::{plays as demo_plays, start as demo};

#[cfg(test)]
#[path = "party_chat_tests.rs"]
mod tests;
