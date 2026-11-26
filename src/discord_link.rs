//! The Discord profile widget: the listener's listening stats on their Discord profile
//! (Discord's game stats widget), only if they connect it. Nothing else about Discord
//! needs this: the status, listening along and Join work without it (see `discord`).
//!
//! Connecting is Discord's sign-in, through the relay: Settings opens the relay's
//! /discord/connect with a random `state`, the relay sends the browser on to Discord,
//! and Discord back to the relay's /discord/callback, whose "Back to noobify" opens
//! `noobify://discord?code=…&state=…` here. This noobify checks the state is the one it
//! made, and has the relay trade the code for the listener's tokens: only the relay
//! holds the app's client secret. The tokens are sealed with the other sign-ins (see
//! `secrets`).
//!
//! The widget's figures are written with the app's bot token, which only the relay
//! holds too: this noobify sends them with the listener's own token, which the relay
//! checks with Discord to learn who they are for, then writes them to that listener's
//! profile alone. The relay keeps nothing and writes nothing down. The profile is known
//! to Discord by a random id of this noobify's own (`Linked::id`), never by anything
//! about the listener.
//!
//! The figures go when connecting, then at most every six hours while noobify runs,
//! and only once they changed. Disconnecting forgets the tokens at once; the widget is
//! taken off the profile and the sign-in given back to Discord if it can be.

use crate::stats::Play;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Discord's API.
const API: &str = "https://discord.com/api/v10";

/// How often the figures may be sent: they change slowly.
const EVERY: u64 = 6 * 3600;

/// How long a Connect started here waits for Discord's answer.
const WAITS: Duration = Duration::from_secs(15 * 60);

/// Discord's limits on a widget's data: its size as JSON, and each word's length.
const MOST_BYTES: usize = 10_000;
const MOST_CHARS: usize = 100;

/// What is kept of the connection besides its tokens (they are in `Config`, sealed):
/// nothing secret.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Linked {
    /// The Discord name it is connected as, for Settings.
    pub user: String,
    /// When the access token runs out, in seconds since 1970.
    pub expires: u64,
    /// What was last sent, as sent, and when.
    pub sent: String,
    pub sent_at: u64,
    /// The id Discord knows this listener's noobify profile by: random, made once, and
    /// the same each time they connect again (Discord ties it to their account).
    pub id: String,
    /// What the widget leaves out, by `ITEMS`' keys: the rest is shown.
    pub hidden: Vec<String>,
}

impl Default for Linked {
    fn default() -> Self {
        // The top playlist only when asked: a playlist's name can say more than a song.
        Self { user: String::new(), expires: 0, sent: String::new(), sent_at: 0, id: String::new(), hidden: vec!["top_playlist".into()] }
    }
}

/// What the widget can show, by the names its fields have on Discord (the widget's
/// layout, set up in the Developer Portal, names them), and as Settings lists them.
pub const ITEMS: [(&str, &str); 8] = [
    ("top_artist", "Top artist"),
    ("top_song", "Top song"),
    ("top_album", "Top album"),
    ("hours_month", "Hours this month"),
    ("songs_month", "Songs this month"),
    ("streak_days", "Day streak"),
    ("listening_since", "Listening since"),
    ("top_playlist", "Top playlist"),
];

/// Whether the widget shows `item` (one of `ITEMS`).
pub fn shown(item: &str) -> bool {
    !crate::config::load().discord_link.hidden.iter().any(|h| h == item)
}

/// Shows `item` on the widget, or not; sent with the next look.
pub fn show(item: &str, on: bool) {
    let item = item.to_owned();
    crate::config::update(move |c| {
        c.discord_link.hidden.retain(|h| *h != item);
        if !on {
            c.discord_link.hidden.push(item);
        }
        // (Sent without the six hours' wait: the listener asked for it.)
        c.discord_link.sent_at = 0;
    });
}

/// What Settings says of a Connect under way.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Idle,
    /// The browser is open on Discord's sign-in.
    Waiting,
    /// Discord answered; the tokens and the first figures are on their way.
    Working,
    /// What went wrong, in a few plain words.
    Failed(&'static str),
}

const DENIED: &str = "You didn't allow noobify on Discord, so nothing was connected.";
const EXPIRED: &str = "That Discord sign-in ran out. Press Connect to try again.";
const STRANGER: &str = "That Discord link wasn't started from this noobify. Press Connect to try again.";
const OFFLINE: &str = "Couldn't reach Discord just now. Your stats go up when it answers.";
const REVOKED: &str = "Discord no longer lets noobify in. Connect again to show your stats.";
const REFUSED: &str = "Discord didn't take your stats. Try again in a while.";

static STATUS: Mutex<Status> = Mutex::new(Status::Idle);

/// The `state` of the Connect started here, and when.
static PENDING: Mutex<Option<(String, Instant)>> = Mutex::new(None);

/// One talk with Discord at a time: figures sent, a connect or a disconnect.
static WORK: Mutex<()> = Mutex::new(());

pub fn status() -> Status {
    let status = crate::lock(&STATUS).clone();
    // A Connect left unfinished in the browser is given up on after a while.
    let waiting = crate::lock(&PENDING).as_ref().is_some_and(|(_, at)| at.elapsed() < WAITS);
    if status == Status::Waiting && !waiting { Status::Idle } else { status }
}

fn set_status(s: Status) {
    *crate::lock(&STATUS) = s;
    crate::remote::repaint();
}

/// The Discord name it is connected as, if it is.
pub fn connected_as() -> Option<String> {
    let cfg = crate::config::load();
    (!cfg.discord_refresh.is_empty()).then(|| if cfg.discord_link.user.is_empty() { "your Discord account".to_owned() } else { cfg.discord_link.user })
}

/// What Settings says of the widget, and whether it is connected (Disconnect and the
/// checklist), else not (Connect).
pub fn about() -> (String, bool) {
    let user = connected_as();
    (words(user.as_deref(), &status()), user.is_some())
}

fn words(user: Option<&str>, status: &Status) -> String {
    match (user, status) {
        (_, Status::Working) => "Connecting to Discord…".to_owned(),
        (Some(name), Status::Failed(why)) => format!("Connected as {name}. {why}"),
        (None, Status::Failed(why)) => (*why).to_owned(),
        (None, Status::Waiting) => "Finish connecting in your browser, then come back here.".to_owned(),
        (Some(name), _) => format!("Connected as {name}."),
        (None, _) => "Show your listening stats on your Discord profile.".to_owned(),
    }
}

// ---- The web, as this module asks it (a stand-in in the tests) ----

/// An answer: its status, and its body as JSON (null when it isn't).
type Answer = Result<(u16, Value), String>;

trait Web {
    fn post(&self, url: &str, body: &Value) -> Answer;
    fn get(&self, url: &str, bearer: &str) -> Answer;
}

struct Net;

fn answer(sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Answer {
    // (The error's words never hold a token: tokens go in the body or a header.)
    let mut r = sent.map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    Ok((status, r.body_mut().read_json().unwrap_or(Value::Null)))
}

impl Web for Net {
    fn post(&self, url: &str, body: &Value) -> Answer {
        answer(crate::http::post(url).config().http_status_as_error(false).build().send_json(body))
    }
    fn get(&self, url: &str, bearer: &str) -> Answer {
        answer(crate::http::get(url).config().http_status_as_error(false).build().header("Authorization", format!("Bearer {bearer}")).call())
    }
}

// ---- Tokens ----

#[derive(Clone, PartialEq, Debug, Default)]
struct Tokens {
    access: String,
    refresh: String,
    expires: u64,
}

impl Tokens {
    fn kept() -> Option<Self> {
        let cfg = crate::config::load();
        (!cfg.discord_refresh.is_empty()).then(|| Self { access: cfg.discord_access, refresh: cfg.discord_refresh, expires: cfg.discord_link.expires })
    }

    /// From the relay's answer (Discord's, passed on): what it gives, and when the
    /// access token runs out.
    fn from_answer(v: &Value, now: u64) -> Option<Self> {
        let access = v["access_token"].as_str().filter(|s| !s.is_empty())?;
        let refresh = v["refresh_token"].as_str().filter(|s| !s.is_empty())?;
        Some(Self { access: access.to_owned(), refresh: refresh.to_owned(), expires: now + v["expires_in"].as_u64().unwrap_or(3600) })
    }

    /// Kept in place of `was` (sealed with the other sign-ins): never when the
    /// listener disconnected meanwhile, which would bring the connection back.
    fn keep(&self, was: &str) {
        let me = self.clone();
        let was = was.to_owned();
        crate::config::update(move |c| {
            if c.discord_refresh == was {
                (c.discord_access, c.discord_refresh, c.discord_link.expires) = (me.access, me.refresh, me.expires);
            }
        });
    }
}

/// Why something with Discord didn't work.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Trouble {
    /// The listener took noobify's access back on Discord (or it lapsed): connecting
    /// again is the only way.
    Revoked,
    /// The sign-in's code ran out (or was used) before it was traded.
    Expired,
    /// Discord, or the relay, couldn't be reached or failed: tried again later.
    Offline,
    /// Discord said no to what was sent.
    Refused,
}

impl Trouble {
    fn words(self) -> &'static str {
        match self {
            Trouble::Revoked => REVOKED,
            Trouble::Expired => EXPIRED,
            Trouble::Offline => OFFLINE,
            Trouble::Refused => REFUSED,
        }
    }
}

/// What the relay's answer to a trade (a code, or a refresh token) means.
fn traded(answer: Answer, now: u64) -> Result<Tokens, Trouble> {
    match answer {
        Ok((200, v)) => Tokens::from_answer(&v, now).ok_or(Trouble::Offline),
        Ok((400 | 401, v)) => Err(match v["error"].as_str() {
            Some("expired") => Trouble::Expired,
            _ => Trouble::Revoked,
        }),
        _ => Err(Trouble::Offline),
    }
}

/// New tokens for `t`'s refresh token, from the relay.
fn refreshed(web: &dyn Web, site: &str, t: &Tokens, now: u64) -> Result<Tokens, Trouble> {
    match traded(web.post(&format!("{site}/discord/refresh"), &json!({"refresh_token": t.refresh})), now) {
        // (A refresh token that is refused has been taken back, whatever the relay calls it.)
        Err(Trouble::Expired) => Err(Trouble::Revoked),
        other => other,
    }
}

/// `t`, refreshed first when its access token runs out within the minute.
fn fresh(web: &dyn Web, site: &str, t: Tokens, now: u64) -> Result<Tokens, Trouble> {
    if t.expires > now + 60 { Ok(t) } else { refreshed(web, site, &t, now) }
}

/// Asks the relay to do `route` (the widget's figures written, or taken off) for the
/// listener whose `t` is: `body` with their access token added. With `t` refreshed
/// when it is stale or Discord says it is; the tokens in the end (kept when changed).
fn ask(web: &dyn Web, site: &str, route: &str, t: Tokens, body: &Value, now: u64) -> Result<Tokens, Trouble> {
    let url = format!("{site}/discord/{route}");
    let mut t = fresh(web, site, t, now)?;
    for again in [false, true] {
        let mut sent = body.clone();
        sent["access_token"] = json!(t.access);
        match web.post(&url, &sent) {
            Ok((200..=299, _)) => return Ok(t),
            Ok((401, _)) if !again => t = refreshed(web, site, &t, now)?,
            Ok((401 | 403, _)) => return Err(Trouble::Revoked),
            Ok((400 | 409 | 413, _)) => return Err(Trouble::Refused),
            _ => return Err(Trouble::Offline),
        }
    }
    Err(Trouble::Offline)
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

// ---- The figures ----

/// What the widget can show, from the listening kept on this PC.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Figures {
    /// The last 30 days' favourites: (name, its artist, a cover).
    top_artist: Option<(String, Option<String>)>,
    top_song: Option<(String, String, Option<String>)>,
    pub(crate) top_album: Option<(String, String, Option<String>)>,
    /// The playlist most played from lately.
    top_playlist: Option<String>,
    /// This calendar month's time (in hours) and listens.
    pub(crate) hours_month: f64,
    pub(crate) songs_month: u64,
    pub(crate) streak_days: u32,
    /// The first listen's day (days since 1970), when there is one.
    pub(crate) listening_since: Option<i64>,
    /// All the time listened, in hours.
    hours_total: f64,
}

/// The figures of the listens in `plays` (in the order they were played) and the
/// playlists played from lately (`lists`, each when and its name, newest first),
/// `today` being a local day as `stats::day_of` counts them.
pub(crate) fn figures(plays: &[Play], lists: &[(u64, String)], today: i64) -> Figures {
    let month = |day: i64| {
        let (y, m, _) = crate::stats::civil(day);
        (y, m)
    };
    let this_month = month(today);
    let lately = |day: i64| (today - 29..=today).contains(&day);
    let (mut ms_month, mut songs_month, mut ms_total) = (0u64, 0u64, 0u64);
    let mut days = std::collections::BTreeMap::new();
    let mut recent = Vec::new();
    for p in plays {
        let day = crate::stats::day_of(p.at);
        if month(day) == this_month && day <= today {
            ms_month += p.ms as u64;
            songs_month += 1;
        }
        if lately(day) {
            recent.push(p);
        }
        ms_total += p.ms as u64;
        days.insert(day, (0u32, 0u64));
    }
    let (streak_days, _) = crate::stats::streaks(&days, today);
    let [artist, song, album] = crate::stats::favourites(&recent);
    let mut counts: Vec<(String, u32)> = Vec::new();
    for (at, name) in lists {
        if !lately(crate::stats::day_of(*at)) || name.trim().is_empty() {
            continue;
        }
        match counts.iter_mut().find(|(n, _)| n == name) {
            Some((_, count)) => *count += 1,
            None => counts.push((name.clone(), 1)),
        }
    }
    // (Among equals, the one played from most lately: `max_by_key` takes the last.)
    let top_playlist = counts.iter().rev().max_by_key(|(_, count)| *count).map(|(name, _)| name.clone());
    let hours = |ms: u64| (ms as f64 / 360_000.0).floor() / 10.0;
    Figures {
        top_artist: artist.map(|(name, _, art)| (name, art)),
        top_song: song,
        top_album: album,
        top_playlist,
        hours_month: hours(ms_month),
        songs_month,
        streak_days,
        // (Days by UTC: as a date, it is the same wherever the listener is.)
        listening_since: plays.iter().map(|p| p.at).min().map(|at| (at / 86_400) as i64),
        hours_total: hours(ms_total),
    }
}

/// At most `MOST_CHARS` characters, as Discord takes them.
fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= MOST_CHARS { s.to_owned() } else { format!("{}…", s.chars().take(MOST_CHARS - 1).collect::<String>().trim_end()) }
}

/// What is sent for the widget: the listener's noobify name, and the figures they show
/// (`shown` says which of `ITEMS`), within Discord's limits. Covers only from the web
/// (Discord shows nothing from this PC).
fn profile(f: &Figures, shown: impl Fn(&str) -> bool, name: &str) -> Value {
    let mut words = Vec::new();
    let mut covers = Vec::new();
    let both = |name: &str, by: &str| if by.is_empty() { name.to_owned() } else { format!("{name} · {by}") };
    let mut cover = |item: &str, art: &Option<String>| {
        if let Some(url) = art.as_deref().filter(|u| u.starts_with("https://") && u.len() <= 1000 && shown(item)) {
            covers.push(json!({"type": 3, "name": format!("{item}_cover"), "value": {"url": url}}));
        }
    };
    let mut word = |item: &str, value: Value| {
        if shown(item) {
            let value = match value {
                Value::String(s) => json!(short(&s)),
                v => v,
            };
            words.push(json!({"type": if value.is_string() { 1 } else { 2 }, "name": item, "value": value}));
        }
    };
    if let Some((artist, art)) = &f.top_artist {
        word("top_artist", json!(artist));
        cover("top_artist", art);
    }
    if let Some((song, by, art)) = &f.top_song {
        word("top_song", json!(both(song, by)));
        cover("top_song", art);
    }
    if let Some((album, by, art)) = &f.top_album {
        word("top_album", json!(both(album, by)));
        cover("top_album", art);
    }
    word("hours_month", json!(f.hours_month));
    word("songs_month", json!(f.songs_month));
    word("streak_days", json!(f.streak_days));
    if let Some(day) = f.listening_since {
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let (y, m, _) = crate::stats::civil(day);
        word("listening_since", json!(format!("{} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])));
    }
    if let Some(list) = &f.top_playlist {
        word("top_playlist", json!(list));
    }
    let mut data = json!({"primary": {"playtime_hours": f.hours_total}, "dynamic": words});
    // The covers last, and the first to go when it would be too big (never with a
    // cover's usual address, but an address can be long).
    for c in covers {
        let list = data["dynamic"].as_array_mut().expect("a list");
        list.push(c);
        if data.to_string().len() > MOST_BYTES {
            data["dynamic"].as_array_mut().expect("a list").pop();
        }
    }
    json!({"username": short(name), "data": data})
}

/// Whether figures that are `now` (as sent) go: always when connecting, else once they
/// changed and six hours went by since the last (or a change in what is shown asked).
fn due(linked: &Linked, now: &str, at: u64, connecting: bool) -> bool {
    connecting || (linked.sent != now && (linked.sent_at == 0 || at >= linked.sent_at.saturating_add(EVERY)))
}

/// The figures as they are now, to send.
fn current() -> Value {
    let cfg = crate::config::load();
    let name = match crate::along::my_name() {
        n if n != "A friend" => n,
        _ if !cfg.profile_name.trim().is_empty() => cfg.profile_name.trim().to_owned(),
        _ => "noobify listener".to_owned(),
    };
    let lists: Vec<(u64, String)> = crate::played_lately()
        .into_iter()
        .filter_map(|(at, heard)| heard.from.filter(|f| matches!(f.kind, crate::Kind::Playlist | crate::Kind::YtList)).map(|f| (at, f.card.name)))
        .collect();
    let today = crate::stats::day_of(now_secs());
    let hidden = cfg.discord_link.hidden;
    profile(&figures(&crate::stats::load(), &lists, today), |item| !hidden.iter().any(|h| h == item), &name)
}

/// The profile id Discord knows this noobify by: made the first time.
fn own_id() -> String {
    let id = crate::config::load().discord_link.id;
    if !id.is_empty() {
        return id;
    }
    let made = new_state();
    crate::config::update(move |c| {
        if c.discord_link.id.is_empty() {
            c.discord_link.id = made;
        }
    });
    crate::config::load().discord_link.id
}

/// Sends the figures when they are due (see `due`). Whatever went wrong is said in
/// Settings; a connection Discord took back is forgotten here too.
fn push(connecting: bool) {
    let _one = crate::lock(&WORK);
    let Some(t) = Tokens::kept() else { return };
    let cfg = crate::config::load();
    let figures = current();
    let sent = figures.to_string();
    let now = now_secs();
    if !due(&cfg.discord_link, &sent, now, connecting) {
        return;
    }
    let was = t.refresh.clone();
    match ask(&Net, &crate::along::site(), "widget", t.clone(), &json!({"id": own_id(), "profile": figures}), now) {
        Ok(fresh) => {
            if fresh != t {
                fresh.keep(&was);
            }
            crate::config::update(move |c| {
                if c.discord_refresh == fresh.refresh {
                    (c.discord_link.sent, c.discord_link.sent_at) = (sent, now);
                }
            });
            if connecting || matches!(status(), Status::Failed(_)) {
                set_status(Status::Idle);
            }
        }
        Err(Trouble::Revoked) => {
            crate::trace("discord widget: Discord took the connection back");
            forget(&was);
            set_status(Status::Failed(REVOKED));
        }
        Err(why) => {
            crate::trace(&format!("discord widget: couldn't send the figures ({why:?})"));
            if connecting {
                set_status(Status::Failed(why.words()));
            }
        }
    }
}

/// Forgets the connection, unless it was replaced meanwhile. The profile id and what
/// is shown stay, for connecting again.
fn forget(refresh: &str) {
    let was = refresh.to_owned();
    crate::config::update(move |c| {
        if c.discord_refresh == was {
            (c.discord_access, c.discord_refresh) = (String::new(), String::new());
            c.discord_link = Linked { id: std::mem::take(&mut c.discord_link.id), hidden: std::mem::take(&mut c.discord_link.hidden), ..Linked::default() };
        }
    });
}

/// Whether the widget is offered. Only in a developer build until Discord's side is set
/// up (the game claimed, its widget made, the relay's secrets put): before that,
/// Connect could only fail. Make it `true` then.
pub const READY: bool = cfg!(feature = "dev");

/// Keeps the widget up to date while noobify runs (once at start).
pub fn start() {
    if !READY {
        return;
    }
    std::thread::spawn(|| {
        // The name and the rest settle first.
        std::thread::sleep(Duration::from_secs(60));
        loop {
            push(false);
            std::thread::sleep(Duration::from_secs(10 * 60));
        }
    });
}

// ---- Connecting ----

/// A random `state` for a Connect (the relay passes it on, and Discord hands it back
/// along with the code, so only a code for a Connect started here is taken), or a
/// profile id.
fn new_state() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).expect("the system's random numbers");
    bytes.iter().map(|b| LETTERS[(b & 63) as usize] as char).collect()
}

/// Starts connecting: Discord's sign-in, in the browser.
pub fn connect() {
    let state = new_state();
    let url = format!("{}/discord/connect?state={state}", crate::along::site());
    *crate::lock(&PENDING) = Some((state, Instant::now()));
    set_status(Status::Waiting);
    crate::remote::open_url(&url);
}

/// Whether `state` is the pending Connect's (taken, so it answers once).
fn take_state(pending: &mut Option<(String, Instant)>, state: &str, now: Instant) -> Result<(), &'static str> {
    match pending.take() {
        Some((made, at)) if made == state && now.duration_since(at) < WAITS => Ok(()),
        Some((made, _)) if made == state => Err(EXPIRED),
        // (Another's state leaves the one pending as it was.)
        other => {
            *pending = other;
            Err(STRANGER)
        }
    }
}

/// What a `noobify://discord` link says.
#[derive(PartialEq, Debug)]
enum Heard {
    /// Connect (from the relay's page, when the sign-in started on Discord's side).
    Connect,
    /// Discord's code for the Connect whose state it is.
    Code { code: String, state: String },
    /// The listener said no on Discord (or it failed there).
    Refused { state: String, denied: bool },
}

fn parse(link: &str) -> Option<Heard> {
    let rest = link.strip_prefix("noobify://discord")?.trim_start_matches('/');
    let query = rest.strip_prefix('?').unwrap_or(rest);
    let part = |key: &str| query.split('&').find_map(|p| p.strip_prefix(key)?.strip_prefix('=')).map(str::to_owned);
    let fits = |s: &str, most: usize| !s.is_empty() && s.len() <= most && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let state = part("state").filter(|s| fits(s, 64));
    if let Some(error) = part("error") {
        return Some(Heard::Refused { state: state?, denied: error == "access_denied" });
    }
    match (part("code"), state) {
        (Some(code), Some(state)) if fits(&code, 128) => Some(Heard::Code { code, state }),
        (None, None) if query.split('&').any(|p| p == "connect") => Some(Heard::Connect),
        _ => None,
    }
}

/// Carries out a `noobify://discord` link (see `link::open`).
pub fn open(link: &str) {
    match parse(link) {
        Some(Heard::Connect) => connect(),
        Some(Heard::Code { code, state }) => match take_state(&mut crate::lock(&PENDING), &state, Instant::now()) {
            Ok(()) => {
                set_status(Status::Working);
                std::thread::spawn(move || finish(&code));
            }
            Err(why) => set_status(Status::Failed(why)),
        },
        Some(Heard::Refused { state, denied }) => {
            let mut pending = crate::lock(&PENDING);
            if pending.as_ref().is_some_and(|(made, _)| *made == state) {
                *pending = None;
                drop(pending);
                set_status(Status::Failed(if denied { DENIED } else { REFUSED }));
            }
        }
        None => {}
    }
}

/// Discord's code traded for the tokens, the name it is for kept, and the first
/// figures sent.
fn finish(code: &str) {
    let got = {
        let _one = crate::lock(&WORK);
        trade(&Net, &crate::along::site(), code, now_secs())
    };
    match got {
        Ok((t, user)) => {
            crate::config::update(move |c| {
                (c.discord_access, c.discord_refresh) = (t.access, t.refresh);
                (c.discord_link.user, c.discord_link.expires, c.discord_link.sent, c.discord_link.sent_at) = (user, t.expires, String::new(), 0);
            });
            push(true);
        }
        Err(why) => {
            crate::trace(&format!("discord widget: couldn't connect ({why:?})"));
            set_status(Status::Failed(why.words()));
        }
    }
}

/// The tokens for `code`, and the Discord name they are for.
fn trade(web: &dyn Web, site: &str, code: &str, now: u64) -> Result<(Tokens, String), Trouble> {
    let t = traded(web.post(&format!("{site}/discord/token"), &json!({"code": code})), now)?;
    let user = match web.get(&format!("{API}/users/@me"), &t.access) {
        Ok((200, v)) => v["global_name"].as_str().or(v["username"].as_str()).map(|n| crate::along::clean(n, 40)).unwrap_or_default(),
        _ => String::new(),
    };
    Ok((t, user))
}

/// Disconnects: forgotten here at once; then, if it can be, the widget is taken off
/// the profile and the sign-in given back to Discord.
pub fn disconnect() {
    let Some(t) = Tokens::kept() else { return };
    let id = crate::config::load().discord_link.id;
    forget(&t.refresh);
    *crate::lock(&PENDING) = None;
    set_status(Status::Idle);
    std::thread::spawn(move || {
        let _one = crate::lock(&WORK);
        let site = crate::along::site();
        // (Refreshed for it, the newer token is the one to give back.)
        let t = if id.is_empty() { t } else { ask(&Net, &site, "widget/remove", t.clone(), &json!({"id": id}), now_secs()).unwrap_or(t) };
        let _ = Net.post(&format!("{site}/discord/revoke"), &json!({"token": t.refresh}));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The relay and Discord, as a test has them answer: by the end of the address, in
    /// order; and what was asked.
    struct Fake {
        answers: RefCell<Vec<(&'static str, u16, Value)>>,
        asked: RefCell<Vec<(String, String, Value)>>,
    }

    impl Fake {
        fn new(answers: Vec<(&'static str, u16, Value)>) -> Self {
            Self { answers: RefCell::new(answers), asked: RefCell::new(Vec::new()) }
        }
        fn answer(&self, url: &str, bearer: &str, body: &Value) -> Answer {
            self.asked.borrow_mut().push((url.to_owned(), bearer.to_owned(), body.clone()));
            let mut answers = self.answers.borrow_mut();
            let at = answers.iter().position(|(end, _, _)| url.ends_with(end)).ok_or_else(|| format!("nothing answers {url}"))?;
            let (_, status, v) = answers.remove(at);
            if status == 0 { Err("offline".into()) } else { Ok((status, v)) }
        }
    }

    impl Web for Fake {
        fn post(&self, url: &str, body: &Value) -> Answer {
            self.answer(url, "", body)
        }
        fn get(&self, url: &str, bearer: &str) -> Answer {
            self.answer(url, bearer, &Value::Null)
        }
    }

    const SITE: &str = "https://relay.example";

    fn tokens(access: &str, expires: u64) -> Tokens {
        Tokens { access: access.into(), refresh: "fake-refresh-1".into(), expires }
    }

    fn new_tokens() -> Value {
        json!({"access_token": "fake-access-2", "refresh_token": "fake-refresh-2", "expires_in": 604800, "token_type": "Bearer"})
    }

    fn send(web: &Fake, t: Tokens) -> Result<Tokens, Trouble> {
        ask(web, SITE, "widget", t, &json!({"id": "profile-id", "profile": {"data": {}}}), 1_000)
    }

    #[test]
    fn a_fresh_token_is_used_as_it_is() {
        let web = Fake::new(vec![("/discord/widget", 200, json!({}))]);
        assert_eq!(send(&web, tokens("fake-access-1", 10_000)).unwrap(), tokens("fake-access-1", 10_000));
        let asked = web.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].0, format!("{SITE}/discord/widget"));
        assert_eq!(asked[0].2, json!({"id": "profile-id", "profile": {"data": {}}, "access_token": "fake-access-1"}));
    }

    #[test]
    fn a_stale_token_is_refreshed_first() {
        let web = Fake::new(vec![("/discord/refresh", 200, new_tokens()), ("/discord/widget", 200, json!({}))]);
        let t = send(&web, tokens("fake-access-1", 1_030)).unwrap();
        assert_eq!(t, Tokens { access: "fake-access-2".into(), refresh: "fake-refresh-2".into(), expires: 1_000 + 604_800 });
        let asked = web.asked.borrow();
        assert_eq!(asked[0].2, json!({"refresh_token": "fake-refresh-1"}));
        assert_eq!(asked[1].2["access_token"], "fake-access-2");
    }

    #[test]
    fn a_token_discord_turns_down_is_refreshed_once() {
        let web = Fake::new(vec![("/discord/widget", 401, json!({"error": "revoked"})), ("/discord/refresh", 200, new_tokens()), ("/discord/widget", 200, json!({}))]);
        assert_eq!(send(&web, tokens("fake-access-1", 10_000)).unwrap().access, "fake-access-2");
        // Turned down again with the new one: taken back.
        let web = Fake::new(vec![("/discord/widget", 401, json!({})), ("/discord/refresh", 200, new_tokens()), ("/discord/widget", 401, json!({}))]);
        assert_eq!(send(&web, tokens("fake-access-1", 10_000)), Err(Trouble::Revoked));
    }

    #[test]
    fn a_refresh_token_taken_back_disconnects_and_a_failing_relay_does_not() {
        for error in ["revoked", "expired"] {
            let web = Fake::new(vec![("/discord/refresh", 400, json!({"error": error}))]);
            assert_eq!(send(&web, tokens("fake-access-1", 0)), Err(Trouble::Revoked));
        }
        for status in [502, 0] {
            let web = Fake::new(vec![("/discord/refresh", status, json!({"error": "failed"}))]);
            assert_eq!(send(&web, tokens("fake-access-1", 0)), Err(Trouble::Offline));
        }
        // An answer without tokens is no answer.
        let web = Fake::new(vec![("/discord/refresh", 200, json!({"access_token": "fake-access-2"}))]);
        assert_eq!(send(&web, tokens("fake-access-1", 0)), Err(Trouble::Offline));
        // Discord down, or saying no to the figures.
        let web = Fake::new(vec![("/discord/widget", 503, Value::Null)]);
        assert_eq!(send(&web, tokens("fake-access-1", 10_000)), Err(Trouble::Offline));
        let web = Fake::new(vec![("/discord/widget", 400, json!({"error": "refused"}))]);
        assert_eq!(send(&web, tokens("fake-access-1", 10_000)), Err(Trouble::Refused));
    }

    #[test]
    fn a_code_is_traded_and_the_name_looked_up() {
        let web = Fake::new(vec![("/discord/token", 200, new_tokens()), ("/users/@me", 200, json!({"username": "kim_l", "global_name": "Kim"}))]);
        let (t, user) = trade(&web, SITE, "fake-code", 1_000).unwrap();
        assert_eq!((t.access.as_str(), user.as_str()), ("fake-access-2", "Kim"));
        assert_eq!(web.asked.borrow()[0].2, json!({"code": "fake-code"}));
        assert_eq!(web.asked.borrow()[1].1, "fake-access-2");
        // No display name: the user name.
        let web = Fake::new(vec![("/discord/token", 200, new_tokens()), ("/users/@me", 200, json!({"username": "kim_l", "global_name": null}))]);
        assert_eq!(trade(&web, SITE, "fake-code", 1_000).unwrap().1, "kim_l");
        // A code that ran out says so, plainly.
        let web = Fake::new(vec![("/discord/token", 400, json!({"error": "expired"}))]);
        assert_eq!(trade(&web, SITE, "fake-code", 1_000).map(|_| ()), Err(Trouble::Expired));
        for why in [Trouble::Revoked, Trouble::Expired, Trouble::Offline, Trouble::Refused] {
            assert!(!why.words().contains('{'), "words, never an answer's JSON");
        }
    }

    #[test]
    fn only_the_state_made_here_is_taken_and_only_once() {
        let at = Instant::now();
        let mut pending = Some(("state-made-here-0123".to_owned(), at));
        assert_eq!(take_state(&mut pending, "someone-elses-state-01", at), Err(STRANGER));
        assert!(pending.is_some(), "another's link leaves the Connect waiting");
        assert_eq!(take_state(&mut pending, "state-made-here-0123", at + Duration::from_secs(30)), Ok(()));
        assert_eq!(take_state(&mut pending, "state-made-here-0123", at + Duration::from_secs(31)), Err(STRANGER));
        let mut pending = Some(("state-made-here-0123".to_owned(), at));
        assert_eq!(take_state(&mut pending, "state-made-here-0123", at + WAITS), Err(EXPIRED));
        assert_eq!(take_state(&mut None, "state-made-here-0123", at), Err(STRANGER));
        let (a, b) = (new_state(), new_state());
        assert!(a != b && a.len() == 32 && parse(&format!("noobify://discord?code=abcdefgh&state={a}")).is_some());
    }

    #[test]
    fn discord_links_say_what_they_say_and_nothing_else() {
        let code = |code: &str, state: &str| Some(Heard::Code { code: code.into(), state: state.into() });
        assert_eq!(parse("noobify://discord?code=Abc123_-xyz&state=st4te-of-the-art_0"), code("Abc123_-xyz", "st4te-of-the-art_0"));
        assert_eq!(parse("noobify://discord/?state=st4te-of-the-art_0&code=Abc123"), code("Abc123", "st4te-of-the-art_0"));
        assert_eq!(parse("noobify://discord?connect"), Some(Heard::Connect));
        assert_eq!(parse("noobify://discord?error=access_denied&state=st4te"), Some(Heard::Refused { state: "st4te".into(), denied: true }));
        assert_eq!(parse("noobify://discord?error=failed&state=st4te"), Some(Heard::Refused { state: "st4te".into(), denied: false }));
        for not in [
            "noobify://discord?code=abc",
            "noobify://discord?state=abc",
            "noobify://discord?code=a%22b&state=st4te",
            "noobify://discord?code=abc&state=a b",
            "noobify://discord?error=access_denied",
            "noobify://discord?connect&code=abc",
            "noobify://discordx?connect",
            "noobify://play?code=abc&state=def",
            "noobify://discord",
        ] {
            assert_eq!(parse(not), None, "{not}");
        }
        assert_eq!(parse(&format!("noobify://discord?code={}&state=st4te", "a".repeat(129))), None);
    }

    /// A listen at noon (UTC) of a day, so it falls on that day in any time zone.
    fn play(y: i64, m: u32, d: u32, minutes: u32, name: &str, artist: &str) -> Play {
        let at = crate::stats::from_civil(y, m, d) as u64 * 86_400 + 12 * 3600;
        Play { at, ms: minutes * 60_000, dur: minutes * 60_000, name: name.into(), artist: artist.into(), album: format!("{artist} LP"), art: Some(format!("https://i.scdn.co/image/{name}")), ..Default::default() }
    }

    fn at(y: i64, m: u32, d: u32) -> u64 {
        play(y, m, d, 0, "", "").at
    }

    #[test]
    fn the_figures_add_up() {
        let plays = [
            play(2025, 3, 2, 4, "Old", "Someone"),
            play(2026, 10, 10, 600, "Long Set", "DJ"),
            play(2026, 11, 13, 4, "Groove", "Ana"),
            play(2026, 11, 14, 4, "Groove", "Ana"),
            play(2026, 11, 14, 5, "Other", "Bo"),
            play(2026, 11, 15, 4, "Groove", "Ana"),
        ];
        let lists = [(at(2026, 11, 15), "Late Night".to_owned()), (at(2026, 11, 14), "Gym".to_owned()), (at(2026, 11, 13), "Gym".to_owned()), (at(2026, 9, 1), "Long Ago".to_owned())];
        let today = crate::stats::day_of(at(2026, 11, 15));
        let f = figures(&plays, &lists, today);
        assert_eq!(f.top_artist, Some(("Ana".into(), Some("https://i.scdn.co/image/Groove".into()))));
        assert_eq!(f.top_song, Some(("Groove".into(), "Ana".into(), Some("https://i.scdn.co/image/Groove".into()))));
        assert_eq!(f.top_album.as_ref().map(|a| a.0.as_str()), Some("Ana LP"));
        assert_eq!(f.top_playlist.as_deref(), Some("Gym"));
        assert_eq!((f.hours_month, f.songs_month, f.streak_days), (0.2, 4, 3));
        assert_eq!(f.listening_since, Some(crate::stats::from_civil(2025, 3, 2)));
        assert_eq!(f.hours_total, 10.3);
        // A day off ends the streak; the day after, today not yet listened, it holds.
        assert_eq!(figures(&plays, &lists, today + 1).streak_days, 3);
        assert_eq!(figures(&plays, &lists, today + 2).streak_days, 0);
        // A new month starts from nothing.
        let december = figures(&plays, &lists, crate::stats::day_of(at(2026, 12, 1)));
        assert_eq!((december.hours_month, december.songs_month), (0.0, 0));
        assert_eq!(figures(&[], &[], today), Figures::default());
    }

    fn sample() -> Figures {
        Figures {
            top_artist: Some(("Ana".into(), Some("https://i.scdn.co/image/a".into()))),
            top_song: Some(("Groove".into(), "Ana".into(), Some("https://i.ytimg.com/vi/x/hqdefault.jpg".into()))),
            top_album: Some(("Ana LP".into(), "Ana".into(), Some("C:/Music/cover.jpg".into()))),
            top_playlist: Some("Gym".into()),
            hours_month: 12.5,
            songs_month: 240,
            streak_days: 5,
            listening_since: Some(crate::stats::from_civil(2025, 3, 2)),
            hours_total: 321.4,
        }
    }

    #[test]
    fn what_is_sent_for_the_widget() {
        let hidden = Linked::default().hidden;
        let p = profile(&sample(), |item| !hidden.iter().any(|h| h == item), "Kim");
        assert_eq!(
            p,
            json!({"username": "Kim", "data": {"primary": {"playtime_hours": 321.4}, "dynamic": [
                {"type": 1, "name": "top_artist", "value": "Ana"},
                {"type": 1, "name": "top_song", "value": "Groove · Ana"},
                {"type": 1, "name": "top_album", "value": "Ana LP · Ana"},
                {"type": 2, "name": "hours_month", "value": 12.5},
                {"type": 2, "name": "songs_month", "value": 240},
                {"type": 2, "name": "streak_days", "value": 5},
                {"type": 1, "name": "listening_since", "value": "March 2025"},
                {"type": 3, "name": "top_artist_cover", "value": {"url": "https://i.scdn.co/image/a"}},
                {"type": 3, "name": "top_song_cover", "value": {"url": "https://i.ytimg.com/vi/x/hqdefault.jpg"}},
            ]}}),
            "the top playlist only when asked; a cover from this PC never"
        );
        // What is hidden goes, its cover with it.
        let p = profile(&sample(), |item| item != "top_song" && item != "streak_days", "Kim");
        let names: Vec<&str> = p["data"]["dynamic"].as_array().unwrap().iter().map(|d| d["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["top_artist", "top_album", "hours_month", "songs_month", "listening_since", "top_playlist", "top_artist_cover"]);
        // Every name a field can have is one Settings lists, or a cover of one.
        for name in names {
            assert!(ITEMS.iter().any(|(key, _)| name == *key || name.strip_suffix("_cover") == Some(key)), "{name}");
        }
    }

    #[test]
    fn the_widget_keeps_to_discords_limits() {
        let long = "x".repeat(300);
        let f = Figures { top_artist: Some((long.clone(), Some(format!("https://e.com/{}", "y".repeat(900))))), top_song: Some((long.clone(), long.clone(), None)), top_playlist: Some(long.clone()), ..sample() };
        let p = profile(&f, |_| true, &long);
        assert!(p["data"].to_string().len() <= MOST_BYTES);
        assert!(p["data"]["dynamic"].as_array().unwrap().len() <= 30);
        for d in p["data"]["dynamic"].as_array().unwrap() {
            if let Some(s) = d["value"].as_str() {
                assert!(s.chars().count() <= MOST_CHARS, "{s}");
            }
        }
        assert_eq!(p["username"].as_str().unwrap().chars().count(), MOST_CHARS);
    }

    #[test]
    fn settings_say_it_plainly() {
        assert_eq!(words(Some("Kim"), &Status::Idle), "Connected as Kim.");
        assert_eq!(words(Some("Kim"), &Status::Failed(OFFLINE)), format!("Connected as Kim. {OFFLINE}"));
        assert_eq!(words(None, &Status::Failed(DENIED)), DENIED);
        assert_eq!(words(None, &Status::Idle), "Show your listening stats on your Discord profile.");
        assert!(words(None, &Status::Waiting).contains("browser"));
    }

    #[test]
    fn the_figures_go_when_connecting_else_when_changed_and_six_hours_on() {
        let linked = Linked { sent: "a".into(), sent_at: 1_000, ..Linked::default() };
        assert!(due(&linked, "a", 1_001, true));
        assert!(!due(&linked, "a", 1_000 + EVERY * 10, false), "unchanged: not again");
        assert!(!due(&linked, "b", 1_000 + EVERY - 1, false), "changed, but too soon");
        assert!(due(&linked, "b", 1_000 + EVERY, false));
        assert!(due(&Linked::default(), "b", 5, false), "never sent, or what is shown changed");
    }
}
