//! A party member's listening stats, on their stats card (see `stats_card`): right-click
//! someone in the party's list, View listening stats.
//!
//! Nothing of anyone's listening is kept anywhere but on their own PC. So the stats are
//! asked of the member's own noobify, through the party's room, each time: this one
//! says "stats?" to them alone (see `along::pass`), and theirs answers with a summary
//! of a few KB, if they share their stats in parties (Settings, on by default), and
//! with only what they chose to show: the same choice as their Discord widget's (see
//! `discord_link::ITEMS`), and the playlist they showcase, if any. Covers go as the web
//! addresses they have on the places songs come from, never anything of their PC. An
//! answer is kept in memory for the party, and asked again when the card is opened
//! more than two minutes on.
//!
//! Asks are few: one at a time to each member and one in 10 s to the same one, and
//! one in 2 s from this noobify in all (so a second friend's card isn't held up by
//! the first's for long). An answer that hasn't come in 8 s is taken as none (an older noobify, or
//! relay, which pays the ask no mind).

use crate::stats::Play;
use crate::stats_card::{Body, Card, Did, Pick, Span, Who};
use eframe::egui::{self, Rect, Ui, pos2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The ask, and its answer, as said in the room.
pub const ASK: &str = "stats?";
pub const ANSWER: &str = "stats";

/// The most an answer comes to, as sent: well within one message to the relay.
const MOST_BYTES: usize = 3800;

/// How long an answer is waited for, how long one is good for, how often this noobify
/// asks anyone, and how often it asks the same member.
const WAIT: Duration = Duration::from_secs(8);
const FRESH: Duration = Duration::from_secs(120);
const EVERY: Duration = Duration::from_secs(2);
const EACH_EVERY: Duration = Duration::from_secs(10);

/// How often this noobify answers any one member: they ask at most every 10 s.
const ANSWERS_EVERY: Duration = Duration::from_secs(3);

/// What this listener shares of their stats with friends in a party.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Sharing {
    /// Whether their noobify answers at all.
    pub on: bool,
    /// The playlist of theirs they show off on the card, if any.
    pub showcase: Option<Showcase>,
}

impl Default for Sharing {
    fn default() -> Self {
        Sharing { on: true, showcase: None }
    }
}

/// A playlist shown off: its id in the library, and its name and cover as they were
/// when it was picked (or Settings last saw it).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Showcase {
    pub id: String,
    pub name: String,
    pub art: Option<String>,
}

// ---- The summary ----

/// A cover that may go to (or be shown from) a friend: a web address on one of the
/// places songs come from, not too long. Never a file of anyone's PC.
fn art_to_share(art: Option<&str>) -> Option<String> {
    art.filter(|a| a.len() <= 300 && crate::along::cover_from_known_place(a)).map(str::to_owned)
}

/// A name as the card shows it.
fn name(s: &str) -> String {
    crate::along::clean(s, 80)
}

fn pick(name_of: &str, by: &str, art: Option<&str>) -> Pick {
    Pick { name: name(name_of), by: name(by), art: art_to_share(art) }
}

/// The card of the listens in `plays` (in the order they were played) over `span` (this
/// week, the last 30 days, this year, or all of them: see `Span::days`), `today` being
/// a local day as `stats::day_of` counts them: only what `shown` says of `ITEMS`, and
/// the playlist showcased. (The streak and the first listen are the same in each.)
fn summary(plays: &[Play], today: i64, shown: impl Fn(&str) -> bool, showcase: Option<&Showcase>, span: Span) -> Card {
    summary_with(plays, today, shown, showcase, span, &crate::stats::Lookups::kept())
}

/// `summary`, each listen's day told by `look` (a test's own zone), with what one's own
/// card tells besides (`stats::rich`: never sent, see `Card::rich`).
fn summary_with(plays: &[Play], today: i64, shown: impl Fn(&str) -> bool, showcase: Option<&Showcase>, span: Span, look: &crate::stats::Lookups) -> Card {
    let f = crate::discord_link::figures(plays, &[], today);
    let first = plays.iter().map(|p| (p.at as i64 + (look.offset_at)(p.at)).div_euclid(86_400)).min();
    let (from, to) = span.days(today, first);
    let picked = crate::stats::in_days(plays, from, to, look);
    let [artists, songs, _] = crate::stats::tops(&picked, 3);
    let [_, _, album] = crate::stats::favourites(&picked);
    let ms: u64 = picked.iter().map(|p| p.ms as u64).sum();
    let has = |item: &str| shown(item).then_some(());
    Card {
        span,
        artists: if shown("top_artist") { artists.iter().map(|(n, _, art)| pick(n, "", art.as_deref())).collect() } else { Vec::new() },
        songs: if shown("top_song") { songs.iter().map(|(n, by, art)| pick(n, by, art.as_deref())).collect() } else { Vec::new() },
        album: has("top_album").and(album.as_ref()).map(|(n, by, art)| pick(n, by, art.as_deref())),
        hours: has("hours_month").map(|_| (ms as f64 / 360_000.0).floor() / 10.0),
        plays: has("songs_month").map(|_| picked.len() as u64),
        streak: has("streak_days").map(|_| f.streak_days),
        since: has("listening_since").and(f.listening_since),
        list: showcase.filter(|s| !s.name.trim().is_empty()).map(|s| pick(&s.name, "", s.art.as_deref())),
        today,
        rich: cleaned(crate::stats::rich(plays, from, to, today, look)),
    }
}

/// What one's own card tells besides, its songs named and pictured as a card's are
/// (`pick`): names cut short, covers only from the web.
fn cleaned(mut rich: crate::stats_card::Rich) -> crate::stats_card::Rich {
    let tidy = |p: &mut Pick| *p = pick(&p.name, &p.by, p.art.as_deref());
    if let Some((p, ..)) = rich.on_repeat.as_mut() {
        tidy(p);
    }
    if let Some((p, _)) = rich.find.as_mut() {
        tidy(p);
    }
    rich.styles = rich.styles.iter().map(|s| name(s)).filter(|s| !s.is_empty()).collect();
    rich
}

/// The answer that carries `card`, within `MOST_BYTES`: covers are left off, the
/// showcased playlist's first and the top artist's last, then names are said shorter.
fn fit(mut card: Card) -> Value {
    let answer = |card: &Card| json!({"do": ANSWER, "card": card});
    let size = |card: &Card| answer(card).to_string().len();
    while size(&card) > MOST_BYTES {
        let arts = card.list.iter_mut().chain(card.album.iter_mut()).chain(card.songs.iter_mut().rev()).chain(card.artists.iter_mut().rev());
        let Some(p) = arts.into_iter().find(|p| p.art.is_some()) else { break };
        p.art = None;
    }
    if size(&card) > MOST_BYTES {
        let all = card.list.iter_mut().chain(card.album.iter_mut()).chain(card.songs.iter_mut()).chain(card.artists.iter_mut());
        for p in all {
            p.name = crate::along::clean(&p.name, 40);
            p.by = crate::along::clean(&p.by, 40);
        }
    }
    answer(&card)
}

// ---- Taste match ----

/// The fewest of this listener's own listens, and of the tops on a friend's card, that
/// a taste match is worked out from: fewer says nothing true.
const TASTE_PLAYS: usize = 10;
const TASTE_TOPS: usize = 2;
/// The most songs a blend queues.
const BLEND_MOST: usize = 8;

/// What this listener and a friend have in common, from the friend's `card` as it came
/// and this listener's own listens (`mine`, today being `today`): the share of what
/// tops their card (their artists, songs and album, the first counting most) this
/// listener plays too (an artist among their own most played of the last 90 days in
/// full, one played ever by half; a song or album played ever in full, a song by an
/// artist they play by half); the artists in common; and a blend to queue, their songs
/// and this listener's own of those artists (else their own most played), one and
/// one. The same card and listens give the same, in any order. `None` for too little
/// to tell. Nothing is asked of anyone for it, nor sent: it is the card and this PC.
pub(crate) fn taste(card: &Card, mine: &[Play], today: i64) -> Option<crate::stats_card::Taste> {
    use crate::lyrics::norm;
    // (Their tops each once, by its name made plain, and none whose name is nothing
    // made plain: a card may say anything.)
    let mut seen = std::collections::HashSet::new();
    let their_artists: Vec<&Pick> = card.artists.iter().filter(|a| {
        let k = norm(&a.name);
        !k.is_empty() && seen.insert(k)
    }).take(3).collect();
    let song_key = |name: &str, by: &str| {
        let n = norm(name);
        (!n.is_empty()).then(|| format!("{n}\u{1f}{}", norm(by)))
    };
    let mut seen = std::collections::HashSet::new();
    let their_songs: Vec<&Pick> = card.songs.iter().filter(|s| song_key(&s.name, &s.by).is_some_and(|k| seen.insert(k))).take(3).collect();
    let their_album = card.album.as_ref().filter(|a| song_key(&a.name, &a.by).is_some());
    let tops = their_artists.len() + their_songs.len() + their_album.iter().count();
    if mine.len() < TASTE_PLAYS || tops < TASTE_TOPS {
        return None;
    }
    // What this listener plays: their most played artists of the last 90 days, every
    // artist, song and album ever, all by their names made plain (see `lyrics::norm`),
    // none by a name that is nothing made plain.
    let lately: Vec<&Play> = mine.iter().filter(|p| crate::stats::day_of(p.at) > today - 90).collect();
    let [near, songs_now, _] = crate::stats::tops(&lately, 50);
    let near: std::collections::HashSet<String> = near.iter().map(|(n, ..)| norm(n)).filter(|k| !k.is_empty()).collect();
    let artists: std::collections::HashSet<String> = mine.iter().map(|p| norm(&p.artist)).filter(|k| !k.is_empty()).collect();
    let songs: std::collections::HashSet<String> = mine.iter().filter_map(|p| song_key(&p.name, &p.artist)).collect();
    let albums: std::collections::HashSet<String> = mine.iter().filter(|p| !p.album.is_empty()).filter_map(|p| song_key(&p.album, &p.artist)).collect();
    let artist_score = |name: &str| {
        let k = norm(name);
        if k.is_empty() {
            0.0
        } else if near.contains(&k) {
            1.0
        } else if artists.contains(&k) {
            0.5
        } else {
            0.0
        }
    };
    let known = |set: &std::collections::HashSet<String>, name: &str, by: &str| song_key(name, by).is_some_and(|k| set.contains(&k));

    // Their tops, the first counting most: 3, 2, 1; their album 2.
    let (mut got, mut all) = (0.0f32, 0.0f32);
    let mut shared = Vec::new();
    for (i, a) in their_artists.iter().enumerate() {
        let (w, s) = ((3 - i) as f32, artist_score(&a.name));
        (got, all) = (got + w * s, all + w);
        if s > 0.0 {
            shared.push(a.name.clone());
        }
    }
    for (i, song) in their_songs.iter().enumerate() {
        let w = (3 - i) as f32;
        let s = if known(&songs, &song.name, &song.by) { 1.0 } else { artist_score(&song.by).min(0.5) };
        (got, all) = (got + w * s, all + w);
    }
    if let Some(album) = their_album {
        (got, all) = (got + if known(&albums, &album.name, &album.by) { 2.0 } else { 0.0 }, all + 2.0);
    }
    let pct = (got * 100.0 / all).round().clamp(0.0, 100.0) as u8;

    // The blend: their songs (as played here, when they are) and this listener's own,
    // one and one: theirs of the artists in common first, else their most played.
    // (The latest play of it, whatever order the listens are in.)
    let as_played = |name: &str, by: &str| {
        let key = song_key(name, by)?;
        mine.iter().filter(|p| song_key(&p.name, &p.artist).as_ref() == Some(&key)).max_by(|a, b| (a.at, &a.uri).cmp(&(b.at, &b.uri))).map(|p| p.track())
    };
    let theirs: Vec<crate::api::Track> = their_songs.iter().map(|s| as_played(&s.name, &s.by).unwrap_or_else(|| crate::stats_card::song_of(s))).collect();
    let common: std::collections::HashSet<String> = shared.iter().map(|n| norm(n)).collect();
    let mut own: Vec<(String, String)> = songs_now.iter().filter(|(_, by, _)| common.contains(&norm(by))).map(|(n, by, _)| (n.clone(), by.clone())).collect();
    own.extend(songs_now.iter().map(|(n, by, _)| (n.clone(), by.clone())));
    let mut own = own.into_iter().filter_map(|(n, by)| as_played(&n, &by));
    let mut blend: Vec<crate::api::Track> = Vec::new();
    let mut taken = std::collections::HashSet::new();
    let mut put = |blend: &mut Vec<crate::api::Track>, t: crate::api::Track| taken.insert(song_key(&t.name, &t.artists).unwrap_or_else(|| t.uri.clone())) && {
        blend.push(t);
        true
    };
    for t in theirs {
        put(&mut blend, t);
        for next in own.by_ref() {
            if put(&mut blend, next) {
                break;
            }
        }
    }
    blend.truncate(BLEND_MOST);
    Some(crate::stats_card::Taste { pct, artists: shared, blend })
}

/// How long the same blend, asked again, is taken for the same press (so a double
/// press, or a second one soon after, queues it once).
const BLEND_AGAIN: Duration = Duration::from_secs(60);

/// Where a blend goes, and what is said of it: `songs` as Blend queue would queue them,
/// `guest` saying whether this listener listens along (`Some(host takes songs)`), `last`
/// the blend last queued and when. A guest's go to the host only as it can take them
/// (a song known by its name alone can't be: see `can_ask`, the party's own test), none to a host too old
/// to take any; the same blend again within `BLEND_AGAIN` is not queued twice. What is
/// said counts what goes, never what was meant to.
pub(crate) fn blend_to_queue(songs: Vec<crate::api::Track>, guest: Option<bool>, last: &mut Option<(Instant, Vec<String>)>, now: Instant, can_ask: impl Fn(&crate::api::Track) -> bool) -> (Vec<crate::api::Track>, String) {
    if guest == Some(false) {
        return (Vec::new(), "Blend queue: this party's host can't take songs from you".to_owned());
    }
    let songs: Vec<crate::api::Track> = if guest.is_some() { songs.into_iter().filter(|t| can_ask(t)).collect() } else { songs };
    if songs.is_empty() {
        let why = if guest.is_some() { "Blend queue: none of these songs can go to the host yet" } else { "Blend queue: nothing to add" };
        return (Vec::new(), why.to_owned());
    }
    let keys: Vec<String> = songs.iter().map(|t| t.uri.clone()).collect();
    if let Some((at, before)) = last.as_ref()
        && *before == keys
        && now.duration_since(*at) < BLEND_AGAIN
    {
        return (Vec::new(), "Blend queue: already added".to_owned());
    }
    *last = Some((now, keys));
    let n = songs.len();
    let said = if n == 1 { "Blend queue: 1 song added".to_owned() } else { format!("Blend queue: {n} songs added") };
    (songs, said)
}

/// How many of `songs` a blend would queue (see `blend_to_queue`): all of them, but a
/// guest's only those the host can take, and none to a host too old to take any.
pub(crate) fn blend_goes(songs: &[crate::api::Track], guest: Option<bool>, can_ask: impl Fn(&crate::api::Track) -> bool) -> usize {
    match guest {
        None => songs.len(),
        Some(false) => 0,
        Some(true) => songs.iter().filter(|t| can_ask(t)).count(),
    }
}

/// The blend last queued, and when (see `blend_to_queue`).
pub(crate) static LAST_BLEND: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);

/// What a member said to this noobify.
#[derive(Debug, PartialEq)]
enum Heard {
    /// They ask for this listener's stats.
    Ask,
    /// Their stats, or `None`: they don't share them.
    Answer(Option<Card>),
}

/// A member's word, read as nothing more than it may be: names cut short and cleaned
/// of anything hidden, covers only from the places songs come from, three of each
/// top at most, figures within reason. `None` for anything else.
fn parse(v: &Value) -> Option<Heard> {
    match v["do"].as_str()? {
        ASK => Some(Heard::Ask),
        ANSWER if v["shared"] == false => Some(Heard::Answer(None)),
        ANSWER => {
            let card: Card = serde_json::from_value(v["card"].clone()).ok()?;
            let clean = |p: &Pick| pick(&p.name, &p.by, p.art.as_deref());
            let named = |p: &Pick| !name(&p.name).is_empty();
            Some(Heard::Answer(Some(Card {
                span: Span::Month,
                artists: card.artists.iter().filter(|p| named(p)).take(3).map(clean).collect(),
                songs: card.songs.iter().filter(|p| named(p)).take(3).map(clean).collect(),
                album: card.album.as_ref().filter(|p| named(p)).map(clean),
                hours: card.hours.filter(|h| h.is_finite()).map(|h| h.clamp(0.0, 744.0)),
                plays: card.plays.map(|n| n.min(100_000)),
                streak: card.streak.map(|n| n.min(100_000)),
                // (From noobify's first year on, and not after tomorrow.)
                since: card.since.filter(|d| (19_000..=crate::stats::day_of(crate::now_secs()) + 1).contains(d)),
                list: card.list.as_ref().filter(|p| named(p)).map(clean),
                ..Default::default()
            })))
        }
        _ => None,
    }
}

// ---- Asking ----

/// What came of asking a member.
#[derive(Clone, Debug, PartialEq)]
enum Got {
    Card(Card),
    NotShared,
    Unreached,
}

/// What this noobify knows of one member's stats.
#[derive(Debug)]
struct Entry {
    /// Who they were when asked: another in their place (a new host) is asked anew.
    name: String,
    got: Option<(Got, Instant)>,
    /// When the ask waiting on an answer went.
    asked: Option<Instant>,
    /// An ask is wanted, and goes as soon as it may.
    due: bool,
    /// When this member was last asked.
    last: Option<Instant>,
}

/// What the card shows of a member.
#[derive(Clone, Debug, PartialEq)]
pub enum View {
    Asking,
    Card(Card),
    NotShared,
    Unreached,
}

/// Asks made and answered in one party.
#[derive(Default)]
struct Asks {
    /// The room these are of.
    room: String,
    members: BTreeMap<String, Entry>,
    /// When this noobify last asked anyone.
    last: Option<Instant>,
    /// When it last answered each member.
    answered: BTreeMap<String, Instant>,
}

impl Asks {
    /// The card of member `id` (called `name`) is opened: asked for unless an answer
    /// fresher than `FRESH` is here, or an ask is on its way.
    fn open(&mut self, id: &str, name: &str, now: Instant) {
        let e = self.members.entry(id.to_owned()).or_insert_with(|| Entry { name: name.to_owned(), got: None, asked: None, due: false, last: None });
        if e.name != name {
            *e = Entry { name: name.to_owned(), got: None, asked: None, due: false, last: None };
        }
        if e.asked.is_none() && e.got.as_ref().is_none_or(|(_, at)| now.duration_since(*at) >= FRESH) {
            e.due = true;
        }
    }

    /// Asked again, whatever is here (Try again).
    fn again(&mut self, id: &str) {
        if let Some(e) = self.members.get_mut(id).filter(|e| e.asked.is_none()) {
            e.due = true;
        }
    }

    /// Gives up on answers that didn't come in time, and sends the asks due that may
    /// go (`send` says whether one went): not within `EVERY` of the last to anyone, nor
    /// `EACH_EVERY` of the last to the same member. How long until the next waiting
    /// may, if one waits.
    fn poll(&mut self, now: Instant, mut send: impl FnMut(&str) -> bool) -> Option<Duration> {
        let mut wait: Option<Duration> = None;
        let mut wait_for = |d: Duration| wait = Some(wait.map_or(d, |w| w.min(d)));
        for (id, e) in self.members.iter_mut() {
            if e.asked.is_some_and(|at| now.duration_since(at) >= WAIT) {
                (e.asked, e.got) = (None, Some((Got::Unreached, now)));
            }
            if !e.due || e.asked.is_some() {
                continue;
            }
            let since = |last: Option<Instant>, every: Duration| last.map(|l| now.duration_since(l)).filter(|s| *s < every).map(|s| every - s);
            if let Some(left) = since(e.last, EACH_EVERY).into_iter().chain(since(self.last, EVERY)).max() {
                wait_for(left);
                continue;
            }
            e.due = false;
            if send(id) {
                (e.asked, e.last, self.last) = (Some(now), Some(now), Some(now));
            } else {
                e.got = Some((Got::Unreached, now));
            }
        }
        wait
    }

    /// `from`'s answer. Only from one asked: nobody else's stats are taken.
    fn answer(&mut self, from: &str, got: Got, now: Instant) -> bool {
        let Some(e) = self.members.get_mut(from) else { return false };
        (e.asked, e.got) = (None, Some((got, now)));
        true
    }

    fn view(&self, id: &str) -> View {
        let Some(e) = self.members.get(id) else { return View::Asking };
        let waiting = e.asked.is_some() || e.due;
        match &e.got {
            // (A card is shown while it is asked for anew.)
            Some((Got::Card(c), _)) => View::Card(c.clone()),
            _ if waiting => View::Asking,
            Some((Got::NotShared, _)) => View::NotShared,
            Some((Got::Unreached, _)) => View::Unreached,
            None => View::Asking,
        }
    }

    /// Whether to answer `from` now: not more often than `ANSWERS_EVERY`.
    fn may_answer(&mut self, from: &str, now: Instant) -> bool {
        if self.answered.get(from).is_some_and(|at| now.duration_since(*at) < ANSWERS_EVERY) {
            return false;
        }
        self.answered.insert(from.to_owned(), now);
        true
    }
}

static ASKS: Mutex<Option<Asks>> = Mutex::new(None);

/// The asks of the party this noobify is in: a new party starts afresh.
fn with<R>(f: impl FnOnce(&mut Asks) -> R) -> R {
    let room = crate::along::room().door;
    let mut asks = ASKS.lock().unwrap();
    let asks = asks.get_or_insert_with(Asks::default);
    if asks.room != room {
        *asks = Asks { room, ..Default::default() };
    }
    f(asks)
}

/// What a member said to this noobify alone, through the room (see `along::pass`).
/// Called on the thread that keeps the room.
pub fn heard(v: &Value, from: &str) {
    match parse(v) {
        Some(Heard::Ask) => {
            if !with(|a| a.may_answer(from, Instant::now())) {
                return;
            }
            let from = from.to_owned();
            // (Reading the listening log takes a moment: not on the room's thread.)
            crate::pool::spawn(move || {
                crate::along::pass(&from, answer());
            });
        }
        Some(Heard::Answer(card)) => {
            let got = card.map_or(Got::NotShared, Got::Card);
            if with(|a| a.answer(from, got, Instant::now())) {
                said(from);
                crate::remote::repaint();
            }
        }
        None => {}
    }
}

/// This listener's answer, as their Settings say.
fn answer() -> Value {
    let cfg = crate::config::load();
    if !cfg.party_stats.on {
        return json!({"do": ANSWER, "shared": false});
    }
    fit(own_card(&cfg, Span::Month))
}

/// What this listener shows of their stats over `span`, as a friend would see it (the
/// last 30 days': all-time is for their own card and its picture alone, never sent).
fn own_card(cfg: &crate::config::Config, span: Span) -> Card {
    // (Read again at most once a minute, however many ask.)
    static MADE: Mutex<Vec<(Instant, Vec<String>, Option<Showcase>, Card)>> = Mutex::new(Vec::new());
    let (hidden, showcase) = (cfg.discord_link.hidden.clone(), cfg.party_stats.showcase.clone());
    let mut made = MADE.lock().unwrap();
    made.retain(|(at, h, s, _)| at.elapsed() < Duration::from_secs(60) && *h == hidden && *s == showcase);
    if let Some((.., card)) = made.iter().find(|(.., c)| c.span == span) {
        return card.clone();
    }
    let mut plays = if crate::along::demo() { crate::stats::demo() } else { crate::stats::load() };
    // (Named as the Stats page names them: the same artists, album and covers.)
    crate::stats::dress_known(&mut plays);
    let today = crate::stats::day_of(crate::now_secs());
    let card = summary(&plays, today, |item| !hidden.iter().any(|h| h == item), showcase.as_ref(), span);
    made.push((Instant::now(), hidden, showcase, card.clone()));
    card
}

/// Sends what is due to go (see `Asks::poll`): to the member's noobify, through the
/// room; or, for this listener's own card, or a friend in the demo's party (who isn't
/// really there), made here.
fn poll(me: &str) -> Option<Duration> {
    // (`--member-stats asking`: a card asked for, its answer never given up on.)
    if crate::along::demo() && wanted_at_start().as_deref() == Some("asking") {
        return None;
    }
    with(|a| {
        a.poll(Instant::now(), |id| {
            if id == me {
                let id = id.to_owned();
                crate::pool::spawn(move || heard(&answer(), &id));
                return true;
            }
            if crate::along::demo() {
                let id = id.to_owned();
                crate::pool::spawn(move || {
                    std::thread::sleep(Duration::from_millis(700));
                    // (Taken as it is, not read as a word from the room would be: its
                    // covers are the demo's pictures on this PC, which that drops.)
                    if let Some(got) = demo_answer()
                        && with(|a| a.answer(&id, got, Instant::now()))
                    {
                        said(&id);
                        crate::remote::repaint();
                    }
                });
                return true;
            }
            crate::along::pass(id, json!({"do": ASK}))
        })
    })
}

/// A friend's answer in the demo's party: their card, made of the demo's listening;
/// or, for a test run's screenshots (`--member-stats not-shared`, `unreached`,
/// `asking`), not shared, or none (taken as not reached, in time), or none ever.
fn demo_answer() -> Option<Got> {
    match wanted_at_start().as_deref() {
        Some("not-shared") => Some(Got::NotShared),
        Some("unreached" | "asking") => None,
        _ => {
            let plays = demo_friend_plays();
            let mut card = summary(&plays, crate::stats::day_of(crate::now_secs()), |_| true, Some(&Showcase { id: "own:1".into(), name: "Late night drives".into(), art: None }), Span::Month);
            dress_demo(&mut card, &plays);
            // (As a friend's card comes: what one's own tells besides is never sent.)
            card.rich = Default::default();
            Some(Got::Card(card))
        }
    }
}

/// `--poster member`: a friend's card in the demo's party as it shows here, with how
/// much of their taste is this listener's (see `taste`), as a picture for a test run.
pub(crate) fn golden() -> crate::poster::Draw {
    let plays = demo_friend_plays();
    let today = crate::stats::day_of(crate::now_secs());
    let mut card = summary(&plays, today, |_| true, Some(&Showcase { id: "own:1".into(), name: "Late night drives".into(), art: None }), Span::Month);
    dress_demo(&mut card, &plays);
    // (What a friend's card holds as it comes: never what one's own tells besides.)
    card.rich = Default::default();
    // (This listener plays some of the same, not all: none of one of their artists.)
    let theirs = card.artists.last().map(|a| a.name.clone()).unwrap_or_default();
    let mut mine: Vec<Play> = crate::stats::demo().into_iter().filter(|p| p.artist != theirs).collect();
    crate::stats::dress_known(&mut mine);
    let taste = taste(&card, &mine, today);
    Box::new(move |ui: &mut Ui| {
        let back = ui.painter().add(egui::Shape::Noop);
        let width = ui.available_width();
        let top = ui.cursor().min;
        let side = ((width - 340.0) / 2.0).max(16.0);
        ui.add_space(24.0);
        ui.horizontal_top(|ui| {
            ui.add_space(side);
            ui.vertical(|ui| {
                ui.set_width(340.0);
                ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
                let who = Who { name: "Sam", pic: None, own: false };
                crate::stats_card::show_matched(ui, &who, &Body::Card(&card), taste.as_ref());
            });
        });
        ui.add_space(24.0);
        let all = egui::Rect::from_min_max(top, egui::pos2(top.x + width, ui.cursor().min.y));
        ui.painter().set(back, egui::Shape::rect_filled(all, 0.0, crate::theme::pal().bg.to_opaque()));
    })
}

/// A demo friend's listening: the demo's, as someone who listens most of the day
/// would have it (each play heard again a few times over the hours after).
fn demo_friend_plays() -> Vec<Play> {
    let mut plays: Vec<Play> = crate::stats::demo().into_iter().flat_map(|p| (0..5u64).map(move |k| Play { at: p.at.saturating_sub(k * 47 * 60), ..p.clone() })).collect();
    plays.sort_by_key(|p| p.at);
    plays
}

/// The demo's covers on its card, which a real answer never has (they are pictures of
/// this PC, kept for the look, as only this noobify sees them): each song's and album's
/// own from the plays, each artist's picture from the showcase set, and the demo's
/// covers in turn for what has none (see `App::demo_art`).
fn dress_demo(card: &mut Card, plays: &[Play]) {
    let set = crate::show_set();
    let mut i = 0;
    let mut next = || {
        i += 1;
        crate::App::demo_art(i)
    };
    for p in &mut card.songs {
        p.art = plays.iter().rev().find(|s| s.name == p.name && s.artist == p.by).and_then(|s| s.art.clone()).or_else(&mut next);
    }
    for p in &mut card.artists {
        let pictured = set.and_then(|s| s.artists.iter().find(|a| a.name == p.name)).and_then(|a| crate::show_pic(&a.cover));
        p.art = pictured.or_else(|| plays.iter().rev().find(|s| s.artist == p.name).and_then(|s| s.art.clone())).or_else(&mut next);
    }
    if let Some(p) = &mut card.album {
        p.art = plays.iter().rev().find(|s| s.album == p.name).and_then(|s| s.art.clone()).or_else(&mut next);
    }
    if let Some(p) = &mut card.list {
        p.art = set.and_then(|s| s.playlists.first()).and_then(|l| crate::show_pic(&l.cover)).or_else(&mut next);
    }
}

/// `--member-stats [card|not-shared|unreached|asking]`: a test run opens the card of
/// the first friend in its demo party, as it is in that state.
fn wanted_at_start() -> Option<String> {
    let mut args = crate::args::all().skip_while(|a| a != "--member-stats");
    args.next()?;
    Some(args.next().filter(|a| !a.starts_with("--")).unwrap_or_else(|| "card".into()))
}

/// What a test run is told of an answer that came (see `e2e`).
fn said(_from: &str) {
    #[cfg(feature = "e2e")]
    {
        let party = crate::along::party();
        let who = party.as_ref().and_then(|p| std::iter::once(&p.host).chain(&p.members).find(|m| m.id == _from)).map_or(_from.to_owned(), |m| m.name.clone());
        let what = match with(|a| a.view(_from)) {
            View::Card(c) => format!("card {}", c.artists.first().map_or("-", |a| a.name.as_str())),
            View::NotShared => "not-shared".into(),
            View::Unreached => "unreached".into(),
            View::Asking => "asking".into(),
        };
        crate::e2e::said(&format!("stats {who} {what}"));
    }
}

/// A test run asks `name` in its party for their stats, as the card does (see `e2e`),
/// afresh when `again`.
#[cfg(feature = "e2e")]
pub fn e2e_ask(name: &str, again: bool) -> Result<(), String> {
    let party = crate::along::party().ok_or("not in a party")?;
    let m = std::iter::once(&party.host).chain(&party.members).find(|m| m.name == name).ok_or(format!("{name} isn't in the party"))?.clone();
    with(|a| {
        if again && let Some(e) = a.members.get_mut(&m.id) {
            e.got = None;
        }
        a.open(&m.id, &m.name, Instant::now());
    });
    // (Kept going until it went: the 10 s between asks.)
    crate::pool::spawn(move || {
        while let Some(wait) = poll(&party.me) {
            std::thread::sleep(wait);
        }
        // (And on, so an answer not come in time is said too.)
        std::thread::sleep(WAIT);
        poll(&party.me);
        if with(|a| a.view(&m.id)) == View::Unreached {
            said(&m.id);
        }
    });
    Ok(())
}

// ---- On screen ----

/// The taste match with member `id`'s card (`card`, as it came), worked out off the
/// UI thread from this PC's own listening and kept while the card is the same: `None`
/// while it is being worked out, or when there is too little to tell. (Nothing is
/// asked of anyone for it: see `taste`.)
fn taste_with(id: &str, card: &Card) -> Option<crate::stats_card::Taste> {
    type Made = Vec<(String, Card, Option<Option<crate::stats_card::Taste>>)>;
    static MADE: Mutex<Made> = Mutex::new(Vec::new());
    let mut made = MADE.lock().unwrap();
    if let Some((_, _, got)) = made.iter().find(|(i, c, _)| i == id && c == card) {
        return got.clone().flatten();
    }
    made.retain(|(i, ..)| i != id);
    made.truncate(15);
    made.push((id.to_owned(), card.clone(), None));
    let (id, card) = (id.to_owned(), card.clone());
    crate::pool::spawn(move || {
        let mut plays = if crate::along::demo() { crate::stats::demo() } else { crate::stats::load() };
        // (Named as the Stats page names them, as one's own card is.)
        crate::stats::dress_known(&mut plays);
        let got = taste(&card, &plays, crate::stats::day_of(crate::now_secs()));
        if let Some(entry) = MADE.lock().unwrap().iter_mut().find(|(i, c, _)| *i == id && *c == card) {
            entry.2 = Some(got);
        }
        crate::remote::repaint();
    });
    None
}


/// The card open beside the party's list: whose (their id), where their row was last
/// drawn, the frame it was opened on, the last one the party's list had it (see
/// `show`), and whether it is one's own (known once the list has had it).
#[derive(Clone)]
struct Open {
    id: String,
    row: Option<Rect>,
    since: u64,
    shown: u64,
    own: Option<bool>,
}

/// One's own card beside the party's list as it was last drawn: whose row, over which
/// span, in a window how high; and whether it had more on it than was in sight.
#[derive(Clone, PartialEq, Default)]
struct Drawn {
    id: String,
    span: Span,
    window: f32,
    more: bool,
}

fn drawn_id() -> egui::Id {
    egui::Id::unique("member-stats-own-drawn")
}

/// One's own card, open now: over the window (see `own_ui`), or beside the party's
/// list, with whether it has more on it than is in sight, where that is known: it was
/// last drawn for the same person, over the same span, in a window as high. Not known
/// on a card just opened, or whose span or window just changed.
pub enum OwnCard {
    Over,
    Beside(Option<bool>),
}

/// One's own card as it is open as this frame begins, if it is (see
/// `views::whose_page_keys`). None for a friend's card: nothing on it scrolls.
pub fn own_card_now(ctx: &egui::Context) -> Option<OwnCard> {
    if own_is_open(ctx) {
        return Some(OwnCard::Over);
    }
    let forget = || ctx.data_mut(|d| d.remove_temp::<Drawn>(drawn_id()));
    let Some(open) = open_now(ctx) else {
        forget();
        return None;
    };
    match open.own {
        Some(false) => {
            forget();
            None
        }
        None => Some(OwnCard::Beside(None)),
        Some(true) => {
            let (span, window) = (own_span(ctx), ctx.content_rect().height());
            let drawn = ctx.data(|d| d.get_temp::<Drawn>(drawn_id())).filter(|d| d.id == open.id && d.span == span && d.window == window);
            if drawn.is_none() {
                forget();
            }
            Some(OwnCard::Beside(drawn.map(|d| d.more)))
        }
    }
}

/// The card open, if the party's list is still there to show it: `show` is called each
/// frame the list is drawn, and a card it wasn't called for since the frame before
/// (the party over or left, the side panel closed or on the queue) is closed here,
/// not left open unseen, where it would hold every shortcut (see `is_open`).
fn open_now(ctx: &egui::Context) -> Option<Open> {
    let open = ctx.data(|d| d.get_temp::<Option<Open>>(open_id())).flatten()?;
    if still_shown(&open, ctx.cumulative_frame_nr()) {
        return Some(open);
    }
    ctx.data_mut(|d| d.insert_temp::<Option<Open>>(open_id(), None));
    None
}

/// Whether the card was opened, or had by the party's list, on this frame (`frame`) or
/// the one before.
fn still_shown(open: &Open, frame: u64) -> bool {
    frame <= open.since.max(open.shown) + 1
}

fn open_id() -> egui::Id {
    egui::Id::unique("member-stats-open")
}

/// Whether a party member's listening stats card is currently open.
pub fn is_open(ctx: &egui::Context) -> bool {
    open_now(ctx).is_some()
}

/// Opens `m`'s card beside their row in the party's list.
pub fn open(ctx: &egui::Context, m: &crate::along::Member) {
    with(|a| a.open(&m.id, &m.name, Instant::now()));
    let since = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(open_id(), Some(Open { id: m.id.clone(), row: None, since, shown: since, own: None })));
}

/// The menu entry that opens `m`'s card (`you`: their own).
pub fn menu_item(ui: &mut Ui, m: &crate::along::Member, you: bool) {
    let (words, hint) = if you { ("View my listening stats", "Your stats card, as friends in the party see it") } else { ("View listening stats", "Asks their noobify for their stats card. Nothing is kept anywhere") };
    if ui.button(words).on_hover_text(hint).clicked() {
        open(ui.ctx(), m);
        ui.close();
    }
}

/// Where `id`'s row in the party's list is drawn, for their card (if open) to sit by.
pub fn row_drawn(ctx: &egui::Context, id: &str, row: Rect) {
    ctx.data_mut(|d| {
        if let Some(open) = d.get_temp_mut_or_default::<Option<Open>>(open_id()).as_mut().filter(|o| o.id == id) {
            open.row = Some(row);
        }
    });
}

/// The card open beside the party's list, if one is: to the left of its member's row.
/// Called each frame the list is drawn, after it. Gone with a click elsewhere, Escape,
/// or its member leaving the party. What was clicked on it that leads somewhere (a
/// page, a song to play, an album to open: never `Did::Button`), if anything.
pub fn show(ctx: &egui::Context, party: &crate::along::Party) -> Option<Did> {
    open_at_start(ctx, party);
    let open = open_now(ctx)?;
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| {
        if let Some(o) = d.get_temp_mut_or_default::<Option<Open>>(open_id()).as_mut() {
            o.shown = frame;
        }
    });
    let close = || ctx.data_mut(|d| d.insert_temp::<Option<Open>>(open_id(), None));
    let Some(m) = std::iter::once(&party.host).chain(&party.members).find(|m| m.id == open.id) else {
        close();
        return None;
    };
    // (Whether it is one's own, for whoever gives the page's keys out next frame.)
    ctx.data_mut(|d| {
        if let Some(o) = d.get_temp_mut_or_default::<Option<Open>>(open_id()).as_mut() {
            o.own = Some(m.id == party.me);
        }
    });
    // (Drawn from the next frame, once its row has said where it is.)
    let Some(row) = open.row else {
        ctx.request_repaint();
        return None;
    };
    if let Some(wait) = poll(&party.me) {
        ctx.request_repaint_after(wait);
    }
    let you = m.id == party.me;
    // (One's own card is made here, not asked for: whether or not it is shared.)
    let view = if you { View::Asking } else { with(|a| a.view(&m.id)) };
    let pic = crate::along::face(&m.id);
    let who = Who { name: &m.name, pic: pic.as_ref(), own: you };
    let (title, sub);
    // One's own card: over the span they pick, with its picture to copy or save; shown
    // to them whether or not they share it in parties (see `own`).
    let span = own_span(ctx);
    let mine = you.then(|| own(span));
    let body = match &view {
        _ if mine.is_some() => Body::Card(mine.as_ref().unwrap()),
        View::Card(c) => Body::Card(c),
        View::Asking => Body::Asking,
        View::NotShared => {
            title = format!("{} keeps their stats to themselves", first_name(&m.name));
            Body::Note { icon: "\u{f023}", title: &title, sub: "They don't share them in parties", button: None }
        }
        View::Unreached => {
            sub = format!("No answer from {}'s noobify. It may be an older one", first_name(&m.name));
            Body::Note { icon: "\u{f127}", title: "Couldn't reach them", sub: &sub, button: Some("Try again") }
        }
    };
    const WIDTH: f32 = 330.0;
    // (Its picture's menu open as this frame began: a press or Escape is the menu's
    // first, see below.)
    let menu = crate::stats_card::picture_menu_open(ctx);
    let at = pos2(row.left() - 10.0, row.top() - 6.0);
    let area = egui::Area::new(open_id().with("card")).order(egui::Order::Foreground).pivot(egui::Align2::RIGHT_TOP).fixed_pos(at).constrain(true).show(ctx, |ui| {
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        match &mine {
            Some(card) => own_panel(ui, &who, card),
            None => {
                let taste = match &view {
                    View::Card(card) => taste_with(&m.id, card),
                    _ => None,
                };
                let did = shadowed(ui, |ui| crate::stats_card::show_matched(ui, &who, &body, taste.as_ref()));
                // (For the party's host, at the end of its heading: muting them in the chat.)
                if party.me == party.host.id && crate::party_chat::on() {
                    let is = crate::party_chat::rules().mutes.contains(&m.id);
                    let at = egui::Rect::from_center_size(pos2(ui.min_rect().right() - 26.0, ui.min_rect().top() + 33.0), egui::vec2(28.0, 28.0));
                    let p = crate::theme::pal();
                    ui.painter().rect_filled(at, 8.0, p.bg.to_opaque());
                    if crate::views::party::plate(ui, at, "card-mute", "\u{f086}", 13.0, if is { p.accent } else { p.dim }, if is { "Unmute in chat" } else { "Mute in chat" }).clicked() {
                        crate::party_chat::mute(&m.id, &m.who, !is);
                    }
                }
                did
            }
        }
    });
    // (How one's own was drawn, for whoever gives the page's keys out next frame: see
    // `own_card_now`.)
    let more = crate::stats_card::scrolls_this_frame(ctx).filter(|_| you);
    let window = ctx.content_rect().height();
    ctx.data_mut(|d| match more {
        Some(more) => {
            d.insert_temp(drawn_id(), Drawn { id: m.id.clone(), span, window, more });
        }
        None => {
            d.remove_temp::<Drawn>(drawn_id());
        }
    });
    let mut went = None;
    match area.inner {
        Some(Did::Button) => with(|a| a.again(&m.id)),
        // (Where it leads is the app's to do: a page, a song played, an album opened.)
        Some(did @ (Did::Go(_) | Did::Play(_) | Did::Album(_, _) | Did::Blend(_))) => went = Some(did),
        // (The rest is the card's own: its span, its picture copied or saved.)
        Some(did) => own_did(ctx, did, &m.name, pic.clone(), mine.as_ref()),
        None => {}
    }
    // (Not the click that opened it: on its menu, a frame or two before.) And not
    // while its picture's menu is open, which hangs out past the card: a press on one
    // of its picks out there closed the card under it, the pick with it; a press
    // anywhere else, or Escape, closes the menu, and the next one the card.
    let elsewhere = !menu && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !area.response.rect.contains(p) && !row.contains(p)));
    let esc = !menu && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    if went.is_some() || esc || (elsewhere && ctx.cumulative_frame_nr() > open.since + 1) {
        close();
        // (Closed on purpose: a press of the page's keys still waiting moves nothing.)
        crate::keys::let_go_of_page_keys(ctx);
    }
    went
}

// ---- One's own card ----

/// What one's own card's picture is called (see `poster`).
const PICTURE: &str = "Stats card";

fn span_id() -> egui::Id {
    egui::Id::unique("own-stats-card-span")
}

fn made_id() -> egui::Id {
    egui::Id::unique("own-stats-card-made")
}

/// The shape and colours one's own card's picture is made in, as last picked (the card
/// as it is, in the app's colours, at first).
fn own_made(ctx: &egui::Context) -> crate::poster::Made {
    ctx.data(own_made_in)
}

fn own_made_in(d: &egui::util::IdTypeMap) -> crate::poster::Made {
    d.get_temp::<crate::poster::Made>(made_id()).unwrap_or_default()
}

/// The span one's own card covers, as last picked (the last 30 days at first).
fn own_span(ctx: &egui::Context) -> Span {
    ctx.data(|d| d.get_temp::<Span>(span_id())).unwrap_or_default()
}

/// One's own card over `span`, as their Settings say what they show (`ITEMS`), and
/// whether or not they share it in parties: it goes nowhere but as a picture they copy
/// or save. (Read again every few seconds at most, while it is shown.)
fn own(span: Span) -> Card {
    #[cfg(test)]
    if let Some(card) = TEST_CARD.with(|c| c.borrow().clone()) {
        return card;
    }
    static SEEN: Mutex<Option<(Instant, Span, Card)>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap();
    if let Some((at, s, card)) = seen.as_ref()
        && *s == span
        && at.elapsed() < Duration::from_secs(5)
    {
        return card.clone();
    }
    let card = own_card(&crate::config::load(), span);
    *seen = Some((Instant::now(), span, card.clone()));
    card
}

/// What `add` draws, with the card's shadow under it.
fn shadowed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let shadow = egui::Shadow { offset: [0, 6], blur: 22, spread: 0, color: egui::Color32::from_black_alpha(110) };
    let back = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    let r = add(ui);
    let drawn = egui::Rect::from_min_max(top, egui::pos2(top.x + ui.available_width().max(ui.min_rect().width()), ui.cursor().min.y));
    ui.painter().set(back, shadow.as_shape(drawn, egui::CornerRadius::same(12)));
    r
}

/// One's own card (see `stats_card::show_own`): one card, with its span and its
/// picture's buttons on it, the same beside the party's list as over the Stats page.
/// It says so when the card isn't shared in parties: only they see it.
fn own_panel(ui: &mut Ui, who: &Who, card: &Card) -> Option<Did> {
    let copied = crate::poster::copied_ago(PICTURE).is_some_and(|ago| ago.as_secs_f32() < 2.0);
    if copied {
        ui.ctx().request_repaint_after(Duration::from_millis(400));
    }
    let shared = crate::config::load().party_stats.on;
    own_panel_as(ui, who, card, crate::poster::making(PICTURE), copied, shared)
}

/// `own_panel`, with its picture `making` or just `copied`, the card `shared` in parties or not.
fn own_panel_as(ui: &mut Ui, who: &Who, card: &Card, making: Option<crate::poster::Want>, copied: bool, shared: bool) -> Option<Did> {
    let made = own_made(ui.ctx());
    shadowed(ui, |ui| crate::stats_card::show_own(ui, who, card, &crate::stats_card::Tools { making, copied, shared, made, album: crate::stats_card::album_cover(card) }))
}

#[cfg(test)]
thread_local! {
    /// The card a test has for one's own, in place of what the test profile's log gives.
    static TEST_CARD: std::cell::RefCell<Option<Card>> = const { std::cell::RefCell::new(None) };
}

/// Does what was pressed under one's own card (`card`, as it shows).
fn own_did(ctx: &egui::Context, did: Did, name: &str, pic: Option<std::sync::Arc<Vec<u8>>>, card: Option<&Card>) {
    match did {
        Did::Span(span) => ctx.data_mut(|d| {
            d.insert_temp(span_id(), span);
        }),
        Did::Picture(want) => {
            if let Some(card) = card {
                let made = own_made(ctx);
                let file = match made.format {
                    crate::poster::Format::Card => "My stats card.png".to_owned(),
                    f => format!("My stats card ({}).png", f.label().replace(':', "x")),
                };
                crate::poster::ask_as(PICTURE, &file, want, made.clone(), crate::stats_card::picture_as(name.to_owned(), pic, card.clone(), made.format));
                ctx.request_repaint();
            }
        }
        Did::ShareLink => {
            if let Some(card) = card {
                // (Where its songs were played from is read from the log off the window's
                // thread: nothing of it goes but what the preview shows.)
                let (card, name) = (card.clone(), name.to_owned());
                crate::pool::spawn(move || {
                    let mut plays = if crate::along::demo() { crate::stats::demo() } else { crate::stats::load() };
                    crate::stats::dress_known(&mut plays);
                    let places = crate::web_card::Places::of(&plays);
                    match crate::web_card::stats(&card, None, &places) {
                        Some(plain) => {
                            let named = crate::web_card::stats(&card, Some(&name), &places).filter(|_| !name.trim().is_empty()).map(|v| (name.clone(), v));
                            crate::web_card::offer(crate::web_card::Kind::Stats, plain, named);
                        }
                        // (Said, not a press that does nothing.)
                        None => crate::web_card::nothing_to_share(crate::web_card::Kind::Stats),
                    }
                    crate::remote::repaint();
                });
            }
        }
        Did::Format(format) => ctx.data_mut(|d| {
            let made = crate::poster::Made { format, ..own_made_in(d) };
            d.insert_temp(made_id(), made);
        }),
        Did::Skin(skin) => ctx.data_mut(|d| {
            let made = crate::poster::Made { skin, ..own_made_in(d) };
            d.insert_temp(made_id(), made);
        }),
        _ => {}
    }
}

fn own_open_id() -> egui::Id {
    egui::Id::unique("own-stats-card-open")
}

/// Opens one's own card over the Stats page (see `own_ui`), over `span` where the
/// page's span is one the card has (else the card's last).
pub fn open_own(ctx: &egui::Context, span: Option<Span>) {
    ctx.data_mut(|d| {
        d.insert_temp(own_open_id(), true);
        if let Some(span) = span {
            d.insert_temp(span_id(), span);
        }
    });
}

/// Whether one's own card is open over the window (see `own_ui`): it holds Escape,
/// Back and every shortcut, as any window over the app does (see `App::any_overlay_open`).
pub fn own_is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(own_open_id())).unwrap_or(false)
}

/// One's own card over the window, while it is open: as friends in a party see it
/// (only what Settings say they show), over the span they pick, with its picture to
/// copy or save. What was clicked on it that leads somewhere, as `show` gives it, if
/// anything.
pub fn own_ui(ctx: &egui::Context) -> Option<Did> {
    if !own_is_open(ctx) {
        return None;
    }
    let span = own_span(ctx);
    let card = own(span);
    let name = crate::along::my_name();
    let pic = crate::profile::picture();
    let who = Who { name: &name, pic: pic.as_ref(), own: true };
    // (No frame of its own: the card is framed, as beside the party's list.)
    crate::views::opened_by(ctx, own_open_id().with("modal"));
    // (Its picture's menu open as this frame began: a press outside both closes the
    // menu, and the next one the card, as beside the party's list.)
    let menu = crate::stats_card::picture_menu_open(ctx);
    let modal = egui::Modal::new(own_open_id().with("modal")).frame(egui::Frame::NONE).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
        own_panel(ui, &who, &card)
    });
    // (A window itself: the page's keys are its whenever it is drawn, also with all
    // of it in sight. Left waiting, a press moved the page once the card was closed.)
    crate::keys::card_took_page_keys(ctx);
    let closing = modal.should_close() && !menu;
    let mut went = None;
    match modal.inner {
        Some(did @ (Did::Go(_) | Did::Play(_) | Did::Album(_, _))) => went = Some(did),
        Some(did) => own_did(ctx, did, &name, pic.clone(), Some(&card)),
        None => {}
    }
    if went.is_some() || (closing && crate::poster::making(PICTURE).is_none()) {
        ctx.data_mut(|d| d.insert_temp(own_open_id(), false));
        crate::keys::let_go_of_page_keys(ctx);
    }
    went
}

/// The first word of a name, for a line that says it.
fn first_name(name: &str) -> &str {
    name.split_whitespace().next().unwrap_or(name)
}

/// `--member-stats`: once the demo party is in, the first friend's card is opened.
fn open_at_start(ctx: &egui::Context, party: &crate::along::Party) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !crate::offscreen() || wanted_at_start().is_none() || DONE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(m) = party.members.first() {
        DONE.store(true, std::sync::atomic::Ordering::Relaxed);
        open(ctx, m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blend queue as a party guest: only what the host can take goes, and is counted;
    /// nothing to a host too old to take songs; nothing twice for a double press.
    #[test]
    fn a_blend_queues_what_can_go_and_says_so_once() {
        use crate::api::Track;
        let t = |uri: &str| Track { uri: uri.into(), name: uri.into(), ..Default::default() };
        let can = |t: &Track| !t.uri.starts_with("named:");
        let blend = vec![t("named:0123456789abcdef"), t("youtube:Gs069dndIYk"), t("named:fedcba9876543210"), t("spotify:track:4uLU6hMCjMI75M1A2tKUQC")];
        let now = Instant::now();
        let mut last = None;
        // A guest: their friend's songs known only by name stay; two go, two said.
        let (go, said) = blend_to_queue(blend.clone(), Some(true), &mut last, now, can);
        assert_eq!(go.iter().map(|t| t.uri.as_str()).collect::<Vec<_>>(), ["youtube:Gs069dndIYk", "spotify:track:4uLU6hMCjMI75M1A2tKUQC"]);
        assert_eq!(said, "Blend queue: 2 songs added");
        // Pressed again at once: nothing more.
        let (go, said) = blend_to_queue(blend.clone(), Some(true), &mut last, now + Duration::from_millis(300), can);
        assert!(go.is_empty() && said == "Blend queue: already added", "{said}");
        // A minute on, it is a new press.
        let (go, _) = blend_to_queue(blend.clone(), Some(true), &mut last, now + BLEND_AGAIN + Duration::from_secs(1), can);
        assert_eq!(go.len(), 2);
        // None that can go: said, not a false count.
        let (go, said) = blend_to_queue(vec![t("named:0123456789abcdef")], Some(true), &mut None, now, can);
        assert!(go.is_empty() && said.contains("none of these songs"), "{said}");
        // A host too old to take songs: nothing, and why.
        let (go, said) = blend_to_queue(blend.clone(), Some(false), &mut None, now, can);
        assert!(go.is_empty() && said.contains("can't take songs"), "{said}");
        // Hosting (or not in a party): all of it, its own queue finds them.
        let (go, said) = blend_to_queue(blend.clone(), None, &mut None, now, can);
        assert_eq!((go.len(), said.as_str()), (4, "Blend queue: 4 songs added"));
        let (_, one) = blend_to_queue(vec![t("youtube:Gs069dndIYk")], None, &mut None, now, can);
        assert_eq!(one, "Blend queue: 1 song added");
        // What it says it would queue is what it queues.
        assert_eq!(blend_goes(&blend, Some(true), can), 2);
        assert_eq!(blend_goes(&blend, Some(false), can), 0);
        assert_eq!(blend_goes(&blend, None, can), 4);
    }

    /// The party's own test of what a host can take, as Blend queue uses it: a song a
    /// friend's card names alone (`named:`) can't go; one from the web, or someone's file
    /// as the party knows it, can.
    #[test]
    fn a_guests_blend_goes_by_the_partys_own_test() {
        use crate::api::Track;
        let song = |uri: &str, name: &str| Track { uri: uri.into(), name: name.into(), artists: "Vela".into(), duration_ms: 200_000, ..Default::default() };
        let named = crate::stats_card::song_of(&Pick { name: "Paper Lanterns".into(), by: "The Lamplighters".into(), art: None });
        assert!(crate::resolve::is_named(&named.uri));
        let blend = vec![named, song("youtube:Gs069dndIYk", "Low Tide"), song("private:0123456789abcdef", "A tape")];
        let (go, said) = blend_to_queue(blend.clone(), Some(true), &mut None, Instant::now(), crate::along::can_ask);
        assert_eq!(go.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Low Tide", "A tape"]);
        assert_eq!(said, "Blend queue: 2 songs added");
        assert_eq!(blend_goes(&blend, Some(true), crate::along::can_ask), 2);
        // (The host plays a song named alone: it is looked for by artist and title.)
        match crate::youtube::source_for(&blend[0], true) {
            Some(crate::youtube::Source::Match(query, ..)) => assert_eq!(query, "The Lamplighters - Paper Lanterns"),
            _ => panic!("a song named alone isn't looked for"),
        }
    }

    /// One frame of the app, the party's list drawn in it (`party`) or not.
    fn frame(ctx: &egui::Context, party: Option<&crate::along::Party>) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            if let Some(party) = party {
                show(ui.ctx(), party);
            }
        });
        // (Nothing is drawn of it here: the font's picture it would hand over is let go.)
        out.textures_delta.clear();
    }

    /// A card left open as the party's list went (the party over or left, the side panel
    /// closed or on the queue) is closed: nothing draws it, and it would hold every
    /// shortcut, Back, Forward and Escape (see `App::any_overlay_open`).
    #[test]
    fn a_card_is_closed_once_the_party_s_list_is_no_longer_drawn() {
        let ctx = egui::Context::default();
        let m = crate::along::Member { id: "peer-1".into(), name: "Alex".into(), ..Default::default() };
        let party = crate::along::Party { members: vec![m.clone()], ..Default::default() };
        frame(&ctx, Some(&party));
        open(&ctx, &m);
        assert!(is_open(&ctx));
        // Open for as long as the list is drawn, however long.
        for _ in 0..5 {
            frame(&ctx, Some(&party));
            assert!(is_open(&ctx));
        }
        // The list gone: closed once a frame went by without it.
        frame(&ctx, None);
        assert!(!is_open(&ctx));
        // And not back when the list is: closed, not hidden.
        frame(&ctx, Some(&party));
        frame(&ctx, Some(&party));
        assert!(!is_open(&ctx));
        // (By the frames alone.)
        let o = Open { id: String::new(), row: None, since: 10, shown: 14, own: None };
        assert!(still_shown(&o, 14) && still_shown(&o, 15) && !still_shown(&o, 16));
    }

    /// One's own card, whole, in a window `width` wide and 680 points high (the least
    /// the window is): everything drawn.
    fn own_drawn(width: f32, shared: bool) -> Vec<egui::epaint::ClippedShape> {
        own_drawn_in(width, 680.0, shared, crate::stats_card::probe::full_card(23))
    }

    /// `card` as one's own, in a window `width` wide and `tall` high: everything drawn.
    fn own_drawn_in(width: f32, tall: f32, shared: bool, card: Card) -> Vec<egui::epaint::ClippedShape> {
        crate::stats_card::probe::shapes(egui::vec2(width, tall), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            own_panel_as(ui, &Who { name: "Kay", pic: None, own: true }, &card, None, false, shared);
        })
    }

    /// One's own card is one card: its span picked beside the figures' heading (quietly:
    /// the accent is the picture's button's alone), its picture copied or saved from a
    /// strip at its foot, and under them the word that only they see it. Before, the
    /// span and the picture were a second card under the first, two bright chips over
    /// two pills, and the two together were taller than the window at its least.
    #[test]
    fn ones_own_card_is_one_card_with_its_span_by_its_heading_and_its_picture_at_its_foot() {
        use crate::stats_card::probe;
        let p = crate::theme::pal();
        for width in [330.0, 340.0] {
            for shared in [true, false] {
                let what = format!("{width} wide, shared {shared}");
                let shapes = own_drawn(width, shared);
                let texts = probe::texts(&shapes);
                let at = |words: &str| texts.iter().find(|t| t.text.starts_with(words)).unwrap_or_else(|| panic!("{what}: {words:?} isn't written: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>()));
                // One framed card, whole in the window.
                let frames: Vec<egui::Rect> = probe::leaves(&shapes)
                    .into_iter()
                    .filter_map(|(s, _)| match s {
                        egui::Shape::Rect(r) if r.stroke.color == p.border && r.corner_radius == egui::CornerRadius::same(12) && r.rect.width() >= width - 2.0 => Some(r.rect),
                        _ => None,
                    })
                    .collect();
                assert_eq!(frames.len(), 1, "{what}: one card, not {frames:?}");
                let frame = frames[0];
                assert!(frame.top() >= 0.0 && frame.bottom() <= 680.0, "{what}: the card {frame:?} doesn't fit a window 680 high");
                // The span: beside the heading, at the card's right.
                // (Each of the four, in order: this week, 30 days, this year, all time.)
                let heading = at(Span::Month.label());
                let cells: Vec<&probe::Text> = ["Week", "30d", "Year", "All"].iter().map(|w| texts.iter().find(|t| t.text == *w).unwrap_or_else(|| panic!("{what}: no {w:?} on the switch"))).collect();
                for pick in &cells {
                    assert!((pick.rect.center().y - heading.rect.center().y).abs() <= 3.0, "{what}: {:?} isn't on the heading's line {:?}", pick.rect, heading.rect);
                    assert!(pick.whole, "{what}: {:?} is cut", pick.text);
                }
                assert!(cells.windows(2).all(|w| w[0].rect.right() < w[1].rect.left()) && heading.rect.right() < cells[0].rect.left(), "{what}");
                let ever = cells[3];
                assert!((frame.right() - 14.0 - ever.rect.right()).abs() <= 14.0, "{what}: the span {:?} isn't at the card's right {frame:?}", ever.rect);
                // The accent is one button's: the picture's copy.
                let (copy, save) = (at("Copy PNG"), at("Save PNG"));
                let lit: Vec<egui::Rect> = probe::leaves(&shapes)
                    .into_iter()
                    .filter_map(|(s, _)| match s {
                        egui::Shape::Rect(r) if r.fill == p.accent => Some(r.rect),
                        _ => None,
                    })
                    .collect();
                assert!(lit.len() == 1 && lit[0].contains(copy.rect.center()), "{what}: in the accent: {lit:?}");
                // The picture's buttons: on one line in the card, under a hairline across it.
                assert!((copy.rect.center().y - save.rect.center().y).abs() <= 0.5 && copy.rect.right() < save.rect.left(), "{what}");
                assert!(frame.contains_rect(copy.rect) && frame.contains_rect(save.rect) && copy.whole && save.whole, "{what}: {:?} {:?} in {frame:?}", copy.rect, save.rect);
                let ruled = probe::leaves(&shapes).into_iter().any(|(s, _)| match s {
                    egui::Shape::LineSegment { points, stroke } => stroke.color == p.border && points[0].y == points[1].y && (points[1].x - points[0].x).abs() >= width - 4.0 && points[0].y < copy.rect.top() && points[0].y > copy.rect.top() - 24.0,
                    _ => false,
                });
                assert!(ruled, "{what}: no hairline over the picture's buttons");
                // The word that only they see it: under the buttons, in the card, whole.
                let note = texts.iter().find(|t| t.text.starts_with("Only you see it"));
                assert_eq!(note.is_some(), !shared, "{what}");
                if let Some(note) = note {
                    assert!(note.rect.top() >= copy.rect.bottom() && note.rect.bottom() <= frame.bottom() - 6.0 && note.whole, "{what}: {note:?} in {frame:?}");
                    assert_eq!(note.text, "Only you see it: you don't share your stats in parties (Settings).");
                }
                // Nothing outside the card, nothing written over anything.
                for t in &texts {
                    assert!(frame.expand(0.5).contains_rect(t.rect), "{what}: {:?} at {:?} is outside the card {frame:?}", t.text, t.rect);
                }
                let over = probe::overlaps(&texts);
                assert!(over.is_empty(), "{what}: {over:#?}");
            }
        }
        // All of it is there, nothing cut or scrolled out of sight: in a window with the
        // room for all a card can hold; and in the least window, 680 high, for a card
        // with every top (all but a playlist shown off, which takes a window 60 higher).
        let all = ["Top artists", "Top songs", "First song", "Third song", "Top album", "An album", "Copy PNG", "Only you see it"];
        for (tall, card, more) in [(800.0, probe::full_card(23), &["Showcased playlist", "Late nights"][..]), (680.0, Card { list: None, ..probe::full_card(23) }, &[][..])] {
            for width in [330.0, 340.0] {
                let texts = probe::texts(&own_drawn_in(width, tall, false, card.clone()));
                for words in all.iter().chain(more) {
                    let found = texts.iter().find(|t| t.text.starts_with(words)).unwrap_or_else(|| panic!("{width} x {tall}: {words:?} isn't written"));
                    assert!(found.whole && found.rect.bottom() <= tall, "{width} x {tall}: {found:?}");
                }
                assert!(texts.iter().all(|t| t.whole), "{width} x {tall}: {:?}", texts.iter().filter(|t| !t.whole).collect::<Vec<_>>());
            }
        }
        // (A friend's card has no span to pick and no picture to copy.)
        let card = probe::full_card(23);
        let shapes = probe::shapes(egui::vec2(330.0, 2000.0), |ui| {
            ui.set_width(330.0);
            crate::stats_card::show(ui, &Who { name: "Alex", pic: None, own: false }, &Body::Card(&card));
        });
        let texts = probe::texts(&shapes);
        assert!(!texts.iter().any(|t| ["30d", "All-Time", "Copy PNG", "Save PNG"].contains(&t.text.as_str()) || t.text.starts_with("Only you see it")), "{:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
    }

    /// The fades drawn over one's own card where it scrolls (see `stats_card::fade`):
    /// where each is, from the card's own colour to nothing.
    fn fades(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Rect> {
        let bg = crate::theme::pal().bg.to_opaque();
        crate::stats_card::probe::leaves(shapes)
            .into_iter()
            .filter_map(|(s, _)| match s {
                egui::Shape::Mesh(m) if m.vertices.len() == 4 && m.vertices.iter().any(|v| v.color == bg) && m.vertices.iter().any(|v| v.color == egui::Color32::TRANSPARENT) && m.vertices.iter().all(|v| v.color == bg || v.color == egui::Color32::TRANSPARENT) => Some(m.calc_bounds()),
                _ => None,
            })
            .collect()
    }

    /// In a window too low for all of one's own card (the least, 680 high, and a card
    /// with all it can hold), what is over its foot scrolls and fades into the card at
    /// the edge it goes on past, so no heading is cut through; and its foot is whole
    /// in the window. In a window 720 high all of it is there: nothing scrolls, and
    /// nothing fades.
    #[test]
    fn ones_own_card_scrolls_and_fades_over_its_foot_in_a_low_window_and_not_in_one_720_high() {
        use crate::stats_card::probe;
        for width in [330.0, 340.0] {
            let shapes = own_drawn_in(width, 680.0, false, probe::full_card(23));
            let texts = probe::texts(&shapes);
            let at = |words: &str| texts.iter().find(|t| t.text.starts_with(words)).unwrap_or_else(|| panic!("{width}: {words:?} isn't written"));
            // Its foot: whole, in the window.
            for words in ["Copy PNG", "Save PNG", "Only you see it"] {
                assert!(at(words).whole && at(words).rect.bottom() <= 680.0, "{width}: {:?}", at(words));
            }
            // It scrolls: the last of it isn't all in sight.
            assert!(!texts.iter().any(|t| t.text == "Late nights" && t.whole), "{width}: all of the card is in sight in a window 680 high");
            // And fades at the edge it goes on past, just over the foot's hairline;
            // not at its top, where it starts.
            let drawn = fades(&shapes);
            assert_eq!(drawn.len(), 1, "{width}: {drawn:?}");
            let fade = drawn[0];
            assert!(fade.height() >= 16.0 && fade.width() >= width - 4.0, "{width}: {fade:?}");
            assert!(fade.bottom() < at("Copy PNG").rect.top() && fade.bottom() > at("Copy PNG").rect.top() - 40.0 && fade.top() > at("Top songs").rect.bottom(), "{width}: {fade:?}");

            // 720 high, and shared in parties: all of it, nothing scrolled or faded.
            let shapes = own_drawn_in(width, 720.0, true, probe::full_card(23));
            let texts = probe::texts(&shapes);
            for words in ["Top artists", "Top songs", "Top album", "Showcased playlist", "Late nights", "Copy PNG", "Save PNG"] {
                let found = texts.iter().find(|t| t.text.starts_with(words)).unwrap_or_else(|| panic!("{width} x 720: {words:?} isn't written"));
                assert!(found.whole && found.rect.bottom() <= 720.0, "{width} x 720: {found:?}");
            }
            assert!(texts.iter().all(|t| t.whole) && fades(&shapes).is_empty(), "{width} x 720: {:?} {:?}", texts.iter().filter(|t| !t.whole).collect::<Vec<_>>(), fades(&shapes));
        }
        // (A friend's card, and the card as a picture, never fade: they don't scroll.)
        let card = probe::full_card(23);
        let shapes = probe::shapes(egui::vec2(330.0, 400.0), |ui| {
            ui.set_width(330.0);
            crate::stats_card::show(ui, &Who { name: "Alex", pic: None, own: false }, &Body::Card(&card));
        });
        assert!(fades(&shapes).is_empty());
    }

    fn play(at: u64, name: &str, artist: &str, art: Option<&str>) -> Play {
        Play { at, ms: 200_000, uri: format!("youtube:{name}"), name: name.into(), artist: artist.into(), album: format!("{artist} LP"), art: art.map(str::to_owned), dur: 200_000, from: String::new(), credit: String::new() }
    }

    /// Five artists, each with a song played as often as their place says, just now.
    fn plays(now: u64) -> Vec<Play> {
        let mut all = Vec::new();
        for (i, artist) in ["Ana", "Bo", "Cy", "Dee", "Eve"].iter().enumerate() {
            for k in 0..(10 - i) {
                let art = if i == 1 { "C:\\Users\\me\\Music\\cover.jpg".to_owned() } else { format!("https://i.scdn.co/image/{artist}") };
                all.push(play(now - 600 - k as u64 * 60, &format!("{artist} song"), artist, Some(&art)));
            }
        }
        all.sort_by_key(|p| p.at);
        all
    }

    #[test]
    fn a_card_has_three_of_each_top_and_only_what_is_shown() {
        // Midday today, local time: the plays (the hour before) all fall on today
        // whenever the test runs, just after midnight too.
        let today = crate::stats::day_of(crate::now_secs());
        let now = (today * 86_400 - crate::stats::offset() + 43_200) as u64;
        let list = Showcase { id: "own:1".into(), name: "Late night".into(), art: Some("file:///C:/covers/late.jpg".into()) };
        let card = summary(&plays(now), today, |_| true, Some(&list), Span::Month);
        assert_eq!(card.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["Ana", "Bo", "Cy"]);
        assert_eq!(card.songs.len(), 3);
        assert_eq!(card.songs[0].by, "Ana");
        assert_eq!(card.album.as_ref().map(|a| a.name.as_str()), Some("Ana LP"));
        assert_eq!((card.plays, card.streak), (Some(40), Some(1)));
        assert!(card.since.is_some() && card.hours.is_some());
        // Covers only by their web address: none of a file on this PC.
        assert_eq!(card.artists[0].art.as_deref(), Some("https://i.scdn.co/image/Ana"));
        assert_eq!(card.artists[1].art, None);
        assert_eq!(card.list, Some(Pick { name: "Late night".into(), by: String::new(), art: None }));

        let hidden = ["top_artist", "hours_month", "listening_since"];
        let card = summary(&plays(now), today, |item| !hidden.contains(&item), None, Span::Month);
        assert!(card.artists.is_empty() && card.hours.is_none() && card.since.is_none() && card.list.is_none());
        assert!(!card.songs.is_empty() && card.plays.is_some() && card.streak.is_some() && card.album.is_some());
        assert!(summary(&plays(now), today, |_| false, None, Span::Month).is_empty());
        // (The top playlist is the Discord widget's alone: the card shows the one showcased.)
        assert!(summary(&plays(now), today, |item| item == "top_playlist", None, Span::Month).is_empty());
    }

    #[test]
    fn this_month_is_the_last_30_days_and_all_time_is_all_and_neither_shows_more_than_settings_say() {
        let today = crate::stats::day_of(crate::now_secs());
        let now = (today * 86_400 - crate::stats::offset() + 43_200) as u64;
        // Lately: the five of `plays` (40 plays). Long ago (100 days back), 60 of Zed,
        // who tops all time but not the month; 31 days back, a play just out of it.
        let mut all = plays(now);
        for k in 0..60 {
            all.push(play(now - 100 * 86_400 + k * 60, "Zed song", "Zed", Some("https://i.scdn.co/image/Zed")));
        }
        all.push(play(now - 31 * 86_400, "Ana song", "Ana", None));
        all.sort_by_key(|p| p.at);
        let month = summary(&all, today, |_| true, None, Span::Month);
        let ever = summary(&all, today, |_| true, None, Span::AllTime);
        assert_eq!((month.span, ever.span), (Span::Month, Span::AllTime));
        assert_eq!(month.plays, Some(40));
        assert_eq!(ever.plays, Some(101));
        assert_eq!(month.hours, Some((40.0f64 * 200_000.0 / 360_000.0).floor() / 10.0));
        assert_eq!(ever.hours, Some((101.0f64 * 200_000.0 / 360_000.0).floor() / 10.0));
        assert_eq!(month.artists[0].name, "Ana");
        assert_eq!(ever.artists[0].name, "Zed");
        assert_eq!(ever.album.as_ref().map(|a| a.name.as_str()), Some("Zed LP"));
        assert_eq!(month.album.as_ref().map(|a| a.name.as_str()), Some("Ana LP"));
        // The streak and the first listen are the same in either.
        assert_eq!((month.streak, month.since), (ever.streak, ever.since));
        // What Settings hide stays hidden all time too.
        let hidden = ["top_artist", "hours_month", "songs_month", "top_album"];
        let ever = summary(&all, today, |item| !hidden.contains(&item), None, Span::AllTime);
        assert!(ever.artists.is_empty() && ever.hours.is_none() && ever.plays.is_none() && ever.album.is_none());
        assert!(!ever.songs.is_empty());
        // And nothing of the span goes to a friend: what is sent is the month's.
        assert!(fit(ever)["card"].get("span").is_none());
    }

    /// This week is Monday on, this year January on; and what one's own card tells
    /// besides (its rhythm, where it was played from, its sound) never goes to a friend.
    #[test]
    fn a_card_covers_this_week_and_this_year_and_its_rich_parts_stay_with_its_owner() {
        let utc = crate::stats::Lookups { offset_at: &|_| 0, kinds: &|_| Some([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]), styles: &|_| Vec::new() };
        // Thursday 10 December 2026: Monday was the 7th.
        let today = crate::stats::from_civil(2026, 12, 10);
        let at = |day: i64, h: u64| (day * 86_400) as u64 + h * 3600;
        let mut all = Vec::new();
        // 30 plays this week (Monday to today), 10 last Sunday, 5 last December.
        for k in 0..30 {
            all.push(play(at(today - (k % 4), 1 + (k % 3) as u64), &format!("Week {k}"), "Ana", Some("https://i.scdn.co/image/Ana")));
        }
        for k in 0..10 {
            all.push(play(at(today - 4, 12) + k * 60, "Sunday", "Bo", None));
        }
        for k in 0..5 {
            all.push(play(at(today - 360, 12) + k * 60, "Last year", "Cy", None));
        }
        all.sort_by_key(|p| p.at);
        let card = |span| summary_with(&all, today, |_| true, None, span, &utc);
        assert_eq!(card(Span::Week).plays, Some(30));
        assert_eq!(card(Span::Month).plays, Some(40));
        assert_eq!(card(Span::Year).plays, Some(40));
        assert_eq!(card(Span::AllTime).plays, Some(45));
        assert_eq!(card(Span::Year).title(), "2026 in music");
        let week = card(Span::Week);
        assert_eq!(week.rich.rhythm.map(|r| r.who), Some(crate::stats_card::Personality::NightOwl));
        assert_eq!(week.rich.dna, [("Electronic", 100)]);
        let sent = fit(week.clone()).to_string();
        for never in ["rhythm", "sources", "Night", "Electronic", "rich", "today", "dna"] {
            assert!(!sent.contains(never), "{never} went to a friend: {sent}");
        }
    }

    /// A listener's listens: `n` of each (artist, song) given, over the last days.
    fn mine(of: &[(&str, &str, usize)], today: i64) -> Vec<Play> {
        let mut out = Vec::new();
        for (artist, song, n) in of {
            for k in 0..*n {
                let at = ((today - (k % 20) as i64) * 86_400 + 43_200) as u64 + k as u64;
                out.push(Play { uri: format!("youtube:{}{k}", song.len()), ..play(at, song, artist, None) });
            }
        }
        out.sort_by_key(|p| p.at);
        out
    }

    /// A taste match as the tests read it: its share, its artists, and its blend's songs
    /// (title, artists, where each plays from).
    fn said(t: Option<crate::stats_card::Taste>) -> Option<(u8, Vec<String>, Vec<(String, String, String)>)> {
        t.map(|t| (t.pct, t.artists, t.blend.into_iter().map(|s| (s.name, s.artists, s.uri)).collect()))
    }

    fn their_card() -> Card {
        let p = |name: &str, by: &str| Pick { name: name.into(), by: by.into(), art: None };
        Card { artists: vec![p("Ana", ""), p("Bo", ""), p("Cy", "")], songs: vec![p("Ana song", "Ana"), p("Zed song", "Zed"), p("Bo song", "Bo")], album: Some(p("Ana LP", "Ana")), ..Default::default() }
    }

    /// A friend's card as anyone may send one: names of nothing but symbols, names
    /// with nothing in them, and the same artist three times. None of it matches what
    /// this listener plays by its emptiness, nor counts twice, nor is named twice.
    #[test]
    fn a_hostile_card_matches_nothing_by_an_empty_name_nor_counts_one_twice() {
        let today = crate::stats::day_of(crate::now_secs());
        let p = |name: &str, by: &str| Pick { name: name.into(), by: by.into(), art: None };
        // (This listener's own files, some untagged: artists and titles of symbols.)
        let here = mine(&[("(unknown)", "(track 01)", 8), ("!!!", "???", 4), ("Ana", "Ana song", 6)], today);
        let symbols = Card { artists: vec![p("!!!", ""), p("", ""), p("???", "")], songs: vec![p("(voice memo)", "!!!"), p("", "")], album: Some(p("[]", "()")), ..Default::default() };
        match taste(&symbols, &here, today) {
            None => {}
            Some(t) => {
                assert_eq!(t.pct, 0, "matched by nothing: {:?}", t.artists);
                assert!(t.artists.is_empty(), "{:?}", t.artists);
            }
        }
        let thrice = Card { artists: vec![p("Ana", ""), p("Ana", ""), p("ana", "")], songs: vec![p("Ana song", "Ana"), p("Ana song", "Ana")], ..Default::default() };
        let t = taste(&thrice, &here, today).expect("one artist and one song: enough");
        assert_eq!(t.artists, ["Ana"]);
        assert_eq!(t.blend.iter().filter(|s| s.name == "Ana song").count(), 1);
        // (An empty name is never a song played here: none of the blend's is one.)
        assert!(t.blend.iter().all(|s| !crate::lyrics::norm(&s.name).is_empty()), "{:?}", t.blend.iter().map(|s| &s.name).collect::<Vec<_>>());
    }

    #[test]
    fn a_taste_match_is_the_share_of_their_tops_played_here_the_same_whatever_the_order() {
        let today = crate::stats::day_of(crate::now_secs());
        // All of it played here: 100%. None of it: 0%, and still a blend of both.
        let all = mine(&[("Ana", "Ana song", 12), ("Bo", "Bo song", 6), ("Cy", "Cy song", 4), ("Zed", "Zed song", 3)], today);
        assert_eq!(taste(&their_card(), &all, today).map(|t| t.pct), Some(100));
        let none = mine(&[("Xu", "Xu song", 30)], today);
        let t = taste(&their_card(), &none, today).expect("enough to tell");
        assert_eq!((t.pct, t.artists.len()), (0, 0));
        assert!(t.blend.iter().any(|s| s.name == "Ana song") && t.blend.iter().any(|s| s.name == "Xu song"), "{:?}", t.blend.iter().map(|s| &s.name).collect::<Vec<_>>());
        // Ana alone, and her song, and her album: her weights of all there are.
        let some = mine(&[("Ana", "Ana song", 12), ("Xu", "Xu song", 10)], today);
        let t = taste(&their_card(), &some, today).unwrap();
        // Of 3+2+1 (artists) + 3+2+1 (songs) + 2 (album) = 14: Ana 3, her song 3 and
        // her album 2 (played here: the plays' album is "Ana LP"); Bo, Cy and Zed are
        // played nowhere here. 8 of 14.
        assert_eq!(t.pct, 57);
        assert_eq!(t.artists, ["Ana"]);
        // The blend: theirs and this listener's, one and one, none twice; a song of
        // theirs played here goes as it plays here (its own link, not its name).
        assert_eq!(t.blend.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Ana song", "Xu song", "Zed song", "Bo song"]);
        assert!(t.blend[0].uri.starts_with("youtube:") && crate::resolve::is_named(&t.blend[2].uri), "{:?}", t.blend.iter().map(|s| &s.uri).collect::<Vec<_>>());
        let mut seen = std::collections::HashSet::new();
        assert!(t.blend.iter().all(|s| seen.insert((s.name.to_lowercase(), s.artists.to_lowercase()))), "{:?}", t.blend.iter().map(|s| &s.name).collect::<Vec<_>>());
        assert!(t.blend.len() <= BLEND_MOST);
        // The same whatever the order the listens are in.
        let mut shuffled = some.clone();
        shuffled.reverse();
        shuffled.rotate_left(7);
        assert_eq!(said(taste(&their_card(), &shuffled, today)), said(Some(t)));
    }

    #[test]
    fn no_taste_match_is_told_of_too_little() {
        let today = crate::stats::day_of(crate::now_secs());
        let lots = mine(&[("Ana", "Ana song", 30)], today);
        // Too few listens here.
        assert!(taste(&their_card(), &lots[..TASTE_PLAYS - 1], today).is_none());
        // A card with one top, or none (they show nothing).
        let one = Card { artists: vec![Pick { name: "Ana".into(), ..Default::default() }], ..Default::default() };
        assert!(taste(&one, &lots, today).is_none());
        assert!(taste(&Card { hours: Some(3.0), ..Default::default() }, &lots, today).is_none());
    }

    /// A taste match costs nothing on the wire: the card already came, and working it
    /// out asks nobody anything. Its code reaches nothing that sends, and a card looked
    /// at again and again (its match worked out each time) is asked for once.
    #[test]
    fn a_taste_match_sends_nothing_more() {
        let src = include_str!("member_stats.rs");
        let from = src.find("// ---- Taste match ----").unwrap();
        let to = from + src[from..].find("/// What a member said to this noobify.").unwrap();
        let code = &src[from..to];
        for sends in ["along::", "pass(", "http", "ureq", "spawn", "relay", "send("] {
            assert!(!code.contains(sends), "the taste match reaches {sends}");
        }
        let today = crate::stats::day_of(crate::now_secs());
        let here = mine(&[("Ana", "Ana song", 12), ("Xu", "Xu song", 10)], today);
        let t0 = Instant::now();
        let mut asks = Asks::default();
        let mut sent = 0;
        asks.open("ana", "Ana", t0);
        asks.poll(t0, |_| {
            sent += 1;
            true
        });
        assert!(asks.answer("ana", Got::Card(their_card()), t0 + Duration::from_secs(1)));
        for s in 2..100 {
            let at = t0 + Duration::from_secs(s);
            asks.open("ana", "Ana", at);
            if let View::Card(card) = asks.view("ana") {
                assert!(taste(&card, &here, today).is_some());
            }
            asks.poll(at, |_| {
                sent += 1;
                true
            });
        }
        assert_eq!(sent, 1, "asked more than once");
    }

    #[test]
    fn an_answer_fits_well_within_one_message() {
        let long = |c: char| c.to_string().repeat(80);
        let art = format!("https://i.scdn.co/image/{}", "a".repeat(270));
        let p = || Pick { name: long('n'), by: long('b'), art: Some(art.clone()) };
        let card = Card { artists: vec![p(), p(), p()], songs: vec![p(), p(), p()], album: Some(p()), list: Some(p()), hours: Some(12.5), plays: Some(300), streak: Some(4), since: Some(19_800), span: Span::Month, ..Default::default() };
        let v = fit(card.clone());
        assert!(v.to_string().len() <= MOST_BYTES);
        let back: Card = serde_json::from_value(v["card"].clone()).unwrap();
        // The covers go first, the top artist's last; the figures stay.
        assert!(back.artists[0].art.is_some() && back.list.as_ref().unwrap().art.is_none());
        assert_eq!((back.hours, back.plays, back.streak, back.since), (card.hours, card.plays, card.streak, card.since));
        // Names five times as long: said shorter.
        let huge = |c: char| c.to_string().repeat(400);
        let q = || Pick { name: huge('n'), by: huge('b'), art: None };
        let v = fit(Card { artists: vec![q(), q(), q()], songs: vec![q(), q(), q()], album: Some(q()), list: Some(q()), ..Default::default() });
        assert!(v.to_string().len() <= MOST_BYTES);
        // A small card goes as it is.
        assert_eq!(fit(Card { hours: Some(1.0), ..Default::default() }), json!({"do": ANSWER, "card": {"hours": 1.0}}));
    }

    #[test]
    fn what_a_member_says_is_read_as_no_more_than_it_may_be() {
        assert_eq!(parse(&json!({"do": "stats?"})), Some(Heard::Ask));
        assert_eq!(parse(&json!({"do": "stats", "shared": false})), Some(Heard::Answer(None)));
        assert_eq!(parse(&json!({"do": "reaction", "emoji": "x"})), None);
        assert_eq!(parse(&json!({"no": "do"})), None);
        assert_eq!(parse(&json!({"do": "stats", "card": "not a card"})), None);
        let a = |name: &str, art: &str| json!({"name": name, "art": art});
        let v = json!({"do": "stats", "card": {
            "artists": [a("One\u{202e}", "https://i.scdn.co/1"), a("Two", "http://example.com/x.jpg"), a("", "https://i.scdn.co/3"), a("Three", "\\\\server\\share\\x.jpg"), a("Four", "https://i.scdn.co/4")],
            "hours": 1e9, "streak": 7, "since": 3, "list": {"name": "Mine", "art": "https://lh3.googleusercontent.com/x"},
            "unknown": true
        }});
        let Some(Heard::Answer(Some(card))) = parse(&v) else { panic!("a card") };
        assert_eq!(card.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three"]);
        assert_eq!(card.artists.iter().map(|a| a.art.is_some()).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!((card.hours, card.streak, card.since), (Some(744.0), Some(7), None));
        assert_eq!(card.list.unwrap().art.as_deref(), Some("https://lh3.googleusercontent.com/x"));
    }

    #[test]
    fn asks_are_one_at_a_time_to_each_one_in_ten_seconds_to_each_and_one_in_two_in_all() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut asks = Asks::default();
        let mut sent: Vec<String> = Vec::new();
        let send = |sent: &mut Vec<String>, id: &str| {
            sent.push(id.to_owned());
            true
        };
        asks.open("ana", "Ana", at(0));
        asks.open("bo", "Bo", at(0));
        // Ana's goes; Bo's waits its turn, 2 s on (not 10: a second friend's card
        // looked at straight after the first isn't held up for long).
        assert_eq!(asks.poll(at(0), |id| send(&mut sent, id)), Some(EVERY));
        assert_eq!(sent, ["ana"]);
        assert_eq!(asks.view("ana"), View::Asking);
        // Opened again while asked: no second ask to her.
        asks.open("ana", "Ana", at(1));
        assert_eq!(asks.poll(at(1), |id| send(&mut sent, id)), Some(Duration::from_secs(1)));
        assert_eq!(sent, ["ana"]);
        assert_eq!(asks.poll(at(2), |id| send(&mut sent, id)), None);
        assert_eq!(sent, ["ana", "bo"]);
        assert!(asks.answer("ana", Got::Card(Card { streak: Some(3), ..Default::default() }), at(3)));
        assert!(matches!(asks.view("ana"), View::Card(_)));
        // Bo's noobify never answers: not reached, 8 s on.
        asks.poll(at(9), |_| unreachable!());
        assert_eq!(asks.view("bo"), View::Asking);
        asks.poll(at(10), |_| unreachable!());
        assert_eq!(asks.view("bo"), View::Unreached);
        // Try again: not within 10 s of the last ask to him, whoever else was asked.
        asks.again("bo");
        assert_eq!(asks.view("bo"), View::Asking);
        assert_eq!(asks.poll(at(10), |_| unreachable!()), Some(Duration::from_secs(2)));
        asks.poll(at(12), |id| send(&mut sent, id));
        assert_eq!(sent.last().map(String::as_str), Some("bo"));
        // An answer is good for two minutes: opened again sooner, nothing is asked.
        asks.open("ana", "Ana", at(60));
        assert_eq!(asks.poll(at(60), |_| unreachable!()), None);
        asks.open("ana", "Ana", at(130));
        asks.poll(at(130), |id| send(&mut sent, id));
        assert_eq!(sent, ["ana", "bo", "bo", "ana"]);
        // (Still shown while asked for anew.)
        assert!(matches!(asks.view("ana"), View::Card(_)));
        // An ask that can't go (not in the room just now) is not reached at once.
        asks.open("cy", "Cy", at(150));
        asks.poll(at(150), |_| false);
        assert_eq!(asks.view("cy"), View::Unreached);
        // Another in their place (a new host) is asked anew; and nobody's stats are
        // taken who wasn't asked.
        asks.open("cy", "Dee", at(151));
        assert_eq!(asks.view("cy"), View::Asking);
        assert!(!asks.answer("eve", Got::NotShared, at(152)));
        // (In all, never more often than 2 s; to one member, never more often than 10.)
        assert_eq!((EVERY, EACH_EVERY), (Duration::from_secs(2), Duration::from_secs(10)));
    }

    #[test]
    fn a_member_is_answered_at_most_every_few_seconds() {
        let t0 = Instant::now();
        let mut asks = Asks::default();
        assert!(asks.may_answer("ana", t0));
        assert!(!asks.may_answer("ana", t0 + Duration::from_secs(1)));
        assert!(asks.may_answer("bo", t0 + Duration::from_secs(1)));
        assert!(asks.may_answer("ana", t0 + ANSWERS_EVERY));
    }
}


/// One's own card driven as a person would: the pointer, its buttons, the wheel.
#[cfg(test)]
mod driven_tests {
    use super::*;
    use crate::stats_card::probe;
    use egui::epaint::ClippedShape;

    /// A window in which frames are drawn one after another, half a second apart by its
    /// own clock (nothing waits: every fade and slide has ended by the next frame).
    struct Stage {
        ctx: egui::Context,
        size: egui::Vec2,
        frames: u32,
    }

    impl Stage {
        fn new(size: egui::Vec2) -> Self {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx);
            crate::theme::style(&ctx, crate::theme::pal());
            Stage { ctx, size, frames: 0 }
        }

        fn frame(&mut self, events: Vec<egui::Event>, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, self.size)), time: Some(self.frames as f64 * 0.5), events, ..Default::default() };
            self.frames += 1;
            // (As the app's frame goes: the windows, then a card's picture carried along.)
            let mut out = self.ctx.run_ui(input, |ui| {
                add(ui);
                crate::poster::run_small(ui.ctx());
            });
            out.textures_delta.clear();
            out.shapes
        }

        /// The pointer moved to `at` and left there for two frames.
        fn point(&mut self, at: egui::Pos2, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            self.frame(vec![egui::Event::PointerMoved(at)], add);
            self.frame(vec![], add)
        }

        fn button(&mut self, at: egui::Pos2, pressed: bool, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            self.frame(vec![egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }], add)
        }

        /// A click at `at`, and two frames after it.
        fn click(&mut self, at: egui::Pos2, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            self.point(at, add);
            self.button(at, true, add);
            self.button(at, false, add);
            self.frame(vec![], add);
            self.frame(vec![], add)
        }

        /// A key pressed and let go, and two frames after it.
        fn key(&mut self, key: egui::Key, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            for pressed in [true, false] {
                self.frame(vec![egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Default::default() }], add);
            }
            self.frame(vec![], add);
            self.frame(vec![], add)
        }

        /// A click on the pick `words` in the picture's menu, well to the right of its
        /// words: where the menu hangs out past the card.
        fn pick(&mut self, words: &str, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            let shapes = self.frame(vec![], add);
            let at = where_is(&shapes, words).unwrap_or_else(|| panic!("no {words:?} in the menu: {:?}", probe::texts(&shapes).iter().map(|t| t.text.clone()).collect::<Vec<_>>()));
            self.click(egui::pos2(at.left() + 120.0, at.center().y), add)
        }

        fn wheel(&mut self, at: egui::Pos2, down: f32, add: &mut dyn FnMut(&mut Ui)) -> Vec<ClippedShape> {
            let turn = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -down), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() };
            self.frame(vec![egui::Event::PointerMoved(at), turn], add);
            self.frame(vec![], add);
            self.frame(vec![], add)
        }
    }

    fn where_is(shapes: &[ClippedShape], words: &str) -> Option<Rect> {
        probe::texts(shapes).into_iter().find(|t| t.text == words).map(|t| t.rect)
    }

    /// One's own card, 330 wide, with all it can hold, as its panel draws it.
    fn panel(card: &Card) -> impl FnMut(&mut Ui) + '_ {
        move |ui: &mut Ui| {
            // (Nothing but the card here: the page's keys are its.)
            crate::keys::give_page_keys(ui.ctx(), crate::keys::PageKeys::Card);
            ui.set_width(330.0);
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
            own_panel_as(ui, &Who { name: "Kay", pic: None, own: true }, card, None, false, true);
        }
    }

    /// The fades over one's own card where it scrolls on (see `stats_card::fade`).
    fn fades(shapes: &[ClippedShape]) -> Vec<Rect> {
        let bg = crate::theme::pal().bg.to_opaque();
        probe::leaves(shapes)
            .into_iter()
            .filter_map(|(s, _)| match s {
                egui::Shape::Mesh(m) if m.vertices.len() == 4 && m.vertices.iter().all(|v| v.color == bg || v.color == egui::Color32::TRANSPARENT) && m.vertices.iter().any(|v| v.color == bg) => Some(m.calc_bounds()),
                _ => None,
            })
            .collect()
    }

    /// In the least window (540 high), one's own card has no scrollbar: not at rest, not
    /// with the pointer over it or on its right edge, not with the button held there
    /// and moved. It had none of the room a list keeps for its bar, so egui drew the
    /// bar over the card's last column: 3 points wide at rest, and 10 wide in the
    /// words' own colour (white, on a dark theme) once pointed at, over the span's
    /// "All", the third figure and every row's end. Nothing on it is cut at its right,
    /// and the wheel still brings its last row in, whole.
    #[test]
    fn ones_own_card_has_no_scrollbar_over_it_and_the_wheel_reaches_its_end() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let card = probe::rich_card(23);
        let mut stage = Stage::new(egui::vec2(330.0, 540.0));
        let mut add = panel(&card);
        for _ in 0..3 {
            stage.frame(vec![], &mut add);
        }
        let edge = egui::pos2(330.0 - 14.0 - 4.0, 300.0);
        let whole = |what: &str, shapes: &[ClippedShape]| {
            assert_eq!(probe::scroll_bars(shapes), vec![], "{what}: a scrollbar over the card");
            let texts = probe::texts(shapes);
            assert!(texts.iter().any(|t| t.text == "All" || t.text == "13%") && texts.len() > 12, "{what}: {:?}", texts.iter().map(|t| &t.text).collect::<Vec<_>>());
            for t in &texts {
                assert!(t.rect.right() <= 330.0 - 14.0 + 0.5 && (t.rect.width() - t.wide).abs() <= 0.5, "{what}: {:?} at {:?} is cut at the card's right", t.text, t.rect);
            }
        };
        whole("at rest", &stage.frame(vec![], &mut add));
        whole("pointed at", &stage.point(egui::pos2(100.0, 300.0), &mut add));
        whole("its right edge pointed at", &stage.point(edge, &mut add));
        stage.button(edge, true, &mut add);
        whole("its right edge pressed", &stage.frame(vec![], &mut add));
        whole("dragged there", &stage.frame(vec![egui::Event::PointerMoved(edge + egui::vec2(0.0, 6.0))], &mut add));
        whole("let go", &stage.button(edge + egui::vec2(0.0, 6.0), false, &mut add));

        // It goes on past its foot, and says so: it fades into the card there.
        let shapes = stage.frame(vec![], &mut add);
        let foot = where_is(&shapes, "Copy PNG").expect("no Copy PNG").top();
        let last = probe::rich_card(23).rich.dna.last().unwrap().0;
        assert!(!probe::texts(&shapes).iter().any(|t| t.text == last && t.whole), "all of the card is in sight in a window 540 high");
        assert!(fades(&shapes).iter().any(|f| f.bottom() < foot && f.bottom() > foot - 40.0), "no fade over the foot: {:?}", fades(&shapes));
        // The wheel, with the pointer on that edge: to its last row, whole over the foot.
        let mut shapes = Vec::new();
        for _ in 0..12 {
            shapes = stage.wheel(edge, 300.0, &mut add);
        }
        whole("at its end", &shapes);
        let row = probe::texts(&shapes).into_iter().find(|t| t.text == last).unwrap_or_else(|| panic!("{last:?} isn't written at the card's end"));
        assert!(row.whole && row.rect.bottom() <= foot, "{row:?} over a foot at {foot}");
        // (At its end: no fade over the foot, one under the name.)
        assert!(!fades(&shapes).iter().any(|f| f.bottom() > foot - 40.0) && fades(&shapes).len() == 1, "{:?}", fades(&shapes));
    }

    /// With no bar to drag, the page's own keys move what scrolls on one's own card:
    /// End to its last row, Home back to its first, PgDn and PgUp a screen less a
    /// little. (They moved nothing: a card open holds the page's keys.)
    #[test]
    fn the_pages_keys_scroll_ones_own_card() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let card = probe::rich_card(23);
        let mut stage = Stage::new(egui::vec2(330.0, 540.0));
        let mut add = panel(&card);
        for _ in 0..3 {
            stage.frame(vec![], &mut add);
        }
        let mut press = |key: egui::Key| stage.key(key, &mut add);
        let seen = |shapes: &[ClippedShape], words: &str| probe::texts(shapes).into_iter().find(|t| t.text.starts_with(words) && t.whole).map(|t| t.rect.top());
        let (first, last) = (Span::Month.label(), probe::rich_card(23).rich.dna.last().unwrap().0);
        let shapes = press(egui::Key::End);
        assert!(seen(&shapes, last).is_some() && seen(&shapes, first).is_none(), "End: not at the card's end");
        let shapes = press(egui::Key::Home);
        let top = seen(&shapes, first).expect("Home: not at the card's top");
        assert!(seen(&shapes, last).is_none());
        let shapes = press(egui::Key::PageDown);
        assert!(seen(&shapes, first).is_none(), "PgDn: the card didn't move");
        assert!(seen(&shapes, last).is_none(), "PgDn: to the card's end, not a screen down");
        let shapes = press(egui::Key::PageUp);
        assert_eq!(seen(&shapes, first), Some(top), "PgUp: not back at the top");
    }

    /// The picture's menu, as drawn: every word of it, and its small picture (where,
    /// once it is painted).
    struct Menu {
        words: Vec<probe::Text>,
        picture: Option<Rect>,
    }

    const PICKS: [&str; 11] = ["Card", "Post 4:5", "Wide 16:9", "Story 9:16", "As the app", "Midnight", "Dusk", "Ember", "Sakura", "Moss", "Nord"];

    /// The menu among `shapes`, if it is open: all of it on a screen `size` big.
    fn menu(shapes: &[ClippedShape], size: egui::Vec2) -> Option<Menu> {
        let texts = probe::texts(shapes);
        let head = texts.iter().find(|t| t.text == "Shape")?.rect;
        let words: Vec<probe::Text> = texts.into_iter().filter(|t| ["Shape", "Colours", "The picture", "Album colours"].contains(&t.text.as_str()) || PICKS.contains(&t.text.as_str()) || t.text.contains('\u{d7}') || t.text.starts_with("No cover")).collect();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
        for pick in PICKS.iter().chain(&["Shape", "Colours", "The picture"]) {
            let t = words.iter().find(|t| t.text == *pick).unwrap_or_else(|| panic!("no {pick:?} in the menu"));
            assert!(t.whole && screen.contains_rect(t.rect), "{pick:?} at {:?} isn't whole in a window {size:?}", t.rect);
            // (And the whole of its line can be pressed: 150 points from its words' left.)
            assert!(screen.contains(egui::pos2(t.rect.left() + 140.0, t.rect.center().y)), "{pick:?}'s line runs off the window");
        }
        let picture = probe::leaves(shapes).into_iter().find_map(|(s, _)| match s {
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() && m.vertices.len() == 4 && m.calc_bounds().left() > head.right() => Some(m.calc_bounds()),
            _ => None,
        });
        if let Some(at) = picture {
            assert!(screen.contains_rect(at), "the small picture at {at:?} isn't whole in a window {size:?}");
        }
        Some(Menu { words, picture })
    }

    type Laid = ([u32; 2], std::collections::HashSet<egui::Color32>);

    /// A painting's work on the small picture, for a test (which has none): frames
    /// until it is laid out (its covers and its wash are read off this thread, in their
    /// own time: frames go by until they are), its size and colours as it was, and a
    /// picture as large handed back and shown.
    fn paint_small(stage: &mut Stage, add: &mut dyn FnMut(&mut Ui)) -> Laid {
        for _ in 0..4000 {
            stage.frame(vec![], add);
            if let Some((size, colours)) = crate::poster::small_laid_out(&stage.ctx) {
                crate::poster::small_painted(&stage.ctx, egui::ColorImage::filled([size[0] as usize, size[1] as usize], egui::Color32::GRAY));
                // (Shrunk off this thread: frames until it is shown.)
                for _ in 0..4000 {
                    stage.frame(vec![], add);
                    if crate::poster::small_shown(&stage.ctx) {
                        stage.frame(vec![], add);
                        return (size, colours);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                panic!("the small picture was painted and never shown");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no small picture was laid out for the menu");
    }

    /// The small picture as it was laid out last, once every pick before is shown: in
    /// the colours `bg` is of.
    fn paint_small_in(stage: &mut Stage, add: &mut dyn FnMut(&mut Ui), bg: egui::Color32) -> Laid {
        let mut laid = paint_small(stage, add);
        // (A pick made while the one before was being laid out: laid out once more.)
        if !laid.1.contains(&bg) {
            laid = paint_small(stage, add);
        }
        assert!(laid.1.contains(&bg), "the small picture isn't in the colours picked");
        laid
    }

    fn bg_of(skin: &str) -> egui::Color32 {
        crate::poster::Skin::Theme(crate::poster::SKINS.iter().find(|s| **s == skin).unwrap()).palette().unwrap().bg
    }

    fn me() -> (crate::along::Member, crate::along::Party) {
        let me = crate::along::Member { id: "me-1".into(), name: "Kay".into(), ..Default::default() };
        let party = crate::along::Party { members: vec![me.clone()], me: "me-1".into(), ..Default::default() };
        (me, party)
    }

    /// One's own card beside the party's list, in the least window (860 x 540). A pick
    /// in its picture's menu is kept, the card stays open, and the menu shows at once
    /// the picture as Copy and Save would make it: in that shape, in those colours.
    ///
    /// Before, the menu hung out past the card and a press on a pick out there closed
    /// the card under it (any press off the card did), so the pick was lost; and a
    /// pick that was kept changed nothing in sight: the card keeps the window's
    /// colours and its own shape, and the picture is only made when it is copied or
    /// saved.
    #[test]
    fn a_pick_in_the_pictures_menu_is_kept_and_shown_at_once_and_the_card_stays_open() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        use crate::poster::{Format, Made, Skin};
        let size = egui::vec2(860.0, 540.0);
        let (me, party) = me();
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let mut stage = Stage::new(size);
        let ctx = stage.ctx.clone();
        let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
        let mut add = |ui: &mut Ui| {
            row_drawn(ui.ctx(), "me-1", row);
            show(ui.ctx(), &party);
        };
        stage.frame(vec![], &mut add);
        open(&ctx, &me);
        let mut shapes = Vec::new();
        for _ in 0..4 {
            shapes = stage.frame(vec![], &mut add);
        }
        let card = Rect::from_min_max(egui::pos2(row.left() - 10.0 - 330.0, 0.0), egui::pos2(row.left() - 10.0, 540.0));
        let more = where_is(&shapes, "\u{f1de}").expect("no menu button on the card").center();
        assert!(is_open(&ctx) && menu(&shapes, size).is_none());

        // The menu: all of it in the window, the picture as it is made now beside its picks.
        let shapes = stage.click(more, &mut add);
        let open_menu = menu(&shapes, size).expect("the menu didn't open");
        assert!(open_menu.words.iter().any(|t| t.text == "Sakura" && t.rect.left() + 120.0 > card.right()), "the picks don't hang out past the card: nothing is tried");
        let (laid, _) = paint_small(&mut stage, &mut add);
        assert_eq!(laid[0], crate::poster::WIDTH_PX, "the card itself, 1280 wide");
        let shapes = stage.frame(vec![], &mut add);
        let small = menu(&shapes, size).unwrap().picture.expect("the menu doesn't show the picture");
        assert!((small.width() / small.height() - laid[0] as f32 / laid[1] as f32).abs() < 0.01 && small.width() <= 150.5 && small.height() <= 268.5, "{small:?} for {laid:?}");
        assert!(menu(&shapes, size).unwrap().words.iter().any(|t| t.text == format!("{} \u{d7} {}", laid[0], laid[1])), "its size isn't said");
        // (Made once: not again while nothing of it changes.)
        for _ in 0..6 {
            stage.frame(vec![], &mut add);
            assert!(crate::poster::small_laid_out(&ctx).is_none(), "the small picture was laid out again, nothing changed");
        }

        // Sakura, pressed where its line hangs out past the card: kept, the card and the
        // menu still open, the picture made again in Sakura's colours.
        let shapes = stage.pick("Sakura", &mut add);
        assert!(is_open(&ctx), "a press on the menu closed the card");
        assert_eq!(own_made(&ctx), Made { format: Format::Card, skin: Skin::Theme("Sakura") });
        assert!(menu(&shapes, size).is_some(), "the menu closed on a pick: its picture can't be seen");
        let (laid, colours) = paint_small_in(&mut stage, &mut add, bg_of("Sakura"));
        assert!(laid[0] == crate::poster::WIDTH_PX && !colours.contains(&bg_of("Nord")), "not in Sakura's colours alone");
        assert!(menu(&stage.frame(vec![], &mut add), size).unwrap().picture.is_some());

        // A story: 1080 x 1920, still in Sakura's, shown 9 to 16.
        stage.pick("Story 9:16", &mut add);
        assert!(is_open(&ctx));
        assert_eq!(own_made(&ctx), Made { format: Format::Story, skin: Skin::Theme("Sakura") });
        let (laid, _) = paint_small_in(&mut stage, &mut add, bg_of("Sakura"));
        assert_eq!(laid, [1080, 1920]);
        let shapes = stage.frame(vec![], &mut add);
        let small = menu(&shapes, size).unwrap().picture.expect("the menu doesn't show the story");
        assert!((small.width() / small.height() - 9.0 / 16.0).abs() < 0.01, "{small:?}");
        for _ in 0..6 {
            stage.frame(vec![], &mut add);
            assert!(crate::poster::small_laid_out(&ctx).is_none());
        }
        // What the card shows changed (more played): made again.
        TEST_CARD.with(|c| *c.borrow_mut() = Some(Card { plays: Some(9_999), ..probe::rich_card(23) }));
        assert_eq!(paint_small(&mut stage, &mut add).0, [1080, 1920], "the small picture wasn't made again for a card that changed");

        // Escape: the menu first, the card with the next. What was picked is kept.
        let shapes = stage.key(egui::Key::Escape, &mut add);
        assert!(menu(&shapes, size).is_none() && is_open(&ctx), "Escape closed the card with its menu, or neither");
        stage.key(egui::Key::Escape, &mut add);
        assert!(!is_open(&ctx), "Escape didn't close the card");
        open(&ctx, &me);
        for _ in 0..4 {
            stage.frame(vec![], &mut add);
        }
        assert_eq!(own_made(&ctx), Made { format: Format::Story, skin: Skin::Theme("Sakura") });
        // A press off the menu and the card: the menu first, the card with the next.
        stage.click(more, &mut add);
        let shapes = stage.frame(vec![], &mut add);
        assert!(menu(&shapes, size).is_some());
        let off = egui::pos2(40.0, 500.0);
        let shapes = stage.click(off, &mut add);
        assert!(menu(&shapes, size).is_none() && is_open(&ctx), "a press off both closed the card with its menu, or neither");
        stage.click(off, &mut add);
        assert!(!is_open(&ctx), "a press off the card didn't close it");
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// The same over the Stats page, where the card is a window of its own: a pick
    /// past the card's edge is kept, a press off both (or Escape) closes the menu
    /// first and the card with the next.
    #[test]
    fn the_pictures_menu_over_the_stats_page_closes_before_its_card() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        use crate::poster::{Format, Made, Skin};
        let size = egui::vec2(860.0, 540.0);
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let mut stage = Stage::new(size);
        let ctx = stage.ctx.clone();
        let mut add = |ui: &mut Ui| {
            own_ui(ui.ctx());
        };
        open_own(&ctx, None);
        let mut shapes = Vec::new();
        for _ in 0..4 {
            shapes = stage.frame(vec![], &mut add);
        }
        let more = where_is(&shapes, "\u{f1de}").expect("no menu button on the card").center();
        let shapes = stage.click(more, &mut add);
        assert!(menu(&shapes, size).is_some(), "the menu didn't open");
        stage.pick("Nord", &mut add);
        let shapes = stage.pick("Wide 16:9", &mut add);
        assert!(own_is_open(&ctx) && menu(&shapes, size).is_some());
        assert_eq!(own_made(&ctx), Made { format: Format::Wide, skin: Skin::Theme("Nord") });
        let (laid, _) = paint_small_in(&mut stage, &mut add, bg_of("Nord"));
        assert_eq!(laid, [1920, 1080]);
        let small = menu(&stage.frame(vec![], &mut add), size).unwrap().picture.expect("the menu doesn't show the picture");
        assert!((small.width() / small.height() - 16.0 / 9.0).abs() < 0.01, "{small:?}");
        let off = egui::pos2(20.0, 20.0);
        let shapes = stage.click(off, &mut add);
        assert!(menu(&shapes, size).is_none() && own_is_open(&ctx), "a press off both closed the card with its menu, or neither");
        let shapes = stage.click(more, &mut add);
        assert!(menu(&shapes, size).is_some());
        let shapes = stage.key(egui::Key::Escape, &mut add);
        assert!(menu(&shapes, size).is_none() && own_is_open(&ctx), "Escape closed the card with its menu, or neither");
        stage.key(egui::Key::Escape, &mut add);
        assert!(!own_is_open(&ctx), "Escape didn't close the card");
        open_own(&ctx, None);
        for _ in 0..4 {
            stage.frame(vec![], &mut add);
        }
        stage.click(off, &mut add);
        assert!(!own_is_open(&ctx), "a press off the card didn't close it");
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// An album's colours: the menu offers them for a card with a cover, the small
    /// picture is in them once the cover is read, and when it can't be read the
    /// picture is in the window's colours, as Copy and Save then make it, and the menu
    /// says so.
    #[test]
    fn an_albums_colours_are_shown_as_they_are_made_and_said_when_there_are_none() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let size = egui::vec2(860.0, 540.0);
        let (me, party) = me();
        for (read, cover) in [(true, "https://covers.test/read.jpg"), (false, "https://covers.test/unread.jpg")] {
            let theirs = crate::poster::held(crate::theme::palette_named("Ember").unwrap());
            crate::poster::album_read(cover, read.then_some(theirs));
            let mut card = probe::rich_card(23);
            card.album.as_mut().unwrap().art = Some(cover.into());
            TEST_CARD.with(|c| *c.borrow_mut() = Some(card));
            let mut stage = Stage::new(size);
            let ctx = stage.ctx.clone();
            let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
            let mut add = |ui: &mut Ui| {
                row_drawn(ui.ctx(), "me-1", row);
                show(ui.ctx(), &party);
            };
            stage.frame(vec![], &mut add);
            open(&ctx, &me);
            let mut shapes = Vec::new();
            for _ in 0..4 {
                shapes = stage.frame(vec![], &mut add);
            }
            let more = where_is(&shapes, "\u{f1de}").expect("no menu button on the card").center();
            stage.click(more, &mut add);
            paint_small(&mut stage, &mut add);
            let shapes = stage.pick("Album colours", &mut add);
            let album = where_is(&shapes, "Album colours").unwrap();
            assert!(Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(album), "{album:?}");
            assert_eq!(own_made(&ctx).skin, crate::poster::Skin::Album(cover.into()));
            let (_, colours) = paint_small_in(&mut stage, &mut add, if read { theirs.bg } else { crate::theme::pal().bg.to_opaque() });
            let shapes = stage.frame(vec![], &mut add);
            let said = probe::texts(&shapes).into_iter().find(|t| t.text.starts_with("No cover"));
            if read {
                assert!(colours.contains(&theirs.bg), "not in the cover's colours");
                assert!(said.is_none(), "{said:?}");
            } else {
                assert!(colours.contains(&crate::theme::pal().bg.to_opaque()) && !colours.contains(&theirs.bg), "not in the window's colours");
                let said = said.expect("nothing says the picture is in the app's colours");
                assert!(said.rect.width() > 60.0 && Rect::from_min_size(egui::Pos2::ZERO, size).contains_rect(said.rect), "{said:?}");
            }
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// Copy PNG and Save PNG make the picture as picked: each shape at its size, in
    /// each skin's colours (an album's among them); and a pick made while a picture is
    /// being made is kept for the next one, the one in the making as it was asked for.
    #[test]
    fn copy_and_save_make_the_picture_in_the_shape_and_colours_picked() {
        use crate::poster::{Format, Made, Skin, Want};
        let _alone = crate::poster::asking_alone();
        let cover = "https://covers.test/picked.jpg";
        let theirs = crate::poster::held(crate::theme::palette_named("Moss").unwrap());
        crate::poster::album_read(cover, Some(theirs));
        let card = probe::rich_card(23);
        let mut stage = Stage::new(egui::vec2(860.0, 540.0));
        let ctx = stage.ctx.clone();
        let (tx, _rx) = std::sync::mpsc::channel();
        // (Frames until the picture asked for is laid out: its wash is read off this
        // thread, in its own time.)
        let made = |stage: &mut Stage| {
            let mut add = |ui: &mut Ui| {
                crate::poster::run(ui.ctx(), tx.clone());
            };
            for _ in 0..4000 {
                stage.frame(vec![], &mut add);
                if let Some(laid) = crate::poster::asked_laid_out() {
                    return Some(laid);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            None
        };
        for format in Format::ALL {
            for (skin, bg) in [(Skin::Theme("Sakura"), bg_of("Sakura")), (Skin::Theme("Nord"), bg_of("Nord")), (Skin::Theme("Midnight"), bg_of("Midnight")), (Skin::Album(cover.into()), theirs.bg)] {
                own_did(&ctx, Did::Format(format), "Kay", None, Some(&card));
                own_did(&ctx, Did::Skin(skin.clone()), "Kay", None, Some(&card));
                // (Kept over frames, whatever is drawn in them.)
                for _ in 0..3 {
                    stage.frame(vec![], &mut |_| {});
                }
                assert_eq!(own_made(&ctx), Made { format, skin: skin.clone() });
                for want in [Want::Copy, Want::Save] {
                    own_did(&ctx, Did::Picture(want), "Kay", None, Some(&card));
                    assert_eq!(crate::poster::making(PICTURE), Some(want));
                    let (size, colours) = made(&mut stage).unwrap_or_else(|| panic!("{format:?} {skin:?}: no picture was laid out"));
                    match format.pixels() {
                        Some(px) => assert_eq!(size, px, "{format:?} {skin:?}"),
                        None => assert_eq!(size[0], crate::poster::WIDTH_PX, "{format:?} {skin:?}"),
                    }
                    assert!(colours.contains(&bg), "{format:?} {skin:?} {want:?}: not in its colours");
                    for other in ["Sakura", "Nord", "Midnight"].iter().filter(|o| skin != Skin::Theme(o)) {
                        assert!(!colours.contains(&bg_of(other)), "{format:?} {skin:?}: in {other}'s colours");
                    }
                }
            }
        }
        // Picked again while one is being made: kept; the one in the making is as it
        // was asked for, the next as picked.
        own_did(&ctx, Did::Format(Format::Story), "Kay", None, Some(&card));
        own_did(&ctx, Did::Skin(Skin::Theme("Sakura")), "Kay", None, Some(&card));
        own_did(&ctx, Did::Picture(Want::Copy), "Kay", None, Some(&card));
        own_did(&ctx, Did::Skin(Skin::Theme("Nord")), "Kay", None, Some(&card));
        own_did(&ctx, Did::Format(Format::Wide), "Kay", None, Some(&card));
        own_did(&ctx, Did::Picture(Want::Save), "Kay", None, Some(&card));
        assert_eq!(own_made(&ctx), Made { format: Format::Wide, skin: Skin::Theme("Nord") });
        assert_eq!(crate::poster::making(PICTURE), Some(Want::Copy), "a second picture was asked for over the first");
        let (size, colours) = made(&mut stage).expect("no picture was laid out");
        assert!(size == [1080, 1920] && colours.contains(&bg_of("Sakura")) && !colours.contains(&bg_of("Nord")), "{size:?}");
        own_did(&ctx, Did::Picture(Want::Save), "Kay", None, Some(&card));
        let (size, colours) = made(&mut stage).expect("no picture was laid out");
        assert!(size == [1920, 1080] && colours.contains(&bg_of("Nord")) && !colours.contains(&bg_of("Sakura")), "{size:?}");
    }

    /// A page behind the card, as the app's: tall, scrolled by its own keys (see
    /// `views::PageScroll::lead`), with a menu's button at its top (the top bar's, the
    /// party's header's: drawn before the card). How far down the page is.
    fn page(ui: &mut Ui, page: &mut crate::views::PageScroll) -> f32 {
        let lead = page.lead(ui.ctx());
        let shown = page.area(egui::ScrollArea::vertical().id_salt("a page behind the card").auto_shrink([false, false]), 0).show(ui, |ui| {
            lead.apply(ui);
            ui.menu_button("Another menu", |ui| {
                let _ = ui.button("An entry of it");
            });
            ui.allocate_space(egui::vec2(ui.available_width(), 5000.0));
        });
        page.shown(ui, 0, &shown);
        shown.state.clamped_offset().y
    }

    /// One press of PgDn, PgUp, Home or End moves one thing: one's own card beside the
    /// party's list when it has more than is in sight, else the page. (The card took
    /// the keys and the page behind it moved by them too: the card isn't a window that
    /// holds the keys, so the page still heard them.) A friend's card scrolls nothing,
    /// and leaves the page its keys.
    #[test]
    fn one_press_of_a_pages_key_moves_the_card_or_the_page_never_both() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let size = egui::vec2(860.0, 540.0);
        let me = crate::along::Member { id: "me-1".into(), name: "Kay".into(), ..Default::default() };
        let friend = crate::along::Member { id: "peer-1".into(), name: "Alex".into(), ..Default::default() };
        let party = crate::along::Party { members: vec![me.clone(), friend.clone()], me: "me-1".into(), ..Default::default() };
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let mut stage = Stage::new(size);
        let ctx = stage.ctx.clone();
        let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
        let mut behind = crate::views::PageScroll::default();
        let down = std::cell::Cell::new(0.0);
        let mut add = |ui: &mut Ui| {
            crate::views::hold_keys_as_with_nothing_else_open(ui.ctx());
            down.set(page(ui, &mut behind));
            row_drawn(ui.ctx(), "me-1", row);
            row_drawn(ui.ctx(), "peer-1", row);
            show(ui.ctx(), &party);
        };
        let seen = |shapes: &[ClippedShape], words: &str| probe::texts(shapes).into_iter().any(|t| t.text.starts_with(words) && t.whole);
        let (first, last) = (Span::Month.label(), probe::rich_card(23).rich.dna.last().unwrap().0);
        // No card: the page's keys are the page's.
        for _ in 0..3 {
            stage.frame(vec![], &mut add);
        }
        stage.key(egui::Key::PageDown, &mut add);
        assert!(down.get() > 300.0, "PgDn didn't move the page: {}", down.get());
        stage.key(egui::Key::Home, &mut add);
        assert_eq!(down.get(), 0.0);
        // One's own card, more on it than is in sight: the card moves, the page doesn't.
        open(&ctx, &me);
        for _ in 0..4 {
            stage.frame(vec![], &mut add);
        }
        for (key, at_top) in [(egui::Key::PageDown, false), (egui::Key::Home, true), (egui::Key::End, false), (egui::Key::PageUp, false), (egui::Key::Home, true)] {
            let shapes = stage.key(key, &mut add);
            assert_eq!(seen(&shapes, first), at_top, "{key:?}: the card didn't move by it");
            assert_eq!(down.get(), 0.0, "{key:?} moved the page behind the card as well");
        }
        let shapes = stage.key(egui::Key::End, &mut add);
        assert!(seen(&shapes, last) && down.get() == 0.0);
        // A friend's card (being asked for: nothing on it scrolls): the page's keys
        // are the page's still, not dead.
        open(&ctx, &friend);
        for _ in 0..4 {
            stage.frame(vec![], &mut add);
        }
        assert!(is_open(&ctx));
        stage.key(egui::Key::PageDown, &mut add);
        assert!(down.get() > 300.0, "PgDn is dead under a friend's card");
        stage.key(egui::Key::Home, &mut add);
        assert_eq!(down.get(), 0.0);
        // And one's own with all of it in sight (a window high enough for it).
        TEST_CARD.with(|c| *c.borrow_mut() = Some(Card { rich: Default::default(), list: None, album: None, ..probe::full_card(23) }));
        open(&ctx, &me);
        for _ in 0..4 {
            stage.frame(vec![], &mut add);
        }
        stage.key(egui::Key::PageDown, &mut add);
        assert!(is_open(&ctx) && down.get() > 300.0, "PgDn is dead under one's own card with nothing to scroll");
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// The app's window with a page, the party's list and a card beside it, drawn in
    /// the app's own order: the list and its card before the page where the list
    /// stands beside it (`QueueAs::Side`), the page before them where it slides over
    /// (`QueueAs::Drawer`). Whose the keys are is said first, as the app says it.
    struct Room {
        stage: Stage,
        drawer: bool,
        party: crate::along::Party,
        behind: crate::views::PageScroll,
        /// How far down the page is.
        down: f32,
        /// Whether the party's list is shown.
        listed: bool,
        /// Whose card a press on their row opens this frame, as the list is drawn.
        to_open: Option<crate::along::Member>,
        /// Whether the next frames are drawn in two passes: the first thrown away.
        twice: bool,
    }

    const ROW: Rect = Rect { min: egui::pos2(560.0, 60.0), max: egui::pos2(840.0, 100.0) };

    impl Room {
        fn new(drawer: bool, size: egui::Vec2) -> Self {
            let me = crate::along::Member { id: "me-1".into(), name: "Kay".into(), ..Default::default() };
            let friend = crate::along::Member { id: "peer-1".into(), name: "Alex".into(), ..Default::default() };
            let party = crate::along::Party { members: vec![me, friend], me: "me-1".into(), ..Default::default() };
            Room { stage: Stage::new(size), drawer, party, behind: Default::default(), down: 0.0, listed: true, to_open: None, twice: false }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<ClippedShape> {
            let Room { stage, drawer, party, behind, down, listed, to_open, twice } = self;
            let mut passes = 0;
            let mut add = |ui: &mut Ui| {
                passes += 1;
                if *twice && passes == 1 {
                    ui.ctx().request_discard("a test's second pass");
                }
                crate::views::hold_keys_as_with_nothing_else_open(ui.ctx());
                let list = |ui: &mut Ui, to_open: &mut Option<crate::along::Member>| {
                    if !*listed {
                        return;
                    }
                    // (A row has a menu of its own, by the other button.)
                    let row = ui.interact(ROW, egui::Id::unique("a party row"), egui::Sense::click());
                    crate::entity_menu::context(&row, |ui: &mut Ui| {
                        let _ = ui.button("An entry of the row's menu");
                    });
                    if let Some(m) = to_open.take() {
                        open(ui.ctx(), &m);
                    }
                    for m in &party.members {
                        row_drawn(ui.ctx(), &m.id, ROW);
                    }
                    show(ui.ctx(), party);
                };
                let mut beside = |ui: &mut Ui| {
                    ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(540.0, ui.max_rect().bottom()))), |ui| *down = page(ui, behind));
                };
                if *drawer {
                    beside(ui);
                    list(ui, to_open);
                } else {
                    list(ui, to_open);
                    beside(ui);
                }
            };
            let shapes = stage.frame(events, &mut add);
            assert_eq!(passes, if *twice { 2 } else { 1 }, "the frame wasn't drawn in as many passes as asked");
            shapes
        }

        /// A press of PgDn in the very next frame, and what moved by it once four more
        /// frames went by: (the card, the page).
        fn page_down(&mut self) -> (bool, bool) {
            let at_top = |shapes: &[ClippedShape]| probe::texts(shapes).into_iter().any(|t| t.text.starts_with(Span::Month.label()) && t.whole);
            let (key, down) = (egui::Key::PageDown, self.down);
            self.frame(vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }]);
            let mut after = Vec::new();
            for _ in 0..4 {
                after = self.frame(vec![]);
            }
            // (The card is at its top before every press here. Known by its name: what
            // its foot says is another test's to change meanwhile, see `poster::making`.)
            (!at_top(&after) && where_is(&after, "Kay").is_some(), self.down > down + 100.0)
        }

        fn settle(&mut self) {
            for _ in 0..4 {
                self.frame(vec![]);
            }
        }
    }

    /// PgDn pressed in the very next frame after something changed moves one thing:
    /// never both, never neither. In both layouts, in the app's order, after: one's
    /// own card opened, closed, changed for a friend's, its span changed to one with
    /// less on it and to one with more, the window made lower and higher, the party's
    /// list hidden. (Whether the card had more than was in sight was known a frame
    /// late and never forgotten: after it closed, hid, became a friend's or came to
    /// fit, the next press was the card's still and moved nothing; and where the page
    /// is drawn first, the press in the frame the card first had more moved both.)
    /// Where it can't be known in the frame of the press (a card not yet drawn as it
    /// is now), the press waits a frame and then moves whose it is.
    #[test]
    fn a_press_in_the_very_next_frame_after_a_change_moves_one_thing() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let (low, high) = (egui::vec2(860.0, 540.0), egui::vec2(860.0, 2400.0));
        let tall = || TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let short = || TEST_CARD.with(|c| *c.borrow_mut() = Some(Card { rich: Default::default(), list: None, album: None, ..probe::full_card(23) }));
        let (card, page) = ((true, false), (false, true));
        for drawer in [false, true] {
            let what = |change: &str| format!("{change}, the page drawn {}", if drawer { "before the card" } else { "after the card" });
            let room = |size: egui::Vec2| {
                let mut room = Room::new(drawer, size);
                room.settle();
                room
            };
            let open_own = |room: &mut Room| {
                room.to_open = Some(room.party.members[0].clone());
                room.frame(vec![]);
            };
            // Opened: the card's.
            tall();
            let mut r = room(low);
            open_own(&mut r);
            assert_eq!(r.page_down(), card, "{}", what("opened"));
            // Closed by a press off it: the page's.
            let mut r = room(low);
            open_own(&mut r);
            r.settle();
            let off = egui::pos2(60.0, 400.0);
            r.frame(vec![egui::Event::PointerMoved(off)]);
            r.frame(vec![egui::Event::PointerButton { pos: off, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
            assert!(!is_open(&r.stage.ctx));
            assert_eq!(r.page_down(), page, "{}", what("closed"));
            // A friend's in its place: the page's.
            let mut r = room(low);
            open_own(&mut r);
            r.settle();
            r.to_open = Some(r.party.members[1].clone());
            r.frame(vec![]);
            assert_eq!(r.page_down(), page, "{}", what("a friend's card in its place"));
            assert!(is_open(&r.stage.ctx));
            // The party's list hidden: the page's.
            let mut r = room(low);
            open_own(&mut r);
            r.settle();
            r.listed = false;
            r.frame(vec![]);
            assert_eq!(r.page_down(), page, "{}", what("the list hidden"));
            // Its span changed to one with less on it, all in sight: the page's.
            let mut r = room(low);
            open_own(&mut r);
            r.settle();
            short();
            r.stage.ctx.data_mut(|d| d.insert_temp(span_id(), Span::Week));
            assert_eq!(r.page_down(), page, "{}", what("a span with less on it"));
            // And to one with more than is in sight: the card's.
            let mut r = room(low);
            r.stage.ctx.data_mut(|d| d.insert_temp(span_id(), Span::Week));
            open_own(&mut r);
            r.settle();
            tall();
            r.stage.ctx.data_mut(|d| d.insert_temp(span_id(), Span::Month));
            assert_eq!(r.page_down(), card, "{}", what("a span with more on it"));
            // The window made higher, all of the card in sight: the page's.
            let mut r = room(low);
            open_own(&mut r);
            r.settle();
            r.stage.size = high;
            assert_eq!(r.page_down(), page, "{}", what("the window made higher"));
            // And lower again: the card's.
            r.settle();
            r.stage.size = low;
            assert_eq!(r.page_down(), card, "{}", what("the window made lower"));
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// One's own card over the Stats page, all of it in sight: the page's keys are the
    /// card's all the same, and a press of them moves nothing, then or later. Closed
    /// in the very next frame (Escape, a press off it, a link on it), the page behind
    /// doesn't move by that press. (The card took the keys only when it scrolled, so
    /// the press waited, and moved the page once the card was gone.)
    #[test]
    fn a_press_on_a_fitting_card_over_the_page_never_moves_the_page_once_it_is_closed() {
        let _alone = crate::poster::asking_alone();
        let size = egui::vec2(860.0, 540.0);
        TEST_CARD.with(|c| *c.borrow_mut() = Some(Card { rich: Default::default(), list: None, album: None, ..probe::full_card(23) }));
        let press = |key: egui::Key| egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() };
        let button = |at: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for key in [egui::Key::PageDown, egui::Key::End] {
            for closed_by in ["Escape", "a press off it", "a link on it"] {
                let what = format!("{key:?}, then {closed_by}");
                let mut stage = Stage::new(size);
                let ctx = stage.ctx.clone();
                let mut behind = crate::views::PageScroll::default();
                let down = std::cell::Cell::new(0.0);
                let went = std::cell::Cell::new(false);
                // (As the app's frame goes: the page, then the card over it.)
                let mut add = |ui: &mut Ui| {
                    crate::views::hold_keys_as_with_nothing_else_open(ui.ctx());
                    down.set(page(ui, &mut behind));
                    if own_ui(ui.ctx()).is_some() {
                        went.set(true);
                    }
                };
                stage.frame(vec![], &mut add);
                open_own(&ctx, None);
                let mut shapes = Vec::new();
                for _ in 0..4 {
                    shapes = stage.frame(vec![], &mut add);
                }
                assert!(own_is_open(&ctx) && fades(&shapes).is_empty(), "{what}: not all of the card is in sight");
                let link = where_is(&shapes, "Ana").expect("no artist on the card").center();
                let off = egui::pos2(30.0, 500.0);
                stage.frame(vec![egui::Event::PointerMoved(if closed_by == "a link on it" { link } else { off })], &mut add);
                stage.frame(vec![press(key)], &mut add);
                match closed_by {
                    "Escape" => stage.frame(vec![press(egui::Key::Escape)], &mut add),
                    "a press off it" => stage.frame(vec![button(off, true), button(off, false)], &mut add),
                    _ => stage.frame(vec![button(link, true), button(link, false)], &mut add),
                };
                for _ in 0..6 {
                    stage.frame(vec![], &mut add);
                }
                assert!(!own_is_open(&ctx), "{what}: the card is still open");
                assert_eq!(went.get(), closed_by == "a link on it", "{what}");
                assert_eq!(down.get(), 0.0, "{what}: the page behind moved by a press made on the card");
            }
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// The card doesn't move by a press that comes in the frame a menu opens in (its
    /// row's, drawn before the card): the keys are the menu's from then, as the page
    /// has it.
    #[test]
    fn the_card_does_not_move_in_the_frame_a_menu_opens_in() {
        let _alone = crate::poster::asking_alone();
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        for drawer in [false, true] {
            let mut r = Room::new(drawer, egui::vec2(860.0, 540.0));
            r.settle();
            r.to_open = Some(r.party.members[0].clone());
            r.settle();
            let (at, key) = (ROW.center(), egui::Key::PageDown);
            let button = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
            r.frame(vec![egui::Event::PointerMoved(at)]);
            r.frame(vec![button(true)]);
            assert!(!egui::Popup::is_any_open(&r.stage.ctx));
            r.frame(vec![button(false), egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }]);
            assert!(egui::Popup::is_any_open(&r.stage.ctx), "the row's menu didn't open in the frame of the press");
            let mut shapes = Vec::new();
            for _ in 0..4 {
                shapes = r.frame(vec![]);
            }
            let at_top = probe::texts(&shapes).into_iter().any(|t| t.text.starts_with(Span::Month.label()) && t.whole);
            assert!(is_open(&r.stage.ctx) && at_top && r.down == 0.0, "PgDn in the frame the row's menu opened in moved the card or the page (the page drawn before the card: {drawer})");
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// One press in a frame drawn in two passes, the first thrown away, moves what it
    /// moves once: as far as in a frame drawn in one pass. The card and the page, in
    /// both layouts, with motion as usual and reduced (the scroll eased, or made at
    /// once). The press is used in the first pass and given to nothing in the second:
    /// so what egui does is that a scroll made in a pass thrown away stays (the list's
    /// place is kept in the window's memory, which a pass thrown away keeps), and a
    /// press marked as used there isn't lost. (Given again in the second pass, the
    /// page moved twice by one press where the scroll is made at once.)
    #[test]
    fn one_press_in_a_frame_drawn_in_two_passes_moves_once_and_as_far_as_in_one() {
        let _alone = crate::poster::asking_alone();
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let key = egui::Key::PageDown;
        for still in [false, true] {
            for with_card in [false, true] {
                for drawer in [false, true] {
                    let what = format!("motion reduced: {still}, the card open: {with_card}, the page drawn before the card: {drawer}");
                    // Where every word in the window is, and how far down the page.
                    let moved = |twice: bool| {
                        let mut r = Room::new(drawer, egui::vec2(860.0, 540.0));
                        if still {
                            r.stage.ctx.all_styles_mut(|s| (s.animation_time, s.scroll_animation) = (0.0, egui::style::ScrollAnimation::none()));
                        }
                        r.settle();
                        if with_card {
                            r.to_open = Some(r.party.members[0].clone());
                            r.settle();
                        }
                        r.twice = twice;
                        r.frame(vec![egui::Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers: Default::default() }]);
                        r.twice = false;
                        let mut shapes = Vec::new();
                        for _ in 0..6 {
                            shapes = r.frame(vec![]);
                        }
                        let words: Vec<(String, i32)> = probe::texts(&shapes).into_iter().filter(|t| t.whole).map(|t| (t.text, t.rect.top().round() as i32)).collect();
                        (words, r.down)
                    };
                    let (once, twice) = (moved(false), moved(true));
                    let card_at_top = once.0.iter().any(|(text, _)| text.starts_with(Span::Month.label()));
                    assert_eq!(with_card, once.0.iter().any(|(text, _)| text == "Kay"), "{what}");
                    if with_card {
                        assert!(!card_at_top && once.1 == 0.0, "{what}: the press didn't move the card alone");
                    } else {
                        assert!(once.1 > 100.0, "{what}: the press didn't move the page");
                    }
                    assert_eq!(twice.1, once.1, "{what}: the page moved another way in two passes");
                    assert_eq!(twice.0, once.0, "{what}: the card moved another way in two passes");
                }
            }
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// With a menu open while one's own card stands (its row's, by the other button),
    /// the page's keys are the menu's: neither the card nor the page moves by them.
    /// (The page left them to the menu; the card scrolled.)
    #[test]
    fn a_menu_open_over_a_standing_card_keeps_the_pages_keys_from_it() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        for drawer in [false, true] {
            let mut r = Room::new(drawer, egui::vec2(860.0, 540.0));
            r.settle();
            r.to_open = Some(r.party.members[0].clone());
            r.settle();
            let at = ROW.center();
            let button = |pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
            r.frame(vec![egui::Event::PointerMoved(at)]);
            r.frame(vec![button(true)]);
            let shapes = r.frame(vec![button(false)]);
            let shapes = if where_is(&shapes, "An entry of the row's menu").is_some() { shapes } else { r.frame(vec![]) };
            assert!(where_is(&shapes, "An entry of the row's menu").is_some() && is_open(&r.stage.ctx), "the row's menu isn't open over a standing card");
            assert!(!crate::stats_card::picture_menu_open(&r.stage.ctx));
            assert_eq!(r.page_down(), (false, false), "PgDn under the row's menu, the page drawn before the card: {drawer}");
            assert!(is_open(&r.stage.ctx));
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// A window open over the card (the shortcuts sheet, the card as a link, any
    /// dialog) keeps the page's keys: the card under it doesn't scroll by them, over
    /// the Stats page or beside the party's list. (It read every key, whatever was
    /// open over it.)
    #[test]
    fn a_window_over_the_card_keeps_the_pages_keys_from_it() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let size = egui::vec2(860.0, 540.0);
        let (me, party) = me();
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let seen = |shapes: &[ClippedShape], words: &str| probe::texts(shapes).into_iter().any(|t| t.text.starts_with(words) && t.whole);
        let (first, last) = (Span::Month.label(), probe::rich_card(23).rich.dna.last().unwrap().0);
        for beside_the_party in [false, true] {
            let mut stage = Stage::new(size);
            let ctx = stage.ctx.clone();
            let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
            let sheet = std::cell::Cell::new(true);
            let mut add = |ui: &mut Ui| {
                if sheet.get() {
                    crate::views::hold_keys_as_under_the_shortcuts_sheet(ui.ctx());
                } else {
                    crate::views::hold_keys_as_with_nothing_else_open(ui.ctx());
                }
                if beside_the_party {
                    row_drawn(ui.ctx(), "me-1", row);
                    show(ui.ctx(), &party);
                } else {
                    own_ui(ui.ctx());
                }
            };
            stage.frame(vec![], &mut add);
            if beside_the_party { open(&ctx, &me) } else { open_own(&ctx, None) }
            for _ in 0..4 {
                stage.frame(vec![], &mut add);
            }
            for key in [egui::Key::End, egui::Key::PageDown] {
                let shapes = stage.key(key, &mut add);
                assert!(seen(&shapes, first) && !seen(&shapes, last), "{key:?} scrolled the card under the sheet (beside the party: {beside_the_party})");
            }
            // The sheet closed: the keys are the card's again.
            sheet.set(false);
            let shapes = stage.key(egui::Key::End, &mut add);
            assert!(seen(&shapes, last), "End didn't scroll the card once nothing was over it (beside the party: {beside_the_party})");
        }
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }

    /// A press on another menu's button, drawn before the card (the top bar's, the
    /// player bar's, the party's header's), closes the card beside the party's list as
    /// any press off it does: one's own and a friend's. (The card asked whether any
    /// menu was open to leave a press to its picture's menu; a click that came whole
    /// in one frame, as a tap on a trackpad does, had opened that other menu by then,
    /// and the card stood on behind it.) Its own menu is asked by its own id, the one
    /// it is opened with.
    #[test]
    fn a_press_on_another_menus_button_closes_the_card() {
        // (What the card's foot shows is one for every test: see `poster::asking_alone`.)
        let _alone = crate::poster::asking_alone();
        let size = egui::vec2(860.0, 540.0);
        let me = crate::along::Member { id: "me-1".into(), name: "Kay".into(), ..Default::default() };
        let friend = crate::along::Member { id: "peer-1".into(), name: "Alex".into(), ..Default::default() };
        let party = crate::along::Party { members: vec![me.clone(), friend.clone()], me: "me-1".into(), ..Default::default() };
        TEST_CARD.with(|c| *c.borrow_mut() = Some(probe::rich_card(23)));
        let button = |at: egui::Pos2, pressed: bool| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        for whose in [&me, &friend] {
            for in_one_frame in [true, false] {
                let what = format!("{}'s card, the click in one frame: {in_one_frame}", whose.name);
                let mut stage = Stage::new(size);
                let ctx = stage.ctx.clone();
                let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
                let mut behind = crate::views::PageScroll::default();
                let mut add = |ui: &mut Ui| {
                    page(ui, &mut behind);
                    row_drawn(ui.ctx(), &whose.id, row);
                    show(ui.ctx(), &party);
                };
                stage.frame(vec![], &mut add);
                open(&ctx, whose);
                let mut shapes = Vec::new();
                for _ in 0..4 {
                    shapes = stage.frame(vec![], &mut add);
                }
                assert!(is_open(&ctx), "{what}");
                let other = where_is(&shapes, "Another menu").expect("no other menu's button").center();
                stage.point(other, &mut add);
                if in_one_frame {
                    stage.frame(vec![button(other, true), button(other, false)], &mut add);
                } else {
                    stage.button(other, true, &mut add);
                    stage.button(other, false, &mut add);
                }
                let shapes = stage.frame(vec![], &mut add);
                assert!(where_is(&shapes, "An entry of it").is_some(), "{what}: the other menu didn't open");
                assert!(!is_open(&ctx), "{what}: the card stands on behind the other menu");
            }
        }
        // Its own menu: open by the id the card asks about, and no other menu is.
        let mut stage = Stage::new(size);
        let ctx = stage.ctx.clone();
        let row = Rect::from_min_size(egui::pos2(560.0, 60.0), egui::vec2(280.0, 40.0));
        let mut behind = crate::views::PageScroll::default();
        let mut add = |ui: &mut Ui| {
            page(ui, &mut behind);
            row_drawn(ui.ctx(), "me-1", row);
            show(ui.ctx(), &party);
        };
        stage.frame(vec![], &mut add);
        open(&ctx, &me);
        let mut shapes = Vec::new();
        for _ in 0..4 {
            shapes = stage.frame(vec![], &mut add);
        }
        let other = where_is(&shapes, "Another menu").unwrap().center();
        let more = where_is(&shapes, "\u{f1de}").expect("no menu button on the card").center();
        assert!(!crate::stats_card::picture_menu_open(&ctx));
        let shapes = stage.click(more, &mut add);
        assert!(menu(&shapes, size).is_some() && crate::stats_card::picture_menu_open(&ctx), "the picture's menu isn't open by the id the card asks about");
        // (The other menu's button with the picture's menu open: that menu opens in its
        // place, and the card is closed by the same press.)
        stage.point(other, &mut add);
        stage.frame(vec![button(other, true), button(other, false)], &mut add);
        let shapes = stage.frame(vec![], &mut add);
        assert!(where_is(&shapes, "An entry of it").is_some() && !crate::stats_card::picture_menu_open(&ctx) && !is_open(&ctx));
        TEST_CARD.with(|c| *c.borrow_mut() = None);
    }
}
