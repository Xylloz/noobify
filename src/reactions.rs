//! Reactions in a listening party: a heart or an emoji anyone in it sends, which floats
//! up for everyone in it, as on a livestream.
//!
//! One goes to the room as `{"react": {"e": {"heart": 2}, "song": "youtube:…"}}`: how
//! many of each were sent since the last, which the room's connection says every half
//! second at most, so a burst of clicks is one message, and the song the sender was
//! hearing when they sent them (as the party's recap names it: see `party_log::song_key`;
//! none when nothing played). A burst that spans a song change is one message for each
//! song. The relay hands it on to everyone else in the room, saying who sent it (`from`,
//! their id in the party: see `along::public_id`), and keeps nothing of it. Everyone,
//! the sender too, keeps them for the recap with that song (`party_log::reacted`); an
//! older noobify's, with no song, go with whatever plays when they come. Both sides hold a sender to `Limit`; what is past it is dropped, and
//! nobody is told.
//!
//! Only a relay that says it passes reactions on (`reacts` in what it says) is sent any:
//! an older one would count them against what its host or listener may say. An older
//! noobify, in a room with newer ones, pays them no mind: it acts only on what it knows
//! of a message (the song, who is in the party, an ask), and a reaction is none of that.
//!
//! A song of the party liked here (saved to the library: see `party_log::like_here`)
//! goes the same way, as `{"liked": {"song": "youtube:…"}}`, handed on by the relay
//! to everyone else with who liked it (`from`), counted with that one's reactions and
//! kept nowhere; each keeps it for the recap's "Saved by" (`party_log::liked`). Only a
//! relay that says it passes likes on (`likes`) is sent any. An older noobify pays them
//! no mind, as it does reactions.
//!
//! The pictures are Twemoji (CC-BY 4.0, see LICENSES.txt), as egui's fonts draw no
//! emoji in colour.

use crate::party_anchors::{self, Anchor};
use eframe::egui::{self, Color32, LayerId, Pos2, Rect, pos2, vec2};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The reactions: the word the room knows each by, and what it is called on hover. The
/// first eight are an older noobify's too (it sent them all); the last three are new,
/// and an older noobify passes them over, as any kind it doesn't know. (Words of
/// letters alone: the relay hands on no other, see relay/src/index.js.)
pub const KINDS: [(&str, &str); 11] = [
    ("heart", "Love it"),
    ("fire", "Fire"),
    ("laugh", "Haha"),
    ("wow", "Wow"),
    ("cry", "Crying"),
    ("hands", "Yes!"),
    ("skull", "Dead"),
    ("notes", "Tune"),
    ("hundred", "100"),
    ("headphones", "Vibing"),
    ("mindblown", "Mind blown"),
];

/// The reactions the picker offers, by their place in `KINDS`: 🔥 ❤️ 💀 💯 🎧 🤯. The
/// others are an older noobify's, still drawn (and kept for the recap) when one sends
/// them.
pub const OFFERED: [usize; 6] = [1, 0, 6, 8, 9, 10];

/// Each one's picture, in the order of `KINDS`: ❤️ 🔥 😂 😮 😭 🙌 💀 🎶 💯 🎧 🤯. Pictures,
/// not a font's emoji: egui's fonts draw none in colour, and a system's own may not
/// have them at all (a box on many a Linux desktop).
const PICTURES: [&[u8]; 11] = [
    include_bytes!("../assets/twemoji/2764.png"),
    include_bytes!("../assets/twemoji/1f525.png"),
    include_bytes!("../assets/twemoji/1f602.png"),
    include_bytes!("../assets/twemoji/1f62e.png"),
    include_bytes!("../assets/twemoji/1f62d.png"),
    include_bytes!("../assets/twemoji/1f64c.png"),
    include_bytes!("../assets/twemoji/1f480.png"),
    include_bytes!("../assets/twemoji/1f3b6.png"),
    include_bytes!("../assets/twemoji/1f4af.png"),
    include_bytes!("../assets/twemoji/1f3a7.png"),
    include_bytes!("../assets/twemoji/1f92f.png"),
];

fn kind_of(word: &str) -> Option<usize> {
    KINDS.iter().position(|(w, _)| *w == word)
}

/// How many reactions one sender may send: `BURST` in any second, `MOST` in any five.
/// The relay holds everyone to the same (relay/src/index.js).
#[derive(Default)]
pub struct Limit {
    sent: VecDeque<Instant>,
}

impl Limit {
    pub const BURST: usize = 8;
    pub const MOST: usize = 20;
    const WINDOW: Duration = Duration::from_secs(5);

    /// How many of `n` reactions may go now (each that may is counted).
    pub fn take(&mut self, n: usize, now: Instant) -> usize {
        while self.sent.front().is_some_and(|t| now.saturating_duration_since(*t) >= Self::WINDOW) {
            self.sent.pop_front();
        }
        let last_second = self.sent.iter().filter(|t| now.saturating_duration_since(**t) < Duration::from_secs(1)).count();
        let may = n.min(Self::BURST.saturating_sub(last_second)).min(Self::MOST.saturating_sub(self.sent.len()));
        self.sent.extend(std::iter::repeat_n(now, may));
        may
    }
}

/// The reactions sent here since the room was last told, counted by kind, for each song
/// they were sent on (in turn: a song change starts another).
#[derive(Default)]
struct Outbox {
    groups: Vec<(Option<String>, [usize; KINDS.len()])>,
    since: Option<Instant>,
}

/// The longest song key a reaction carries (the relay holds it to the same): a longer
/// one goes without, as an older noobify's would.
pub const MOST_KEY: usize = 512;

impl Outbox {
    /// How long one waits for a connection before it isn't worth sending.
    const STALE: Duration = Duration::from_secs(3);

    /// One of `kind`, sent on `song`.
    fn add(&mut self, kind: usize, song: Option<String>, now: Instant) {
        match self.groups.last_mut().filter(|(s, _)| *s == song) {
            Some((_, counts)) => counts[kind] += 1,
            None => {
                let mut counts = [0; KINDS.len()];
                counts[kind] = 1;
                self.groups.push((song, counts));
            }
        }
        self.since.get_or_insert(now);
    }

    /// What there is to tell the room, as one message for each song, and the box emptied.
    fn take(&mut self, now: Instant) -> Vec<Value> {
        let groups = std::mem::take(&mut self.groups);
        let Some(since) = self.since.take() else { return Vec::new() };
        if now.saturating_duration_since(since) > Self::STALE {
            return Vec::new();
        }
        groups
            .into_iter()
            .filter_map(|(song, counts)| {
                let e: serde_json::Map<String, Value> = KINDS.iter().zip(counts).filter(|(_, n)| *n > 0).map(|((w, _), n)| (w.to_string(), json!(n))).collect();
                (!e.is_empty()).then(|| match song {
                    Some(song) => json!({"react": {"e": e, "song": song}}),
                    None => json!({"react": {"e": e}}),
                })
            })
            .collect()
    }
}

/// Reactions heard from the room: who sent them (their id in the party, or nothing
/// for one the relay can't name), how many of which, and the song they were sent on
/// (`None` from an older noobify, or through an older relay).
#[derive(Debug, PartialEq)]
struct Heard {
    from: String,
    counts: Vec<(usize, usize)>,
    song: Option<String>,
}

/// Reads a message from the room as reactions, if it is that. Kinds this noobify
/// doesn't know (a newer one's) are passed over, and no count is more than a second's.
fn parse(v: &Value) -> Option<Heard> {
    let r = v.get("react")?;
    let from = r["from"].as_str().filter(|f| f.len() <= 16 && f.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_default().to_owned();
    let counts: Vec<(usize, usize)> = r["e"].as_object()?.iter().filter_map(|(w, n)| Some((kind_of(w)?, (n.as_u64()? as usize).min(Limit::BURST)))).filter(|(_, n)| *n > 0).collect();
    let song = r["song"].as_str().filter(|s| !s.is_empty() && s.len() <= MOST_KEY).map(str::to_owned);
    (!counts.is_empty()).then_some(Heard { from, counts, song })
}

/// Whether the relay the party is on passes reactions on.
static PASSED_ON: AtomicBool = AtomicBool::new(false);
/// Whether it passes likes on, and the likes made here waiting to go (their songs' keys).
static LIKES_PASSED_ON: AtomicBool = AtomicBool::new(false);
static LIKES_OUT: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Reads a message from the room as a like: who liked it (as `parse` reads it) and the
/// song.
fn parse_like(v: &Value) -> Option<(String, String)> {
    let l = v.get("liked")?;
    let from = l["from"].as_str().filter(|f| !f.is_empty() && f.len() <= 16 && f.chars().all(|c| c.is_ascii_alphanumeric()))?.to_owned();
    let song = l["song"].as_str().filter(|s| !s.is_empty() && s.len() <= MOST_KEY)?.to_owned();
    Some((from, song))
}

/// A song of the party (by its key, see `party_log::song_key`) liked here: told to the
/// room with the next reactions (see `outgoing`), while in a party.
pub fn like(key: &str) {
    if !in_party() || key.is_empty() || key.len() > MOST_KEY {
        return;
    }
    let mut out = LIKES_OUT.lock().unwrap();
    if out.len() < Limit::MOST && !out.iter().any(|k| k == key) {
        out.push(key.to_owned());
    }
}

struct Out {
    limit: Limit,
    outbox: Outbox,
}

static OUT: Mutex<Option<Out>> = Mutex::new(None);

#[derive(Default)]
struct Inbox {
    /// Who sent each reaction still to be drawn, and which.
    waiting: Vec<(String, usize)>,
    /// Each sender held to `Limit` here too.
    limits: HashMap<String, Limit>,
}

static INBOX: Mutex<Option<Inbox>> = Mutex::new(None);

/// Reactions drawn at once at most: past it, more wait their turn or are let go.
const MOST_FLYING: usize = 48;

fn in_party() -> bool {
    crate::along::following().is_some() || crate::along::started()
}

/// Sends a reaction to the party (and draws it here). False when it isn't sent: no
/// party, or past `Limit`.
pub fn send(kind: usize) -> bool {
    if kind >= KINDS.len() || !in_party() {
        return false;
    }
    let now = Instant::now();
    let mut kept = OUT.lock().unwrap();
    let out = kept.get_or_insert_with(|| Out { limit: Limit::default(), outbox: Outbox::default() });
    if out.limit.take(1, now) == 0 {
        return false;
    }
    // The song it is sent on: the one playing here now, whatever the recap has noted.
    let song = crate::party_log::song_key().filter(|k| k.len() <= MOST_KEY);
    out.outbox.add(kind, song.clone(), now);
    drop(kept);
    let me = crate::along::party().map(|p| p.me).unwrap_or_default();
    // (Kept for the party's recap with that song, as everyone else keeps it: see `party_log`.)
    crate::party_log::reacted(&me, kind, 1, song.as_deref());
    arrived(me, kind);
    true
}

fn arrived(from: String, kind: usize) {
    let mut inbox = INBOX.lock().unwrap();
    let waiting = &mut inbox.get_or_insert_with(Default::default).waiting;
    if waiting.len() < MOST_FLYING {
        waiting.push((from, kind));
    }
    drop(inbox);
    crate::remote::repaint();
}

/// What the room said, for any reactions in it (see `along`'s `heard`).
pub fn heard(v: &Value) {
    if v["reacts"] == true {
        PASSED_ON.store(true, Ordering::Relaxed);
    }
    if v["likes"] == true {
        LIKES_PASSED_ON.store(true, Ordering::Relaxed);
    }
    if let Some((from, song)) = parse_like(v) {
        #[cfg(feature = "e2e")]
        crate::e2e::said("liked heard");
        crate::party_log::liked(&from, &song);
        return;
    }
    let Some(h) = parse(v) else { return };
    PASSED_ON.store(true, Ordering::Relaxed);
    let now = Instant::now();
    let mut held = INBOX.lock().unwrap();
    let inbox = held.get_or_insert_with(Default::default);
    // (Ten in a party: more senders than that are from parties gone by.)
    if inbox.limits.len() > 32 {
        inbox.limits.clear();
    }
    let limit = inbox.limits.entry(h.from.clone()).or_default();
    let mut kept = Vec::new();
    for (kind, n) in h.counts {
        let n = limit.take(n, now);
        kept.push((kind, n));
        #[cfg(feature = "e2e")]
        if n > 0 {
            crate::e2e::said(&format!("react heard {} x{n}", KINDS[kind].0));
        }
        for _ in 0..n {
            if inbox.waiting.len() < MOST_FLYING {
                inbox.waiting.push((h.from.clone(), kind));
            }
        }
    }
    drop(held);
    for (kind, n) in kept {
        crate::party_log::reacted(&h.from, kind, n, h.song.as_deref());
    }
    crate::remote::repaint();
}

/// The reactions sent here since the room was last told, as messages to it, one for
/// each song they were sent on (see `Outbox`), and the likes made here (see `like`);
/// none when there are none, or the relay wouldn't pass them on.
pub fn outgoing() -> Vec<String> {
    let msgs = OUT.lock().unwrap().as_mut().map(|o| o.outbox.take(Instant::now())).unwrap_or_default();
    let likes = std::mem::take(&mut *LIKES_OUT.lock().unwrap());
    let mut out: Vec<String> = Vec::new();
    if PASSED_ON.load(Ordering::Relaxed) {
        out.extend(msgs.iter().map(Value::to_string));
    }
    if LIKES_PASSED_ON.load(Ordering::Relaxed) {
        out.extend(likes.iter().map(|song| json!({"liked": {"song": song}}).to_string()));
    }
    out
}

// ---- Drawing them ----

/// Whether reactions are drawn here ("Show reactions in parties" in Settings, and the
/// switch under the picker; sending works either way).
static SHOWN: OnceLock<AtomicBool> = OnceLock::new();

fn shown_flag() -> &'static AtomicBool {
    SHOWN.get_or_init(|| AtomicBool::new(crate::config::load().reactions))
}

pub fn shown() -> bool {
    shown_flag().load(Ordering::Relaxed)
}

pub fn set_shown(on: bool) {
    shown_flag().store(on, Ordering::Relaxed);
    crate::config::update(|c| c.reactions = on);
}

/// One reaction on its way up.
struct Flight {
    kind: usize,
    from: String,
    /// When it sets off, on this noobify's own clock (egui's), from when it got here: a
    /// burst goes one after another. Nothing from the room carries a time.
    born: f64,
    /// Where across the lane it sets off, from 0 (left) to 1 (see `slot`).
    slot: f32,
    /// Its own sway and drift, from 0 to 1.
    seed: f32,
    /// When it was let go early, to make room for newer ones: it fades out from then.
    retired: Option<f64>,
    /// Where it set off, once it has (see `Start::of`).
    start: Option<Start>,
}

/// Where a reaction sets off: from its sender's picture, wherever the window shows it,
/// or up the lane when it shows none.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    Face(Anchor),
    Lane(Rect),
}

impl Start {
    fn of(ctx: &egui::Context, from: &str, page: Rect) -> Start {
        match party_anchors::anchor_for(ctx, from) {
            Some(face) => Start::Face(face),
            None => Start::Lane(lane(page, party_anchors::anchor_for(ctx, party_anchors::PILL).map(|a| a.rect))),
        }
    }
}

/// The reactions on their way and waiting to set off, in the order they came.
#[derive(Default)]
struct Sky {
    flights: Vec<Flight>,
    /// How many have been let into it, for `slot`.
    launched: u64,
}

impl Sky {
    /// Seen at once at most: past it, the oldest fades out early to make room.
    const MOST_SHOWN: usize = 12;
    /// Waiting to set off at most: past it, more are let go (one sender is held to eight
    /// a second anyway, see `Limit`).
    const MOST_WAITING: usize = 20;
    /// How long after the one before each sets off, from whoever: one lane, one stream.
    const STAGGER: f64 = 0.15;
    /// How long one let go early takes to fade out.
    const RETIRING: f64 = 0.3;

    /// One more, which got here at `now`. False when it is let go: too many waiting.
    fn add(&mut self, from: String, kind: usize, now: f64, seed: f32) -> bool {
        if self.flights.iter().filter(|f| f.born > now).count() >= Self::MOST_WAITING {
            return false;
        }
        let born = self.flights.iter().map(|f| f.born + Self::STAGGER).fold(now, f64::max);
        let slot = slot(self.launched);
        self.launched += 1;
        self.flights.push(Flight { kind, from, born, slot, seed, retired: None, start: None });
        true
    }

    /// Lets go of those whose flight (`life` long) is over, and has the oldest of those
    /// in the air fade out early while more than `MOST_SHOWN` are.
    fn step(&mut self, now: f64, life: f64) {
        self.flights.retain(|f| now - f.born < life && f.retired.is_none_or(|r| now - r < Self::RETIRING));
        let mut over = self.flights.iter().filter(|f| f.born <= now && f.retired.is_none()).count().saturating_sub(Self::MOST_SHOWN);
        for f in self.flights.iter_mut().filter(|f| f.born <= now && f.retired.is_none()) {
            if over == 0 {
                break;
            }
            f.retired = Some(now);
            over -= 1;
        }
    }

    /// How much of one still shows, of being let go early (1 when it isn't).
    fn kept(f: &Flight, now: f64) -> f32 {
        f.retired.map_or(1.0, |r| (1.0 - (now - r) / Self::RETIRING).clamp(0.0, 1.0) as f32)
    }
}

/// Where across the lane the `n`th reaction sets off, from 0 to 1: each in the widest gap
/// the ones just before it left (the golden ratio's steps), so a burst fans out over
/// the lane rather than piling up on one spot.
fn slot(n: u64) -> f32 {
    (0.5 + n as f64 * 0.618_033_988_749_895).fract() as f32
}

static SKY: Mutex<Sky> = Mutex::new(Sky { flights: Vec::new(), launched: 0 });

/// How wide the lane reactions rise in is, how far it reaches up at most, and how far in
/// from the right edge of where it is.
const LANE_WIDE: f32 = 120.0;
const LANE_HIGH: f32 = 340.0;
const LANE_IN: f32 = 10.0;
/// A reaction's size, at the height of its flight.
const SIZE: f32 = 30.0;

/// The lane reactions rise in with no picture of their sender in sight: over the party's
/// button (`pill`), else up the right side of the page, from just above the player bar.
/// Never over the bar.
fn lane(page: Rect, pill: Option<Rect>) -> Rect {
    let wide = LANE_WIDE.min(page.width() - 2.0 * LANE_IN).max(SIZE);
    let most = page.right() - LANE_IN;
    let right = pill.map_or(most, |p| (p.center().x + wide / 2.0).max(page.left() + LANE_IN + wide).min(most));
    Rect::from_min_max(pos2(right - wide, (page.bottom() - LANE_HIGH).max(page.top())), pos2(right, page.bottom()))
}

/// Where a reaction thrown from someone's picture at `from` is, `p` of the way (0 to 1):
/// up and to the left in an arc, over the page and away from the panel it came from. With
/// no height left over it (the top bar's corner), it hops left and down instead. All of
/// it, `size` across, stays in `page` from left to right, and off the player bar.
fn thrown(from: Pos2, p: f32, slot: f32, seed: f32, size: f32, page: Rect) -> Pos2 {
    let half = size / 2.0;
    let room = from.y - page.top() - half;
    let (far, up) = (80.0 + 70.0 * slot, 130.0 + 60.0 * seed);
    // The less room to rise in, the further left it goes.
    let far = far * (1.6 - 0.6 * (room / up).clamp(0.0, 1.0));
    let (over, end) = if room >= 40.0 {
        let up = up.min(room);
        (vec2(-0.2 * far, -1.1 * up), vec2(-far, -up))
    } else {
        (vec2(-0.55 * far, -1.5 * room.max(0.0)), vec2(-far, 90.0 + 50.0 * seed))
    };
    let q = 1.0 - (1.0 - p.clamp(0.0, 1.0)).powf(1.4);
    let sway = 5.0 * (q * std::f32::consts::TAU * (1.0 + seed)).sin();
    let at = from + over * (2.0 * q * (1.0 - q)) + end * (q * q) + vec2(sway, 0.0);
    let (left, right) = (page.left() + half, (page.right() - half).max(page.left() + half));
    let top = from.y.min(page.top() + half);
    pos2(at.x.clamp(left, right), at.y.clamp(top, (page.bottom() - half).max(top)))
}

/// How long a sender's picture is ringed as one of theirs sets off.
const RINGED: f64 = 0.45;

fn seed() -> f32 {
    static N: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);
    let mut x = N.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The pictures, with smaller copies of each for the GPU to draw from (mipmaps): drawn
/// at less than half their 72 pixels, they would otherwise come out jagged.
fn pictures(ctx: &egui::Context) -> &'static [egui::TextureHandle] {
    static LOADED: OnceLock<Vec<egui::TextureHandle>> = OnceLock::new();
    LOADED.get_or_init(|| {
        let options = egui::TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..egui::TextureOptions::LINEAR };
        PICTURES
            .iter()
            .enumerate()
            .map(|(i, png)| {
                let img = crate::decode::cover(png).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1));
                let size = [img.width() as usize, img.height() as usize];
                ctx.load_texture(format!("reaction-{i}"), egui::ColorImage::from_rgba_unmultiplied(size, &img), options)
            })
            .collect()
    })
}

/// A reaction's picture, by the word the room knows it by, drawn in `rect` (nothing
/// for one this noobify doesn't know). For the party's recap.
pub fn draw(ui: &egui::Ui, rect: Rect, word: &str) {
    if let Some(i) = kind_of(word) {
        ui.painter().image(pictures(ui.ctx())[i].id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

/// What a reaction is called, by its word ("Love it"), for a hover.
pub fn called(word: &str) -> &'static str {
    kind_of(word).map_or("", |i| KINDS[i].1)
}

/// How a reaction is drawn `p` of the way through its flight (0 to 1): how far it has
/// risen and swayed, its size and how much it shows. Rising slows a little towards the
/// top; it pops in a touch over its size, and fades out over its last third.
fn flight_at(p: f32, seed: f32, still: bool) -> (egui::Vec2, f32, f32) {
    let fade = if p < 0.06 { p / 0.06 } else if p > 0.65 { (1.0 - p) / 0.35 } else { 1.0 };
    let pop = if p < 0.12 {
        let q = p / 0.12;
        // (Ease out, a little past 1 and back.)
        0.5 + 0.5 * (1.0 + 2.2 * (q - 1.0).powi(3) + 1.2 * (q - 1.0).powi(2))
    } else {
        1.0 - 0.15 * (p - 0.12) / 0.88
    };
    if still {
        let fade = if p > 0.6 { (1.0 - p) / 0.4 } else { 1.0 };
        return (egui::Vec2::ZERO, 1.0, fade.clamp(0.0, 1.0));
    }
    let rise = (230.0 + 70.0 * seed) * (1.0 - (1.0 - p).powf(1.4));
    let sway = (8.0 + 6.0 * seed) * (p * std::f32::consts::TAU * (0.8 + 0.6 * seed) + seed * 6.0).sin() * (p / 0.25).min(1.0);
    let drift = (-12.0 + 24.0 * seed) * p;
    (vec2(sway + drift, -rise), pop, fade.clamp(0.0, 1.0))
}

/// `--fake-react` (a test run in a party): its friends react now and then, for a
/// screenshot. `--fake-react spam`: one of them sends twenty skulls at once, every
/// five seconds.
fn fake(ctx: &egui::Context) {
    static HOW: OnceLock<Option<bool>> = OnceLock::new();
    let Some(spam) = *HOW.get_or_init(|| {
        let on = crate::offscreen() && crate::args::all().any(|a| a == "--fake-react");
        on.then(|| crate::args::all().skip_while(|a| a != "--fake-react").nth(1).as_deref() == Some("spam"))
    }) else {
        return;
    };
    static LAST: Mutex<f64> = Mutex::new(f64::MIN);
    let now = ctx.input(|i| i.time);
    let every = if spam { 5.0 } else { 0.22 };
    let mut last = LAST.lock().unwrap();
    if now - *last < every {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    *last = now;
    let Some(party) = crate::along::party() else { return };
    let ids: Vec<String> = party.members.iter().map(|m| m.id.clone()).chain([party.host.id.clone()]).collect();
    if spam {
        for _ in 0..20 {
            arrived(ids[0].clone(), 6);
        }
        return;
    }
    let n = (now / 0.22) as usize;
    arrived(ids[n % ids.len()].clone(), [0, 0, 1, 2, 0, 5, 3, 7, 4, 6][n % 10]);
}

/// Draws the reactions on their way, each from its sender's picture (see `Start`): `page`
/// is between the top bar and the player bar. Called once the frame's pictures are drawn.
/// They are drawn just over what they set off from, under every window, menu and popup.
/// Asks for the next frame only while one is.
pub fn paint(ctx: &egui::Context, page: Rect) {
    fake(ctx);
    let now = ctx.input(|i| i.time);
    let new: Vec<(String, usize)> = INBOX.lock().unwrap().as_mut().map(|i| std::mem::take(&mut i.waiting)).unwrap_or_default();
    let mut sky = SKY.lock().unwrap();
    if !shown() || !crate::in_view(ctx) {
        sky.flights.clear();
        return;
    }
    // (Motion reduced, they pop up where they are, briefly, rather than float.)
    let still = crate::theme::still();
    let life = if still { 0.9 } else { 2.6 };
    for (from, kind) in new {
        sky.add(from, kind, now, seed());
    }
    sky.step(now, life);
    if sky.flights.is_empty() {
        return;
    }
    let pics = pictures(ctx);
    let p = crate::theme::pal();
    let party = crate::along::party();
    // (Just over the page's own layer, or the drawer's that a picture is in: under the
    // windows, menus and popups over it.)
    let over = |parent: LayerId| {
        let layer = LayerId::new(parent.order, egui::Id::unique("party-reactions"));
        ctx.set_sublayer(parent, layer);
        ctx.layer_painter(layer)
    };
    for f in sky.flights.iter_mut().filter(|f| f.born <= now) {
        let t = ((now - f.born) / life) as f32;
        let start = *f.start.get_or_insert_with(|| Start::of(ctx, &f.from, page));
        let lane = match start {
            Start::Lane(lane) => lane,
            Start::Face(face) => {
                let (_, scale, alpha) = flight_at(t, f.seed, still);
                let size = SIZE * scale;
                let from = face.rect.center();
                // (Not moving, it is beside them.)
                let at = if still { thrown(from - vec2(face.rect.width() / 2.0 + SIZE + 60.0 * f.slot, 0.0), 0.0, 0.0, 0.0, size, page) } else { thrown(from, t, f.slot, f.seed, size, page) };
                let around = face.rect.expand(12.0);
                let painter = over(face.layer).with_clip_rect(Rect::from_min_max(pos2(page.left(), page.top().min(around.top())), page.max));
                let since = (now - f.born) / RINGED;
                if since < 1.0 {
                    let e = if still { 0.3 } else { since as f32 };
                    let ring = egui::Stroke::new(2.5 - 1.5 * e, p.accent.gamma_multiply(1.0 - since as f32));
                    painter.circle_stroke(from, face.rect.width() / 2.0 + 2.0 + 7.0 * e, ring);
                }
                painter.image(pics[f.kind].id(), Rect::from_center_size(at, vec2(size, size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha * Sky::kept(f, now)));
                continue;
            }
        };
        // (A little either side of the lane, for the sender's letter at a reaction's foot.)
        let painter = over(LayerId::background()).with_clip_rect(lane.expand2(vec2(8.0, 0.0)).intersect(page));
        let (moved, scale, alpha) = flight_at(t, f.seed, still);
        let size = SIZE * scale;
        let origin = if still {
            // (Not rising, they are spread up the lane's lower part instead.)
            pos2(lane.left() + SIZE / 2.0 + f.slot * (lane.width() - SIZE).max(0.0), lane.bottom() - SIZE / 2.0 - 8.0 - 90.0 * (f.seed * 7.0).fract())
        } else {
            pos2(lane.left() + SIZE / 2.0 + f.slot * (lane.width() - SIZE).max(0.0), lane.bottom() - SIZE / 2.0 - 4.0)
        };
        let at = within(origin, moved, size, lane);
        let rect = Rect::from_center_size(at, vec2(size, size));
        // Faded out as it nears the top of the lane, and never drawn past it.
        let alpha = alpha * Sky::kept(f, now) * ((rect.top() - lane.top()) / 36.0).clamp(0.0, 1.0);
        painter.image(pics[f.kind].id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(alpha));
        // Who sent it, at the start of its way: their initial, small, at its foot.
        let sender = party.as_ref().filter(|p| f.from != p.me && !f.from.is_empty()).and_then(|p| std::iter::once(&p.host).chain(&p.members).find(|m| m.id == f.from));
        if let Some(m) = sender
            && t < 0.35
            && let Some(letter) = m.name.chars().next()
        {
            let a = alpha * (1.0 - t / 0.35);
            let c = rect.left_bottom() + vec2(3.0, -3.0);
            painter.circle(c, 7.5, p.accent.gamma_multiply(a), egui::Stroke::new(1.0, p.bg.to_opaque().gamma_multiply(a)));
            painter.text(c, egui::Align2::CENTER_CENTER, letter.to_uppercase().to_string(), egui::FontId::new(9.5, crate::theme::bold()), p.bg.to_opaque().gamma_multiply(a));
        }
    }
    let soonest = sky.flights.iter().map(|f| f.born).fold(f64::MAX, f64::min);
    if soonest <= now {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(Duration::from_secs_f64(soonest - now));
    }
}

/// Where a reaction set off from `origin` is, `moved` on (see `flight_at`), at `size`,
/// kept within `bounds`: its rise is shortened to the room there is above it (some of
/// it, at least, to fade out in), and its sway kept off the sides.
fn within(origin: Pos2, moved: egui::Vec2, size: f32, bounds: Rect) -> Pos2 {
    let room = (origin.y - bounds.top() - size / 2.0).max(0.0);
    let rise = (room / 300.0).clamp(0.25, 1.0);
    let x = (origin.x + moved.x).clamp(bounds.left() + size / 2.0, (bounds.right() - size / 2.0).max(bounds.left() + size / 2.0));
    pos2(x, origin.y + moved.y * rise)
}


/// The reaction picker, opened by `button`: one click sends one, and holding one down
/// (or clicking it again and again) sends a stream. It stays open until clicked away
/// (or Escape). It opens above the button, its right edge on the button's, so it stays
/// in the window from the player bar's right end; under them, whether everyone's are
/// shown here ("Show reactions in parties" in Settings).
pub fn picker(button: &egui::Response) {
    egui::Popup::menu(button).align(egui::RectAlign::TOP_END).align_alternatives(&[egui::RectAlign::TOP_START]).gap(6.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(choices);
}

/// The reactions to send, and whether everyone's are shown here.
pub fn choices(ui: &mut egui::Ui) {
    ui.scope(|ui| {
        let p = crate::theme::pal();
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.horizontal(|ui| {
            for kind in OFFERED {
                pick(ui, kind);
            }
        });
        // (As wide as the row of reactions: a layout to the right edge would widen it.)
        let (line, _) = ui.allocate_exact_size(vec2(ui.min_rect().width(), 26.0), egui::Sense::hover());
        let on = shown();
        ui.scope_builder(egui::UiBuilder::new().max_rect(line).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.add_space(6.0);
            if crate::settings::switch(ui, on) {
                set_shown(!on);
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Show reactions").size(12.0).color(p.dim)).on_hover_text("On: the hearts and emoji anyone in the party sends float up on your screen. Off: none are shown; you can still send yours.");
            });
        });
    });
}

/// How soon a held reaction starts to stream, and how often it sends then.
const HOLD_FROM: f64 = 0.35;
const HOLD_EVERY: f64 = 0.15;

fn pick(ui: &mut egui::Ui, kind: usize) {
    let p = crate::theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(KINDS[kind].1);
    let ctx = ui.ctx().clone();
    let lit = ctx.animate_bool_with_time(resp.id.with("lit"), resp.hovered(), crate::theme::secs(0.1));
    let down = resp.is_pointer_button_down_on();
    // (When it was pressed, and when it last sent, while it is held.)
    let held = resp.id.with("held");
    if down {
        let now = ctx.input(|i| i.time);
        match ctx.data(|d| d.get_temp::<(f64, f64)>(held)) {
            None => {
                send(kind);
                ctx.data_mut(|d| d.insert_temp(held, (now, now)));
            }
            Some((from, last)) if now - from >= HOLD_FROM && now - last >= HOLD_EVERY => {
                send(kind);
                ctx.data_mut(|d| d.insert_temp(held, (from, now)));
            }
            Some(_) => {}
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    } else {
        ctx.data_mut(|d| d.remove::<(f64, f64)>(held));
    }
    if lit > 0.0 {
        ui.painter().rect_filled(rect, 8.0, p.hover.lerp_to_gamma(p.accent, 0.15 * lit));
    }
    let size = 24.0 + 4.0 * lit - if down { 3.0 } else { 0.0 };
    let pic = &pictures(&ctx)[kind];
    ui.painter().image(pic.id(), Rect::from_center_size(rect.center(), vec2(size, size)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_are_offered_each_with_a_picture_and_a_word_the_relay_hands_on() {
        let offered: Vec<&str> = OFFERED.iter().map(|&k| KINDS[k].0).collect();
        assert_eq!(offered, ["fire", "heart", "skull", "hundred", "headphones", "mindblown"]);
        assert_eq!(PICTURES.len(), KINDS.len());
        for (word, called) in KINDS {
            // (relay/src/index.js: `REACT_WORD`.)
            assert!((1..=12).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase()), "{word}");
            assert!(!called.is_empty());
        }
        for (i, png) in PICTURES.iter().enumerate() {
            let pic = image::load_from_memory(png).unwrap_or_else(|e| panic!("{}: {e}", KINDS[i].0));
            assert_eq!((pic.width(), pic.height()), (72, 72), "{}", KINDS[i].0);
            // Drawn, not blank: a picture with something opaque in it.
            assert!(pic.to_rgba8().pixels().filter(|p| p[3] > 200).count() > 400, "{}", KINDS[i].0);
        }
    }

    #[test]
    fn the_new_ones_go_and_come_as_words_and_an_older_one_s_still_count() {
        let t0 = Instant::now();
        let mut o = Outbox::default();
        for k in OFFERED {
            o.add(k, Some("youtube:a1".into()), t0);
        }
        o.add(9, Some("youtube:a1".into()), t0);
        let sent = o.take(t0);
        assert_eq!(sent, [json!({"react": {"e": {"fire": 1, "heart": 1, "skull": 1, "hundred": 1, "headphones": 2, "mindblown": 1}, "song": "youtube:a1"}})]);
        let mut heard = sent[0].clone();
        heard["react"]["from"] = json!("a1b2c3d4e5f6");
        let mut counts = parse(&heard).unwrap().counts;
        counts.sort();
        assert_eq!(counts, [(0, 1), (1, 1), (6, 1), (8, 1), (9, 2), (10, 1)]);
        // An older noobify's kinds, though no longer offered, are read and drawn.
        let old = parse(&json!({"react": {"from": "a1b2c3d4e5f6", "e": {"laugh": 2, "notes": 1}}})).unwrap();
        assert_eq!(old.counts.len(), 2);
        assert_eq!(called("hundred"), "100");
        assert_eq!(called("sparkles"), "");
    }

    #[test]
    fn a_sender_gets_eight_a_second_and_twenty_in_five() {
        let mut l = Limit::default();
        let t0 = Instant::now();
        assert_eq!(l.take(12, t0), 8, "a burst is held to eight");
        assert_eq!(l.take(1, t0 + Duration::from_millis(500)), 0, "nor more within the second");
        assert_eq!(l.take(8, t0 + Duration::from_millis(1000)), 8);
        assert_eq!(l.take(8, t0 + Duration::from_millis(2000)), 4, "twenty in five seconds");
        assert_eq!(l.take(1, t0 + Duration::from_millis(4900)), 0);
        assert_eq!(l.take(3, t0 + Duration::from_millis(5000)), 3, "the first eight are past");
        assert_eq!(l.take(0, t0 + Duration::from_millis(5000)), 0);
    }

    #[test]
    fn a_burst_goes_as_one_message_of_counts() {
        let mut o = Outbox::default();
        let t0 = Instant::now();
        let a = || Some("youtube:a1".to_owned());
        assert_eq!(o.take(t0), Vec::<Value>::new());
        for k in [0, 0, 0, 1, 7, 0] {
            o.add(k, a(), t0);
        }
        assert_eq!(o.take(t0), [json!({"react": {"e": {"heart": 4, "fire": 1, "notes": 1}, "song": "youtube:a1"}})]);
        assert_eq!(o.take(t0), Vec::<Value>::new(), "and the box is empty after");
        // One the connection never got to in time isn't sent late.
        o.add(2, a(), t0);
        assert_eq!(o.take(t0 + Duration::from_secs(4)), Vec::<Value>::new());
        o.add(2, a(), t0 + Duration::from_secs(4));
        assert_eq!(o.take(t0 + Duration::from_secs(4)), [json!({"react": {"e": {"laugh": 1}, "song": "youtube:a1"}})]);
        // Sent with nothing playing: no song, as an older noobify's.
        o.add(0, None, t0);
        assert_eq!(o.take(t0), [json!({"react": {"e": {"heart": 1}}})]);
    }

    #[test]
    fn a_burst_across_a_song_change_goes_as_one_message_for_each_song() {
        let mut o = Outbox::default();
        let t0 = Instant::now();
        let (a, b) = (|| Some("youtube:a1".to_owned()), || Some("youtube:b2".to_owned()));
        for (k, song) in [(0, a()), (0, a()), (1, a()), (0, b()), (2, b()), (0, b())] {
            o.add(k, song, t0);
        }
        assert_eq!(
            o.take(t0 + Duration::from_millis(400)),
            [json!({"react": {"e": {"heart": 2, "fire": 1}, "song": "youtube:a1"}}), json!({"react": {"e": {"heart": 2, "laugh": 1}, "song": "youtube:b2"}})]
        );
        // And each is read back with its song.
        let heard: Vec<_> = [json!({"react": {"from": "abc", "e": {"heart": 2, "fire": 1}, "song": "youtube:a1"}}), json!({"react": {"from": "abc", "e": {"heart": 2}, "song": "youtube:b2"}})].iter().map(|v| parse(v).unwrap().song).collect();
        assert_eq!(heard, [Some("youtube:a1".to_owned()), Some("youtube:b2".to_owned())]);
    }

    #[test]
    fn the_limit_holds_a_sender_however_their_reactions_are_split_by_song() {
        // Sending: each tap is held to `Limit` before it goes in the box, whatever song.
        let t0 = Instant::now();
        let mut l = Limit::default();
        let mut o = Outbox::default();
        for i in 0..12 {
            let song = Some(if i < 5 { "youtube:a1" } else { "youtube:b2" }.to_owned());
            if l.take(1, t0) == 1 {
                o.add(0, song, t0);
            }
        }
        let sent: u64 = o.take(t0).iter().map(|m| m["react"]["e"]["heart"].as_u64().unwrap()).sum();
        assert_eq!(sent, Limit::BURST as u64);
        // Hearing: one sender's messages, split by song, share their one `Limit`.
        let mut theirs = Limit::default();
        let a = parse(&json!({"react": {"from": "abc", "e": {"heart": 6}, "song": "youtube:a1"}})).unwrap();
        let b = parse(&json!({"react": {"from": "abc", "e": {"heart": 6}, "song": "youtube:b2"}})).unwrap();
        assert_eq!((theirs.take(a.counts[0].1, t0), theirs.take(b.counts[0].1, t0)), (6, 2));
    }

    #[test]
    fn reactions_are_read_from_the_room_and_all_else_is_passed_over() {
        let h = parse(&json!({"react": {"from": "a1b2c3d4e5f6", "e": {"heart": 3, "skull": 1}, "song": "spotify:track:x"}})).unwrap();
        assert_eq!(h, Heard { from: "a1b2c3d4e5f6".into(), counts: vec![(0, 3), (6, 1)], song: Some("spotify:track:x".into()) });
        // An older noobify's, or through an older relay: no song.
        let h = parse(&json!({"react": {"from": "a1b2c3d4e5f6", "e": {"heart": 3, "skull": 1}}})).unwrap();
        assert_eq!(h, Heard { from: "a1b2c3d4e5f6".into(), counts: vec![(0, 3), (6, 1)], song: None });
        // A newer noobify's kind, a count past a second's, a sender that isn't an id, a
        // song that isn't one.
        let h = parse(&json!({"react": {"from": "<b>x</b>", "e": {"sparkles": 2, "fire": 999, "wow": -1, "cry": "2"}, "song": 7}})).unwrap();
        assert_eq!(h, Heard { from: String::new(), counts: vec![(1, Limit::BURST)], song: None });
        for odd in [json!(""), json!("x".repeat(MOST_KEY + 1))] {
            assert_eq!(parse(&json!({"react": {"e": {"heart": 1}, "song": odd}})).unwrap().song, None);
        }
        assert_eq!(parse(&json!({"react": {"e": {"sparkles": 2}}})), None);
        assert_eq!(parse(&json!({"react": {"e": {"heart": 0}}})), None);
        assert_eq!(parse(&json!({"react": "heart"})), None);
        // What else the room says isn't a reaction.
        for other in [json!({"now": {"track": {}}}), json!({"listeners": 2, "reacts": true}), json!({"ask": {"do": "react"}}), json!({"faces": []})] {
            assert_eq!(parse(&other), None);
        }
    }

    /// v0.5.0-beta.8's `parse` (src/reactions.rs there), word for word but for its name
    /// and its `Heard { from, counts }` given as a pair: what an older noobify makes of a
    /// reaction. (It reads `from` and `e` and nothing else of it.)
    fn parse_beta8(v: &Value) -> Option<(String, Vec<(usize, usize)>)> {
        let r = v.get("react")?;
        let from = r["from"].as_str().filter(|f| f.len() <= 16 && f.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_default().to_owned();
        let counts: Vec<(usize, usize)> = r["e"].as_object()?.iter().filter_map(|(w, n)| Some((kind_of(w)?, (n.as_u64()? as usize).min(Limit::BURST)))).filter(|(_, n)| *n > 0).collect();
        (!counts.is_empty()).then_some((from, counts))
    }

    #[test]
    fn an_older_noobify_reads_a_reaction_with_its_song_as_it_did_without() {
        let mut o = Outbox::default();
        let t0 = Instant::now();
        o.add(0, Some("youtube:a1".into()), t0);
        o.add(5, Some("youtube:a1".into()), t0);
        let mut sent = o.take(t0).remove(0);
        // As the relay hands it on, saying who it is from.
        sent["react"]["from"] = json!("a1b2c3d4e5f6");
        let mut without = sent.clone();
        without["react"].as_object_mut().unwrap().remove("song");
        assert_eq!(parse_beta8(&sent), Some(("a1b2c3d4e5f6".into(), vec![(5, 1), (0, 1)])));
        assert_eq!(parse_beta8(&sent), parse_beta8(&without));
        // And an older one's, with none, here.
        assert_eq!(parse(&without).unwrap().song, None);
    }

    #[test]
    fn a_like_is_read_from_the_room_and_an_older_noobify_passes_it_over() {
        let msg = json!({"liked": {"from": "a1b2c3d4e5f6", "song": "youtube:a1"}});
        assert_eq!(parse_like(&msg), Some(("a1b2c3d4e5f6".into(), "youtube:a1".into())));
        // Not a reaction, here or to an older noobify.
        assert_eq!(parse(&msg), None);
        assert_eq!(parse_beta8(&msg), None);
        // From nobody, or of no song: nothing.
        for odd in [json!({"liked": {"song": "youtube:a1"}}), json!({"liked": {"from": "<b>", "song": "youtube:a1"}}), json!({"liked": {"from": "a1b2c3d4e5f6", "song": ""}}), json!({"liked": {"from": "a1b2c3d4e5f6", "song": "x".repeat(MOST_KEY + 1)}}), json!({"liked": "youtube:a1"}), json!({"react": {"e": {"heart": 1}}})] {
            assert_eq!(parse_like(&odd), None, "{odd}");
        }
    }

    #[test]
    fn a_reaction_pops_rises_and_fades() {
        let (start, pop, shows) = flight_at(0.0, 0.5, false);
        assert!(start.length() < 1.0 && pop < 0.7 && shows == 0.0);
        let (mid, _, shows) = flight_at(0.5, 0.5, false);
        assert!(mid.y < -150.0 && shows == 1.0);
        let (end, _, shows) = flight_at(1.0, 0.5, false);
        assert!(end.y < mid.y && shows == 0.0);
        // Animations off in Windows: it stays where it is.
        let (still, _, _) = flight_at(0.5, 0.5, true);
        assert_eq!(still, egui::Vec2::ZERO);
    }

    /// Thrown from a face on the rail, a row of the party's list, or one's own corner: it
    /// starts on the picture, goes left, and none of it is ever past the window's side.
    #[test]
    fn one_thrown_from_a_picture_arcs_left_and_never_leaves_the_page() {
        let page = Rect::from_min_max(pos2(4.0, 66.0), pos2(1276.0, 620.0));
        let faces = [(1240.0, 144.0), (1240.0, 190.0), (1240.0, 330.0), (1011.0, 210.0), (1100.0, 31.0), (1262.0, 610.0), (20.0, 300.0)];
        for (x, y) in faces {
            let from = pos2(x, y);
            for i in 0..=20 {
                let (slot, seed) = (i as f32 / 20.0, (i * 7 % 21) as f32 / 20.0);
                let way = |p: f32| thrown(from, p, slot, seed, SIZE, page);
                if x + SIZE / 2.0 <= page.right() && x - SIZE / 2.0 >= page.left() && y + SIZE / 2.0 <= page.bottom() {
                    assert!((way(0.0) - from).length() < 0.01, "{from:?}: starts at {:?}", way(0.0));
                }
                for n in 0..=60 {
                    let size = SIZE * flight_at(n as f32 / 60.0, seed, false).1;
                    let at = thrown(from, n as f32 / 60.0, slot, seed, size, page);
                    assert!(at.x + size / 2.0 <= page.right() + 0.01 && at.x - size / 2.0 >= page.left() - 0.01, "{from:?}: {at:?}");
                    assert!(at.y + size / 2.0 <= page.bottom() + 0.01 && at.y >= y.min(page.top() + size / 2.0) - 0.01, "{from:?}: {at:?}");
                }
                if x > 200.0 {
                    let end = way(1.0);
                    assert!(from.x - end.x > 60.0, "{from:?}: {end:?}");
                    // Up where there is room to, down from the top bar.
                    assert_eq!(end.y < from.y, y > 100.0, "{from:?}: {end:?}");
                }
            }
        }
    }

    /// Whose picture is in sight throws it; else it rises over the party's button, or in
    /// the page's corner when that isn't drawn either.
    #[test]
    fn a_reaction_starts_at_its_sender_s_picture_or_the_party_s_button() {
        use crate::party_anchors::{PILL, Place, record};
        let page = Rect::from_min_max(pos2(4.0, 66.0), pos2(1276.0, 620.0));
        let ctx = egui::Context::default();
        let (face, pill) = (Rect::from_center_size(pos2(1240.0, 144.0), vec2(36.0, 36.0)), Rect::from_center_size(pos2(900.0, 660.0), vec2(50.0, 28.0)));
        let raw = || egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))), ..Default::default() };
        let draw = |ui: &mut egui::Ui| {
            assert_eq!(Start::of(ui.ctx(), "a1", page), Start::Lane(lane(page, None)));
            record(ui, PILL, Place::Panel, pill);
            record(ui, "a1", Place::Panel, face);
            assert_eq!(Start::of(ui.ctx(), "a1", page), Start::Face(Anchor { rect: face, layer: ui.layer_id() }));
            for unseen in ["b2", ""] {
                assert_eq!(Start::of(ui.ctx(), unseen, page), Start::Lane(lane(page, Some(pill))));
            }
        };
        ctx.run_ui(raw(), draw).textures_delta.clear();
    }

    #[test]
    fn a_reaction_keeps_within_where_it_may_go() {
        let bounds = Rect::from_min_max(pos2(100.0, 70.0), pos2(400.0, 600.0));
        // Low down, with room: its whole rise, and its top end fades out at the top.
        let (top, _, _) = flight_at(1.0, 1.0, false);
        assert_eq!(within(pos2(300.0, 590.0), top, 30.0, bounds).y, 590.0 + top.y);
        // Near the top: a shorter rise, ending in the fade at the top, not past it.
        let near = within(pos2(300.0, 150.0), top, 30.0, bounds);
        assert!(near.y > 70.0 - 15.0 && near.y < 150.0);
        // Swaying off a side: kept in.
        let off = within(pos2(395.0, 300.0), vec2(40.0, -50.0), 30.0, bounds);
        assert_eq!(off.x, 385.0);
    }

    #[test]
    fn a_burst_of_one_fans_out_and_goes_one_after_another() {
        let mut sky = Sky::default();
        for _ in 0..20 {
            sky.add("spammer".into(), 6, 10.0, 0.5);
        }
        // No two set off together, and each a little after the one before.
        let borns: Vec<f64> = sky.flights.iter().map(|f| f.born).collect();
        assert_eq!(borns[0], 10.0);
        assert!(borns.windows(2).all(|w| (w[1] - w[0] - Sky::STAGGER).abs() < 1e-9));
        // Across the lane: any few in a row are well apart, and the burst covers it.
        let slots: Vec<f32> = sky.flights.iter().map(|f| f.slot).collect();
        for w in slots.windows(3) {
            assert!((w[0] - w[1]).abs() > 0.2 && (w[1] - w[2]).abs() > 0.2 && (w[0] - w[2]).abs() > 0.1, "{w:?}");
        }
        assert!(slots.iter().cloned().fold(1.0, f32::min) < 0.1 && slots.iter().cloned().fold(0.0, f32::max) > 0.9);
        // Who sent the next doesn't matter: the lane is one stream.
        sky.add("other".into(), 0, 10.0, 0.5);
        assert!(sky.flights.last().unwrap().born > borns[19]);
    }

    #[test]
    fn too_many_at_once_and_the_oldest_fade_out_early() {
        let mut sky = Sky::default();
        let (life, mut now) = (2.6, 0.0);
        for _ in 0..Sky::MOST_WAITING + 5 {
            sky.add("spammer".into(), 6, now, 0.5);
        }
        // Past those waiting at most, more are let go.
        assert_eq!(sky.flights.len(), 1 + Sky::MOST_WAITING, "one off now, the rest waiting");
        // As they set off, never more than `MOST_SHOWN` are seen whole; the oldest go.
        let mut first_gone = None;
        while now < 8.0 {
            sky.step(now, life);
            let whole = sky.flights.iter().filter(|f| f.born <= now && f.retired.is_none()).count();
            assert!(whole <= Sky::MOST_SHOWN);
            if first_gone.is_none() && sky.flights[0].retired.is_some() {
                first_gone = Some(now);
                // It was the oldest, and fades rather than vanishes.
                assert!(sky.flights.iter().skip(1).all(|f| f.retired.is_none()));
                assert_eq!(Sky::kept(&sky.flights[0], now), 1.0);
                assert!(Sky::kept(&sky.flights[0], now + Sky::RETIRING / 2.0) > 0.4);
            }
            now += 1.0 / 60.0;
        }
        assert!(first_gone.is_some_and(|t| t < life), "the oldest made room before its flight was over");
        assert!(sky.flights.is_empty(), "and all are gone once their flights are over");
    }

    #[test]
    fn a_reaction_rises_from_when_it_got_here_whatever_the_senders_clock() {
        // The room's message has no time in it: one carrying one (a sender's clock
        // minutes ahead or behind) reads the same.
        let plain = parse(&json!({"react": {"from": "host", "e": {"heart": 2}}})).unwrap();
        for skew_ms in [-300_000i64, 300_000] {
            let at = 1_800_000_000_000i64 + skew_ms;
            assert_eq!(parse(&json!({"react": {"from": "host", "at": at, "t": at, "e": {"heart": 2}}})).unwrap(), plain);
        }
        // It sets off when it got here, on this noobify's clock, and is on its way up a
        // moment later.
        let mut sky = Sky::default();
        sky.add("host".into(), 0, 42.0, 0.5);
        assert_eq!(sky.flights[0].born, 42.0);
        let lane = lane(Rect::from_min_max(pos2(0.0, 70.0), pos2(1280.0, 700.0)), None);
        let (moved, _, shows) = flight_at(((43.0 - sky.flights[0].born) / 2.6) as f32, 0.5, false);
        let origin = pos2(lane.center().x, lane.bottom() - 20.0);
        assert!(within(origin, moved, SIZE, lane).y < origin.y - 100.0 && shows == 1.0);
    }

    #[test]
    fn the_lane_is_over_the_page_never_the_player_bar() {
        let page = Rect::from_min_max(pos2(8.0, 70.0), pos2(1272.0, 700.0));
        // Party's view closed: up the page's right side, from just above the player bar.
        let l = lane(page, None);
        assert_eq!((l.bottom(), l.right(), l.width(), l.height()), (700.0, 1262.0, LANE_WIDE, LANE_HIGH));
        // Over the party's button, the same size, wherever the bar has it: in the page.
        let pill = |x: f32| Rect::from_center_size(pos2(x, 740.0), vec2(40.0, 28.0));
        let l = lane(page, Some(pill(1000.0)));
        assert_eq!((l.bottom(), l.center().x, l.width(), l.height()), (700.0, 1000.0, LANE_WIDE, LANE_HIGH));
        for x in [0.0, 1270.0] {
            assert!(page.shrink2(vec2(LANE_IN, 0.0)).contains_rect(lane(page, Some(pill(x)))), "{x}");
        }
        // A short window: no higher than the page, nor below it.
        let short = Rect::from_min_max(pos2(8.0, 70.0), pos2(600.0, 300.0));
        let l = lane(short, None);
        assert!(l.top() >= short.top() && l.bottom() <= short.bottom());
    }
}
