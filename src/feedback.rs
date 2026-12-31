//! The feedback form: a bug, a wish or a word for noobify's developer, sent to
//! noobify.xyz's `/api/feedback` (relay/src/feedback.js) only when its writer clicks
//! Send, never by itself.
//!
//! What goes is what the form shows: the kind, the message, a way to reply if they
//! give one, and, only when they tick the box, technical details that are shown in
//! full above the box before anything is sent (see `diagnostics`). Those details say
//! which noobify, which Windows and the last thing that went wrong, scrubbed of
//! home-folder names, tokens and webhooks as the server scrubs them (`scrub`): never a
//! song, a playlist or a file of the listener's.

use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The longest message, contact and details the server takes, in characters, and the
/// longest ask, in bytes (relay/src/feedback.js holds to the same).
pub const MESSAGE_MAX: usize = 2000;
pub const CONTACT_MAX: usize = 120;
pub const DIAGNOSTICS_MAX: usize = 1500;
pub const BODY_MAX: usize = 4096;
/// How long a send may take before it is given up on.
const PATIENCE: Duration = Duration::from_secs(10);
/// The longest error line the details carry, before scrubbing.
const ERROR_MAX: usize = 500;

/// What a report is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Bug,
    Feature,
    Feedback,
}

impl Category {
    pub const ALL: [Category; 3] = [Category::Bug, Category::Feature, Category::Feedback];

    /// As the server knows it.
    pub fn key(self) -> &'static str {
        match self {
            Category::Bug => "bug",
            Category::Feature => "feature",
            Category::Feedback => "feedback",
        }
    }

    /// As the form shows it.
    pub fn label(self) -> &'static str {
        match self {
            Category::Bug => "Bug report",
            Category::Feature => "Feature request",
            Category::Feedback => "Feedback",
        }
    }
}

/// Characters as the server counts them (code points).
pub fn chars(text: &str) -> usize {
    text.chars().count()
}

// ---- Scrubbing, as relay/src/feedback.js's `scrub` does, in the same order.

/// `text` without what has no business in a report: a home folder's user name
/// (`C:\Users\<name>`, `/Users/<name>`, `/home/<name>`), a Discord webhook's address, a
/// Bearer token, and any run of 32 or more token-like characters.
pub fn scrub(text: &str) -> String {
    let t = replaced(text, windows_home, "[user]");
    let t = replaced(&t, unix_home, "[user]");
    let t = replaced(&t, webhook, "[removed webhook]");
    let t = replaced(&t, bearer, "Bearer [removed]");
    replaced(&t, token_run, "[removed]")
}

/// `scrub`, and before it what an error's own words may tell of a person or their network:
/// a signed token (a JWT), an email address, and a private network's address. For words
/// noobify wrote, not the listener's: an address given for a reply is theirs to give.
pub fn scrub_strictly(text: &str) -> String {
    // (First: `scrub` could take a token's longest part alone, and leave the others.)
    let t = replaced(text, signed_token, "[removed]");
    let t = replaced(&t, email, "[email]");
    scrub(&replaced(&t, private_address, "[address]"))
}

/// `text` with every match of `at` put as `with`, left to right, none overlapping. `at`
/// says, for a match starting at a character, where the part kept ends and where the
/// match ends.
fn replaced(text: &str, at: fn(&[char], usize) -> Option<(usize, usize)>, with: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        match at(&c, i) {
            Some((kept, end)) => {
                out.extend(&c[i..kept]);
                out.push_str(with);
                i = end;
            }
            None => {
                out.push(c[i]);
                i += 1;
            }
        }
    }
    out
}

fn slash(c: char) -> bool {
    c == '\\' || c == '/'
}

/// Whether the characters from `i` spell `word`, in any case.
fn spells(c: &[char], i: usize, word: &str) -> bool {
    let n = word.chars().count();
    c.get(i..i + n).is_some_and(|s| s.iter().zip(word.chars()).all(|(a, b)| a.eq_ignore_ascii_case(&b)))
}

/// From `i`, past every character `keep` takes.
fn past(c: &[char], mut i: usize, keep: impl Fn(char) -> bool) -> usize {
    while i < c.len() && keep(c[i]) {
        i += 1;
    }
    i
}

/// `C:\Users\<name>` (any drive, either slash, any case): `[A-Za-z]:[\\/]+Users[\\/]+[^\\/\s]+`.
fn windows_home(c: &[char], i: usize) -> Option<(usize, usize)> {
    if !(c[i].is_ascii_alphabetic() && c.get(i + 1) == Some(&':')) {
        return None;
    }
    let j = past(c, i + 2, slash);
    if j == i + 2 || !spells(c, j, "users") {
        return None;
    }
    let kept = past(c, j + 5, slash);
    if kept == j + 5 {
        return None;
    }
    let end = past(c, kept, |ch| !slash(ch) && !ch.is_whitespace());
    (end > kept).then_some((kept, end))
}

/// `/Users/<name>` or `/home/<name>`: `/(Users|home)/[^/\s]+`.
fn unix_home(c: &[char], i: usize) -> Option<(usize, usize)> {
    let starts = |word: &str| c.get(i..i + word.len()).is_some_and(|s| s.iter().copied().eq(word.chars()));
    let kept = i + ["/Users/", "/home/"].into_iter().find(|w| starts(w))?.len();
    let end = past(c, kept, |ch| ch != '/' && !ch.is_whitespace());
    (end > kept).then_some((kept, end))
}

/// A Discord webhook's address, any case:
/// `https?://([\w-]+\.)*discord(app)?\.com/api/(v\d+/)?webhooks/\S*`.
fn webhook(c: &[char], i: usize) -> Option<(usize, usize)> {
    if !spells(c, i, "http") {
        return None;
    }
    let mut j = i + 4;
    if c.get(j).is_some_and(|ch| ch.eq_ignore_ascii_case(&'s')) {
        j += 1;
    }
    if !spells(c, j, "://") {
        return None;
    }
    let host_from = j + 3;
    let host_to = past(c, host_from, |ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '.');
    let host: String = c[host_from..host_to].iter().collect::<String>().to_ascii_lowercase();
    let labels = host.strip_suffix("discord.com").or_else(|| host.strip_suffix("discordapp.com"))?;
    // Before discord.com: nothing, or whole names each ending in a dot.
    if !labels.is_empty() && !(labels.ends_with('.') && labels[..labels.len() - 1].split('.').all(|l| !l.is_empty())) {
        return None;
    }
    let mut j = host_to;
    if !spells(c, j, "/api/") {
        return None;
    }
    j += 5;
    if c.get(j).is_some_and(|ch| ch.eq_ignore_ascii_case(&'v')) {
        let digits = past(c, j + 1, |ch| ch.is_ascii_digit());
        if digits > j + 1 && c.get(digits) == Some(&'/') {
            j = digits + 1;
        }
    }
    if !spells(c, j, "webhooks/") {
        return None;
    }
    Some((i, past(c, j + 9, |ch| !ch.is_whitespace())))
}

fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `\bBearer\s+\S+`, any case.
fn bearer(c: &[char], i: usize) -> Option<(usize, usize)> {
    if (i > 0 && word_char(c[i - 1])) || !spells(c, i, "bearer") {
        return None;
    }
    let gap = past(c, i + 6, char::is_whitespace);
    if gap == i + 6 {
        return None;
    }
    let end = past(c, gap, |ch| !ch.is_whitespace());
    (end > gap).then_some((i, end))
}

/// A run of 32 or more of `[A-Za-z0-9_\-+=]`, as a token is.
fn token_run(c: &[char], i: usize) -> Option<(usize, usize)> {
    let tokenish = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '=');
    // (Only from a run's start: a match is always a whole run.)
    if i > 0 && tokenish(c[i - 1]) {
        return None;
    }
    let end = past(c, i, tokenish);
    (end - i >= 32).then_some((i, end))
}

/// A JWT, whatever the length of its parts: `eyJ` (how `{"` is written in one) and all the
/// parts after it, `eyJ[\w-]*(\.[\w-]*)+`.
fn signed_token(c: &[char], i: usize) -> Option<(usize, usize)> {
    let part = |ch: char| word_char(ch) || ch == '-' || ch == '=';
    if (i > 0 && c[i - 1].is_ascii_alphanumeric()) || c.get(i..i + 3) != Some(['e', 'y', 'J'].as_slice()) {
        return None;
    }
    let first = past(c, i, part);
    let end = past(c, first, |ch| part(ch) || ch == '.');
    (end > first + 1).then_some((i, end))
}

/// An email address: a name, `@`, and a host with a dot and a word in it (so not
/// `egui@0.37.0`), or an IPv4 address.
fn email(c: &[char], i: usize) -> Option<(usize, usize)> {
    let name = |ch: char| ch.is_alphanumeric() || matches!(ch, '.' | '_' | '%' | '+' | '-');
    // (Only from a name's start. An apostrophe is part of one within it: "o'brien".)
    if !name(c[i]) || (i > 0 && (name(c[i - 1]) || (c[i - 1] == '\'' && i > 1 && name(c[i - 2])))) {
        return None;
    }
    let mut at = past(c, i, name);
    while c.get(at) == Some(&'\'') && c.get(at + 1).is_some_and(|&ch| name(ch)) {
        at = past(c, at + 1, name);
    }
    if c.get(at) != Some(&'@') {
        return None;
    }
    let mut end = past(c, at + 1, |ch| ch.is_alphanumeric() || ch == '.' || ch == '-');
    // (A sentence's full stop is not the host's.)
    while end > at + 1 && matches!(c[end - 1], '.' | '-') {
        end -= 1;
    }
    let host: String = c[at + 1..end].iter().collect();
    let word = |label: &str| label.starts_with("xn--") || (label.chars().count() >= 2 && label.chars().all(char::is_alphabetic));
    (host.split('.').skip(1).any(word) || host.parse::<std::net::Ipv4Addr>().is_ok()).then_some((i, end))
}

/// An IPv4 address no one outside a home, a Tailscale network or a cable has (10/8,
/// 172.16/12, 192.168/16, 100.64/10, 169.254/16), with its port. Not any address: a
/// version ("0.5.8.1") looks like one.
fn private_address(c: &[char], i: usize) -> Option<(usize, usize)> {
    let digit = |at: usize| c.get(at).is_some_and(char::is_ascii_digit);
    if !digit(i) || (i > 0 && digit(i - 1)) || (i > 1 && c[i - 1] == '.' && digit(i - 2)) {
        return None;
    }
    let end = past(c, i, |ch| ch.is_ascii_digit() || ch == '.');
    // (A sentence's full stop is not the address'.)
    let end = if c[end - 1] == '.' { end - 1 } else { end };
    let ip: std::net::Ipv4Addr = c[i..end].iter().collect::<String>().parse().ok()?;
    let [a, b, ..] = ip.octets();
    if !(ip.is_private() || ip.is_link_local() || a == 100 && b & 0xc0 == 64) {
        return None;
    }
    let port = if c.get(end) == Some(&':') { past(c, end + 1, |ch| ch.is_ascii_digit()) } else { end };
    Some((i, if port > end + 1 { port } else { end }))
}

/// At most `max` characters of `text`, cut with "…" (none at all, not even that, for 0).
pub fn clamp(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if chars(text) <= max {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(max.saturating_sub(1)).collect();
    cut.push('…');
    cut
}

// ---- The technical details.

/// The last thing that went wrong, as a report from Settings may carry it (see `note`).
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// Keeps `error` as the last thing that went wrong, in memory alone, for a report's
/// details.
pub fn note(error: &str) {
    let error = error.trim();
    if error.is_empty() {
        return;
    }
    let mut last = LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner());
    if last.as_deref() != Some(error) {
        *last = Some(error.to_owned());
    }
}

fn last_error() -> Option<String> {
    LAST_ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What the details say, gathered.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub version: String,
    pub os: String,
    pub theme: String,
    pub work_offline: bool,
    pub error: Option<String>,
}

/// A Mac's line of the details: its version of macOS, as the system's own
/// SystemVersion.plist gives it (`plist`; read, nothing is run for it), else macOS alone.
fn mac_line(plist: Option<&str>, arch: &str) -> String {
    let version = plist.and_then(|p| {
        let after = &p[p.find("<key>ProductVersion</key>")?..];
        let from = after.find("<string>")? + "<string>".len();
        let to = after[from..].find("</string>")? + from;
        named(&after[from..to])
    });
    match version {
        Some(v) => format!("macOS {v}, {arch}"),
        None => format!("macOS, {arch}"),
    }
}

/// Linux's line of the details: the distribution by the name it gives itself in
/// os-release (`release`), and whether the desktop is X11 or Wayland (`session`),
/// which decide between them most of what differs from one Linux to the next.
fn linux_line(release: Option<&str>, session: Option<&'static str>, arch: &str) -> String {
    let field = |key: &str| release?.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=')).and_then(|v| named(v.trim().trim_matches(['"', '\''])));
    let distro = field("PRETTY_NAME").or_else(|| field("NAME"));
    match (distro, session) {
        (Some(d), Some(s)) => format!("Linux ({d}, {s}), {arch}"),
        (Some(d), None) => format!("Linux ({d}), {arch}"),
        (None, Some(s)) => format!("Linux ({s}), {arch}"),
        (None, None) => format!("Linux, {arch}"),
    }
}

/// X11 or Wayland: what the session says it is (`XDG_SESSION_TYPE`), else whichever
/// display is set, Wayland first (under it X11's is set too, for older programs).
/// None with neither, as on a console.
fn session(xdg: Option<&str>, wayland: bool, x11: bool) -> Option<&'static str> {
    match xdg.map(|x| x.trim().to_ascii_lowercase()).as_deref() {
        Some("wayland") => Some("Wayland"),
        Some("x11") => Some("X11"),
        _ if wayland => Some("Wayland"),
        _ if x11 => Some("X11"),
        _ => None,
    }
}

/// A system's name or version as it goes in the details: one short line of plain
/// characters, or nothing if there is none.
fn named(raw: &str) -> Option<String> {
    let kept: String = raw.chars().filter(|c| !c.is_control()).take(60).collect();
    let kept = kept.trim().to_owned();
    (!kept.is_empty()).then_some(kept)
}

impl Facts {
    /// This copy's, with `error` (else the last noted) as what went wrong.
    pub fn here(error: Option<&str>) -> Facts {
        let cfg = crate::config::load();
        let arch = std::env::consts::ARCH;
        let os = match (std::env::consts::OS, crate::theme::glass::windows_build()) {
            ("windows", Some(build)) => format!("Windows build {build}, {arch}"),
            ("windows", None) => format!("Windows, {arch}"),
            ("macos", _) => mac_line(std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok().as_deref(), arch),
            ("linux", _) => {
                let release = std::fs::read_to_string("/etc/os-release").or_else(|_| std::fs::read_to_string("/usr/lib/os-release")).ok();
                let var = |name: &str| crate::args::var_os(name).filter(|v| !v.is_empty()).map(|v| v.to_string_lossy().into_owned());
                linux_line(release.as_deref(), session(var("XDG_SESSION_TYPE").as_deref(), var("WAYLAND_DISPLAY").is_some(), var("DISPLAY").is_some()), arch)
            }
            (other, _) => format!("{other}, {arch}"),
        };
        let channel = if cfg.update_experimental { "experimental updates" } else { "stable updates" };
        Facts {
            version: format!("{} ({channel})", crate::update::label(crate::update::CURRENT)),
            os,
            theme: crate::theme::numbered(cfg.theme).map_or("?", |t| t.name).to_owned(),
            work_offline: crate::net::working_offline(),
            error: error.map(str::to_owned).or_else(last_error),
        }
    }
}

/// The details as they are sent, and shown before: scrubbed (`scrub`) and at most
/// `DIAGNOSTICS_MAX` characters.
pub fn diagnostics(f: &Facts) -> String {
    let mut text = format!("noobify {}\n{}\nTheme: {}\nWork offline: {}", f.version, f.os, f.theme, if f.work_offline { "on" } else { "off" });
    if let Some(error) = f.error.as_deref().map(str::trim).filter(|e| !e.is_empty()) {
        // One line, and no secret noobify knows of (`secrets::redacted`).
        let line = crate::secrets::redacted(&error.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" | "));
        text.push_str("\nLast error: ");
        // Scrubbed before it's cut: a token cut short at the cut would be too short to
        // be known for one afterwards.
        text.push_str(&clamp(&scrub_strictly(&line), ERROR_MAX));
    }
    clamp(scrub(&text).trim(), DIAGNOSTICS_MAX)
}

// ---- The ask.

/// Why a report can't be sent as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    Empty,
    MessageLong,
    ContactLong,
    DiagnosticsLong,
    TooBig,
}

impl Problem {
    pub fn words(self) -> String {
        match self {
            Problem::Empty => "Write a message first.".to_owned(),
            Problem::MessageLong => format!("The message can be at most {MESSAGE_MAX} characters."),
            Problem::ContactLong => format!("The contact can be at most {CONTACT_MAX} characters."),
            Problem::DiagnosticsLong => format!("The technical details can be at most {DIAGNOSTICS_MAX} characters."),
            Problem::TooBig => "Too long to send as it is: shorten the message a little.".to_owned(),
        }
    }
}

#[derive(serde::Serialize)]
struct Ask<'a> {
    category: &'a str,
    message: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    contact: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    diagnostics: Option<&'a str>,
}

/// The JSON sent: `{category, message, contact?, diagnostics?}`, the contact left out
/// when empty and the details unless `diagnostics` is given (ticked), at most
/// `BODY_MAX` bytes.
pub fn body(category: Category, message: &str, contact: &str, diagnostics: Option<&str>) -> Result<String, Problem> {
    let (message, contact) = (message.trim(), contact.trim());
    if message.is_empty() {
        return Err(Problem::Empty);
    }
    if chars(message) > MESSAGE_MAX {
        return Err(Problem::MessageLong);
    }
    if chars(contact) > CONTACT_MAX {
        return Err(Problem::ContactLong);
    }
    let diagnostics = diagnostics.map(str::trim).filter(|d| !d.is_empty());
    if diagnostics.is_some_and(|d| chars(d) > DIAGNOSTICS_MAX) {
        return Err(Problem::DiagnosticsLong);
    }
    let json = serde_json::to_string(&Ask { category: category.key(), message, contact, diagnostics }).map_err(|_| Problem::TooBig)?;
    if json.len() > BODY_MAX {
        return Err(Problem::TooBig);
    }
    Ok(json)
}

/// Why a report didn't go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Working offline, or this PC is.
    Offline,
    /// Not reached, or it couldn't take it now (a 5xx).
    Unreachable,
    /// Too many from here this hour (429).
    Limited,
    /// Refused as it is (a 4xx), with what the server said.
    Refused(String),
}

impl Failure {
    pub fn words(&self) -> String {
        match self {
            Failure::Offline | Failure::Unreachable => "Couldn't reach noobify.xyz right now \u{2014} you're offline or the server is busy.".to_owned(),
            Failure::Limited => "You've sent a few reports this hour \u{2014} please try again in a bit.".to_owned(),
            Failure::Refused(why) => format!("noobify.xyz didn't take this report: {}.", why.trim_end_matches('.')),
        }
    }
}

/// Where reports go: noobify.xyz's, or a local relay's (`NOOBIFY_RELAY`, as for parties).
pub fn url() -> String {
    format!("{}/api/feedback", crate::along::site())
}

/// Sends `body` (see `body`). Never asked while working offline.
pub fn send(body: &str) -> Result<(), Failure> {
    send_within(body, PATIENCE)
}

/// `send`, given up on after `patience`.
pub fn send_within(body: &str, patience: Duration) -> Result<(), Failure> {
    send_to(&url(), body, crate::net::working_offline(), patience)
}

#[cfg(test)]
fn send_with(url: &str, body: &str, working_offline: bool) -> Result<(), Failure> {
    send_to(url, body, working_offline, PATIENCE)
}

fn send_to(url: &str, body: &str, working_offline: bool, patience: Duration) -> Result<(), Failure> {
    if working_offline {
        return Err(Failure::Offline);
    }
    let local = crate::update::local(url);
    if !url.starts_with("https://") && !local {
        return Err(Failure::Unreachable);
    }
    // (No redirects: a 307 or 308 would send the report again, to wherever it pointed.)
    let agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(patience)).max_redirects(0).http_status_as_error(false).https_only(!local));
    let answer = agent.post(url).header("User-Agent", crate::http::USER_AGENT).header("Content-Type", "application/json").send(body.as_bytes());
    let mut answer = match answer {
        Ok(answer) => answer,
        Err(ureq::Error::Io(e)) if e.to_string().contains(crate::net::OFFLINE) => return Err(Failure::Offline),
        Err(_) => return Err(Failure::Unreachable),
    };
    let status = answer.status().as_u16();
    let said: Option<serde_json::Value> = answer.body_mut().with_config().limit(64 << 10).read_json().ok();
    let error = || said.as_ref().and_then(|v| v.get("error")).and_then(|e| e.as_str()).map(str::to_owned);
    match status {
        200..=299 if said.as_ref().and_then(|v| v.get("ok")).and_then(|ok| ok.as_bool()) == Some(true) => Ok(()),
        200..=299 => Err(Failure::Unreachable),
        429 => Err(Failure::Limited),
        400..=499 => Err(Failure::Refused(error().unwrap_or_else(|| format!("it answered {status}")))),
        _ => Err(Failure::Unreachable),
    }
}

// ---- The form's state.

/// A send under way: its answer, once there.
type Pending = Arc<Mutex<Option<Result<(), Failure>>>>;

/// What a rate limit's report says unless its writer says more.
const LIMIT_MESSAGE: &str = "YouTube is limiting noobify here. The log of what it asked before that is below.";

/// The form while open.
pub struct Draft {
    pub category: Category,
    pub message: String,
    pub contact: String,
    /// Whether the technical details go too: off unless ticked (on, opened from an
    /// error's Report, where they are the point, and shown in full).
    pub include: bool,
    /// The details, made once on opening: what the preview shows is what is sent.
    pub diagnostics: String,
    /// The last crash's details (see `crash`), when there is a recent one, and whether they
    /// go too: off unless ticked.
    pub crash: Option<String>,
    pub include_crash: bool,
    /// This is the crash report the banner opens: `message` is the note on it.
    pub about_crash: bool,
    /// This is a rate-limit report: its details are what noobify asked of YouTube before
    /// (see `limits::flight`), and its message came written.
    pub about_limit: bool,
    pending: Option<Pending>,
    /// What the last Send came to: Ok once sent.
    pub outcome: Option<Result<(), Failure>>,
    /// Closing was asked for with a message written and not sent: said until the
    /// message is sent or emptied.
    pub warned: bool,
    /// When "Copy report" was last clicked, to say "Copied" for a moment.
    pub copied: Option<std::time::Instant>,
    /// Just opened: the message box takes the keys (so Space types, not pauses).
    pub just_opened: bool,
}

impl Draft {
    /// The form, from Settings (`error` None: a word of any kind, details off) or from
    /// an error's Report (a bug report about `error`, details on and shown).
    pub fn new(error: Option<&str>) -> Draft {
        Draft { crash: crate::crash::recent(), ..Draft::with_facts(error.is_some(), &Facts::here(error)) }
    }

    /// The crash report: `details` as they were written down, and room for a note.
    pub fn about_crash(details: String) -> Draft {
        Draft { category: Category::Bug, crash: Some(details), include_crash: true, about_crash: true, ..Draft::with_facts(false, &Facts::default()) }
    }

    /// A rate limit's report: a bug report with the log of what was asked of YouTube
    /// before it as its details, all of it shown. Its message says what it is, so that
    /// Send is all there is to do.
    pub fn rate_limit_log() -> Draft {
        Draft { crash: None, ..Draft::of_limit(&Facts::here(None), &crate::limits::flight::report()) }
    }

    fn of_limit(facts: &Facts, log: &str) -> Draft {
        // (Neither the last error nor the theme: nothing is in it but numbers and words
        // from noobify's own lists.)
        let details = clamp(scrub_strictly(&format!("noobify {}\n{}\n{log}", facts.version, facts.os)).trim(), DIAGNOSTICS_MAX);
        Draft { category: Category::Bug, message: LIMIT_MESSAGE.to_owned(), include: true, diagnostics: details, about_limit: true, ..Draft::with_facts(true, &Facts::default()) }
    }

    pub fn with_facts(from_error: bool, facts: &Facts) -> Draft {
        Draft {
            category: if from_error { Category::Bug } else { Category::Feedback },
            message: String::new(),
            contact: String::new(),
            include: from_error,
            diagnostics: diagnostics(facts),
            crash: None,
            include_crash: false,
            about_crash: false,
            about_limit: false,
            pending: None,
            outcome: None,
            warned: false,
            copied: None,
            just_opened: true,
        }
    }

    pub fn sent(&self) -> bool {
        matches!(self.outcome, Some(Ok(())))
    }

    /// Nothing can be changed while it's being sent, or once it's gone.
    pub fn locked(&self) -> bool {
        self.sending() || self.sent()
    }

    /// The report was changed: what a failed Send said is old news.
    pub fn edited(&mut self) {
        if matches!(self.outcome, Some(Err(_))) {
            self.outcome = None;
        }
        self.copied = None;
        if self.message.trim().is_empty() {
            self.warned = false;
        }
    }

    /// Changes the report's category while editable, clearing any stale Send error.
    pub fn set_category(&mut self, category: Category) {
        if !self.locked() && self.category != category {
            self.category = category;
            self.edited();
        }
    }

    /// Toggles technical details while editable, clearing any stale Send error.
    pub fn toggle_include(&mut self) {
        if !self.locked() {
            self.include = !self.include;
            self.edited();
        }
    }

    /// Toggles the last crash's details while editable, clearing any stale Send error.
    pub fn toggle_crash(&mut self) {
        if !self.locked() {
            self.include_crash = !self.include_crash;
            self.edited();
        }
    }

    /// The technical details that go, all of them, as they are shown: the ones ticked, the
    /// crash's whole and the others cut to the room beside it. In the form the crash's part
    /// says that it is one, so its version isn't taken for the other switch's.
    pub fn details(&self) -> Option<String> {
        let crash = self.crash.as_deref().filter(|_| self.include_crash);
        match (self.include, crash) {
            (false, None) => None,
            (true, None) => Some(self.diagnostics.clone()),
            (false, Some(crash)) if self.about_crash => Some(clamp(crash, DIAGNOSTICS_MAX)),
            (false, Some(crash)) => Some(clamp(&format!("Last crash:\n{crash}"), DIAGNOSTICS_MAX)),
            (true, Some(crash)) => {
                let crash = clamp(&format!("\n\nLast crash:\n{crash}"), DIAGNOSTICS_MAX);
                Some(format!("{}{crash}", clamp(&self.diagnostics, DIAGNOSTICS_MAX - chars(&crash))))
            }
        }
    }

    /// Whether Cancel / closing the modal is allowed right now (never while sending).
    pub fn can_cancel(&self) -> bool {
        !self.sending()
    }

    /// Handles a close request (`force` for Cancel / Close button, false for Esc / backdrop / X).
    /// Returns true when the modal should close. Ignored while a Send is in flight.
    pub fn request_close(&mut self, force: bool) -> bool {
        if self.sending() {
            return false;
        }
        // (Nor is anything lost with the words a rate limit's report came with.)
        if force || self.sent() || self.message.trim().is_empty() || self.about_limit && self.message == LIMIT_MESSAGE {
            return true;
        }
        self.warned = true;
        false
    }

    /// Whether "Not sent yet" is said: closing was asked for, and there is still an
    /// unsent message.
    pub fn warning(&self) -> bool {
        self.warned && !self.locked() && !self.message.trim().is_empty()
    }

    /// Whether "Copy report" is offered: a message written and not sent.
    pub fn copyable(&self) -> bool {
        !self.sent() && !self.message.trim().is_empty()
    }

    /// The JSON Send would send.
    pub fn body(&self) -> Result<String, Problem> {
        let crash = self.about_crash.then(|| crate::crash::message(&self.message));
        body(self.category, crash.as_deref().unwrap_or(&self.message), &self.contact, self.details().as_deref())
    }

    pub fn sending(&self) -> bool {
        self.pending.is_some()
    }

    /// The report as text, for "Copy report": all of it, nothing more, scrubbed as the
    /// details are (a path or key pasted into the message stays behind).
    pub fn copy_text(&self) -> String {
        let mut text = format!("{}\n\n{}", self.category.label(), scrub(self.message.trim()));
        if !self.contact.trim().is_empty() {
            text.push_str(&format!("\n\nContact: {}", scrub(self.contact.trim())));
        }
        if let Some(details) = self.details() {
            text.push_str(&format!("\n\nTechnical details:\n{details}"));
        }
        text
    }

    /// Sends it, in the background (`wake` is asked to look once it's answered).
    pub fn send(&mut self, wake: impl Fn() + Send + 'static) {
        if self.sending() {
            return;
        }
        let Ok(body) = self.body() else { return };
        let pending: Pending = Arc::new(Mutex::new(None));
        let answer = pending.clone();
        self.outcome = None;
        self.pending = Some(pending);
        crate::pool::spawn(move || {
            let sent = send(&body);
            *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(sent);
            wake();
        });
    }

    /// Takes in a send's answer, once there. Sent, the form is cleared.
    pub fn poll(&mut self) {
        let Some(pending) = &self.pending else { return };
        let Some(sent) = pending.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        self.pending = None;
        if sent.is_ok() {
            // (Its crash told of, there is no more to ask or offer.)
            if self.include_crash {
                crate::crash::clear();
            }
            self.message.clear();
            self.contact.clear();
        }
        self.outcome = Some(sent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_folders_lose_their_user_names() {
        assert_eq!(scrub(r"C:\Users\sam\AppData\Roaming\noobify\x.json"), r"C:\Users\[user]\AppData\Roaming\noobify\x.json");
        assert_eq!(scrub("d:/users/Some One/x"), "d:/users/[user] One/x");
        assert_eq!(scrub(r"C:\\Users\\bob\\x"), r"C:\\Users\\[user]\\x");
        assert_eq!(scrub("/Users/alice/Music and /home/bob/.config"), "/Users/[user]/Music and /home/[user]/.config");
        // Only a user's folder (as the server sees it: /Home/ is another word).
        assert_eq!(scrub("/var/lib/x /Home/x C:\\Program Files\\x"), "/var/lib/x /Home/x C:\\Program Files\\x");
    }

    #[test]
    fn webhooks_bearers_and_tokens_are_removed() {
        assert_eq!(scrub("hook https://discord.com/api/webhooks/123/abc-DEF here"), "hook [removed webhook] here");
        assert_eq!(scrub("HTTPS://ptb.Discordapp.com/api/v10/webhooks/1/x"), "[removed webhook]");
        assert_eq!(scrub("https://discord.com/api/channels/1"), "https://discord.com/api/channels/1");
        assert_eq!(scrub("https://notdiscord.com/api/webhooks/1/x"), "https://notdiscord.com/api/webhooks/1/x");
        assert_eq!(scrub("Authorization: Bearer abc.def"), "Authorization: Bearer [removed]");
        assert_eq!(scrub("bearer\tx1"), "Bearer [removed]");
        assert_eq!(scrub("unbearer x"), "unbearer x");
        let token = "A".repeat(31);
        assert_eq!(scrub(&token), token);
        assert_eq!(scrub(&format!("key={}B end", token)), "[removed] end");
        assert_eq!(scrub("id 0123456789abcdef0123456789abcdef!"), "id [removed]!");
    }

    /// Scrubbed once, scrubbing again changes nothing (the server scrubs too).
    #[test]
    fn scrubbing_twice_is_scrubbing_once() {
        let raw = format!("C:\\Users\\kim\\a /home/kim Bearer tok https://discord.com/api/webhooks/1/{} {}", "z".repeat(40), "q".repeat(33));
        let once = scrub(&raw);
        assert_eq!(scrub(&once), once);
        assert!(!once.contains("kim") && !once.contains("tok") && !once.contains("zzzz") && !once.contains("qqqq"), "{once}");
    }

    #[test]
    fn details_say_only_what_they_should_and_fit() {
        let facts = Facts { version: "0.5.1 (stable updates)".into(), os: "Windows build 26200, x86_64".into(), theme: "Midnight".into(), work_offline: true, error: Some("Couldn't open C:\\Users\\kim\\Music\\a.mp3\nBearer secret".into()) };
        let d = diagnostics(&facts);
        assert_eq!(d, "noobify 0.5.1 (stable updates)\nWindows build 26200, x86_64\nTheme: Midnight\nWork offline: on\nLast error: Couldn't open C:\\Users\\[user]\\Music\\a.mp3 | Bearer [removed]");
        let long = Facts { error: Some("x ".repeat(5000)), ..facts.clone() };
        let d = diagnostics(&long);
        assert!(chars(&d) <= DIAGNOSTICS_MAX && d.ends_with('…'), "{}", chars(&d));
        let wide = diagnostics(&Facts { theme: "t ".repeat(2000), ..facts.clone() });
        assert!(chars(&wide) == DIAGNOSTICS_MAX && wide.ends_with('…'), "{}", chars(&wide));
        let none = diagnostics(&Facts { error: None, ..facts });
        assert!(!none.contains("Last error"));
        assert!(chars(&clamp(&"é".repeat(2000), DIAGNOSTICS_MAX)) == DIAGNOSTICS_MAX);
        assert_eq!([0, 1, 2, 3].map(|max| clamp("abc", max)), ["", "…", "a…", "abc"]);
        assert_eq!(clamp("", 0), "");
    }

    /// A Mac's details name its macOS; Linux's its distribution and whether the
    /// desktop is X11 or Wayland. Each falls back to less, never to nothing or a guess.
    #[test]
    fn details_name_the_mac_s_version_and_linux_s_distro_and_session() {
        let plist = "<?xml version=\"1.0\"?>\r\n<plist version=\"1.0\"><dict>\r\n<key>ProductName</key>\r\n<string>macOS</string>\r\n<key>ProductVersion</key>\r\n\t<string>15.2</string>\r\n<key>ProductBuildVersion</key><string>24C101</string></dict></plist>";
        assert_eq!(mac_line(Some(plist), "aarch64"), "macOS 15.2, aarch64");
        assert_eq!(mac_line(None, "aarch64"), "macOS, aarch64");
        assert_eq!(mac_line(Some("<plist><dict><key>ProductName</key><string>macOS</string></dict></plist>"), "x86_64"), "macOS, x86_64");
        assert_eq!(mac_line(Some("<key>ProductVersion</key><string>"), "x86_64"), "macOS, x86_64");
        let ubuntu = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\nID=ubuntu\n";
        assert_eq!(linux_line(Some(ubuntu), Some("Wayland"), "x86_64"), "Linux (Ubuntu 24.04.1 LTS, Wayland), x86_64");
        assert_eq!(linux_line(Some(&ubuntu.replace('\n', "\r\n")), Some("X11"), "x86_64"), "Linux (Ubuntu 24.04.1 LTS, X11), x86_64");
        assert_eq!(linux_line(Some("NAME=Fedora\nID=fedora\n"), None, "x86_64"), "Linux (Fedora), x86_64");
        assert_eq!(linux_line(Some("ID=odd\nPRETTY_NAME=\"\"\n"), Some("X11"), "x86_64"), "Linux (X11), x86_64");
        assert_eq!(linux_line(None, None, "aarch64"), "Linux, aarch64");
        // One short line, whatever the file holds.
        let long = linux_line(Some(&format!("PRETTY_NAME=\"{}\"", "x".repeat(500))), None, "x86_64");
        assert_eq!(chars(&long), "Linux (), x86_64".len() + 60);
        // What the session says it is; else the display that is set, Wayland first.
        assert_eq!(session(Some("wayland"), false, true), Some("Wayland"));
        assert_eq!(session(Some("X11"), true, true), Some("X11"));
        assert_eq!(session(Some("tty"), true, true), Some("Wayland"));
        assert_eq!(session(None, false, true), Some("X11"));
        assert_eq!(session(Some("tty"), false, false), None);
        assert_eq!(session(None, false, false), None);
        // The line goes where Windows' build does, and nowhere new: the same five
        // lines of details, sent only with a report the listener sends.
        let d = diagnostics(&Facts { version: "0.5.5 (stable updates)".into(), os: linux_line(Some(ubuntu), Some("Wayland"), "x86_64"), theme: "Midnight".into(), work_offline: false, error: None });
        assert_eq!(d, "noobify 0.5.5 (stable updates)\nLinux (Ubuntu 24.04.1 LTS, Wayland), x86_64\nTheme: Midnight\nWork offline: off");
        let here = Facts::here(None).os;
        match std::env::consts::OS {
            "linux" => assert!(here.starts_with("Linux") && here.ends_with(std::env::consts::ARCH), "{here}"),
            "macos" => assert!(here.starts_with("macOS") && here.ends_with(std::env::consts::ARCH), "{here}"),
            _ => assert!(here.starts_with("Windows"), "{here}"),
        }
    }

    /// Who and where the listener is goes from an error's words, and what only looks like
    /// it stays; what they give for a reply is left as they wrote it.
    #[test]
    fn an_errors_people_and_networks_are_taken_out() {
        for (said, left) in [
            ("to alice.smith+test@example.com.", "to [email]."),
            ("<o'brien@mail.example.co.uk>, 'kim@example.com'", "<[email]>, '[email]'"),
            ("josé@exämple.de kim@10.0.0.7 mailto:kim@example.com", "[email] [email] mailto:[email]"),
            ("egui@0.37.0 a @ b.com @handle x@y", "egui@0.37.0 a @ b.com @handle x@y"),
            ("at 10.0.0.1, 172.16.0.1 172.31.255.254:80 192.168.1.42:8765", "at [address], [address] [address] [address]"),
            ("100.64.12.34:443 100.127.0.1 169.254.7.7. (192.168.0.1)", "[address] [address] [address]. ([address])"),
            // Next to those ranges, this computer itself, versions and longer numbers.
            ("172.15.0.1 172.32.0.1 100.63.0.1 100.128.0.1 192.169.0.1 169.253.0.1", "172.15.0.1 172.32.0.1 100.63.0.1 100.128.0.1 192.169.0.1 169.253.0.1"),
            ("127.0.0.1:8765 0.5.8.1 10.0.19045.3803 1.10.0.0.1 10.0.0.1.2", "127.0.0.1:8765 0.5.8.1 10.0.19045.3803 1.10.0.0.1 10.0.0.1.2"),
            ("eyJhbGciOiJFUzI1NiJ9.eyJzdWIiOiIxIn0.SflKxw-_x=eyJhbGci.eyJzdWIi. end", "[removed] end"),
            ("eyJust, keyJ.a eyJ", "eyJust, keyJ.a eyJ"),
        ] {
            assert_eq!(scrub_strictly(said), left, "{said}");
            assert_eq!(scrub_strictly(left), left, "scrubbed twice: {said}");
        }
        let d = diagnostics(&Facts { version: "0.5.8.1".into(), error: Some("kim@example.com at 192.168.1.42:8765".into()), ..Default::default() });
        assert!(d.starts_with("noobify 0.5.8.1\n") && d.ends_with("Last error: [email] at [address]"), "{d}");
        let mut form = Draft::with_facts(false, &Facts::default());
        (form.message, form.contact) = ("Hi".into(), "kim@example.com".into());
        assert!(form.copy_text().contains("Contact: kim@example.com"));
    }

    /// A token where the error line is cut is scrubbed whole first: no piece of it is
    /// left short enough to pass for words.
    #[test]
    fn a_token_at_the_errors_cut_is_scrubbed_before_it() {
        let token = format!("Q{}", "7".repeat(39));
        // The token's 40 characters run from 480 to 520, across the cut at 500.
        let error = format!("{}{token} after", "ab ".repeat(160));
        assert_eq!(chars(&error[..error.find('Q').unwrap()]), 480);
        let d = diagnostics(&Facts { error: Some(error), ..Default::default() });
        assert!(!d.contains("Q7") && !d.contains("777"), "{d}");
        assert!(d.contains("[removed]"), "{d}");
    }

    /// What the form says and offers, as it is used.
    #[test]
    fn the_forms_states_follow_what_happens() {
        let mut d = Draft::with_facts(false, &Facts::default());
        assert!(d.just_opened && !d.copyable() && !d.locked());
        d.message = "See C:\\Users\\kim\\x and Bearer abc".into();
        d.contact = "/home/kim".into();
        assert!(d.copyable());
        let copied = d.copy_text();
        assert!(!copied.contains("kim") && !copied.contains("abc"), "{copied}");
        // Closing asked for with a message: warned, until it's emptied.
        d.warned = true;
        assert!(d.warning());
        // A failed send is forgotten once the message is changed.
        d.outcome = Some(Err(Failure::Limited));
        d.copied = Some(std::time::Instant::now());
        d.edited();
        assert!(d.outcome.is_none() && d.copied.is_none() && d.warning());
        d.message.clear();
        d.edited();
        assert!(!d.warned && !d.warning() && !d.copyable());
        // Sent: nothing more can be changed, copied or warned of.
        d.message = "Hi".into();
        d.warned = true;
        d.outcome = Some(Ok(()));
        assert!(d.sent() && d.locked() && !d.copyable() && !d.warning());
        // A success isn't forgotten by an edit.
        d.edited();
        assert!(d.sent());
    }

    /// Category and technical-details changes clear stale errors; Cancel/close is ignored
    /// while a submission is in flight.
    #[test]
    fn category_details_and_inflight_cancel_transitions() {
        let mut d = Draft::with_facts(false, &Facts::default());
        d.message = "Something failed".into();

        // Changing category clears a stale error banner and copied state.
        d.outcome = Some(Err(Failure::Unreachable));
        d.copied = Some(std::time::Instant::now());
        d.set_category(Category::Feedback); // unchanged: keeps error
        assert_eq!(d.outcome, Some(Err(Failure::Unreachable)));
        d.set_category(Category::Bug);
        assert_eq!(d.category, Category::Bug);
        assert!(d.outcome.is_none() && d.copied.is_none());

        // Toggling technical details clears a stale error banner and copied state.
        d.outcome = Some(Err(Failure::Limited));
        d.copied = Some(std::time::Instant::now());
        d.toggle_include();
        assert!(d.include && d.outcome.is_none() && d.copied.is_none());
        d.outcome = Some(Err(Failure::Refused("bad".into())));
        d.toggle_include();
        assert!(!d.include && d.outcome.is_none());

        // While sending is in flight: Cancel and Esc/backdrop/X are all blocked,
        // warning is not raised, and category/include edits are ignored.
        d.pending = Some(Arc::new(Mutex::new(None)));
        assert!(d.sending() && !d.can_cancel());
        assert!(!d.request_close(true));
        assert!(!d.request_close(false));
        assert!(!d.warned && !d.warning());
        d.set_category(Category::Feature);
        d.toggle_include();
        assert_eq!(d.category, Category::Bug);
        assert!(!d.include);

        // Once the in-flight send finishes with an error: Cancel works again, while
        // passive close warns instead of dropping the unsent message.
        *d.pending.as_ref().unwrap().lock().unwrap() = Some(Err(Failure::Unreachable));
        d.poll();
        assert!(!d.sending() && d.can_cancel() && d.outcome == Some(Err(Failure::Unreachable)));
        assert!(!d.request_close(false));
        assert!(d.warned && d.warning());
        assert!(d.request_close(true));
    }

    #[test]
    fn the_ask_is_the_servers_shape() {
        let json: serde_json::Value = serde_json::from_str(&body(Category::Bug, "  It broke  ", "", None).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({ "category": "bug", "message": "It broke" }));
        let json: serde_json::Value = serde_json::from_str(&body(Category::Feature, "More", " me@example.com ", Some("noobify 0.5.1")).unwrap()).unwrap();
        assert_eq!(json, serde_json::json!({ "category": "feature", "message": "More", "contact": "me@example.com", "diagnostics": "noobify 0.5.1" }));
        assert_eq!(Category::ALL.map(Category::key), ["bug", "feature", "feedback"]);
        // Unticked, the details stay home whatever they hold.
        let mut d = Draft::with_facts(false, &Facts::default());
        d.message = "Hi".into();
        assert!(!d.include && !d.body().unwrap().contains("diagnostics"));
        assert_eq!(d.category, Category::Feedback);
        d.include = true;
        assert!(d.body().unwrap().contains(&serde_json::to_string(&d.diagnostics).unwrap()));
        assert!(Draft::with_facts(true, &Facts::default()).include);
        assert_eq!(Draft::with_facts(true, &Facts::default()).category, Category::Bug);
    }

    #[test]
    fn the_ask_is_held_to_the_servers_limits() {
        assert_eq!(body(Category::Bug, "   ", "", None), Err(Problem::Empty));
        assert!(body(Category::Bug, &"a".repeat(MESSAGE_MAX), "", None).is_ok());
        assert_eq!(body(Category::Bug, &"a".repeat(MESSAGE_MAX + 1), "", None), Err(Problem::MessageLong));
        assert_eq!(body(Category::Bug, "a", &"c".repeat(CONTACT_MAX + 1), None), Err(Problem::ContactLong));
        assert_eq!(body(Category::Bug, "a", "", Some(&"d".repeat(DIAGNOSTICS_MAX + 1))), Err(Problem::DiagnosticsLong));
        // Within the characters, over the bytes: 2000 three-byte characters.
        assert_eq!(body(Category::Bug, &"\u{4e2d}".repeat(MESSAGE_MAX), "", None), Err(Problem::TooBig));
        let most = body(Category::Feedback, &"a".repeat(MESSAGE_MAX), &"c".repeat(CONTACT_MAX), Some(&"d".repeat(DIAGNOSTICS_MAX))).unwrap();
        assert!(most.len() <= BODY_MAX, "{}", most.len());
    }

    /// A stand-in for the server on this PC: answers one ask with `status`, `headers`
    /// (each ending in CRLF) and `body`, and hands back what it was asked.
    fn server_with(status: u16, headers: String, body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let mut asked = Vec::new();
            let mut buf = [0u8; 8192];
            let mut want = None;
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                asked.extend_from_slice(&buf[..n]);
                if want.is_none()
                    && let Some(at) = asked.windows(4).position(|w| w == b"\r\n\r\n")
                {
                    let head = String::from_utf8_lossy(&asked[..at]).to_ascii_lowercase();
                    let length: usize = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                    want = Some(at + 4 + length);
                }
                if want.is_some_and(|w| asked.len() >= w) {
                    break;
                }
            }
            let reason = match status {
                200 => "OK",
                429 => "Too Many Requests",
                400 => "Bad Request",
                301 => "Moved Permanently",
                302 => "Found",
                303 => "See Other",
                307 => "Temporary Redirect",
                308 => "Permanent Redirect",
                _ => "Bad Gateway",
            };
            let _ = stream.write_all(format!("HTTP/1.1 {status} {reason}\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            let _ = tx.send(String::from_utf8_lossy(&asked).into_owned());
        });
        (format!("http://127.0.0.1:{port}/api/feedback"), rx)
    }

    fn server(status: u16, body: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        server_with(status, String::new(), body)
    }

    /// No redirect is followed, of any kind: the report (or an ask in its place) would
    /// go elsewhere.
    #[test]
    fn a_redirect_is_not_followed() {
        let json = body(Category::Feedback, "Hi", "", None).unwrap();
        for status in [301, 302, 303, 307, 308] {
            let (elsewhere, asked_elsewhere) = server(200, r#"{"ok":true}"#);
            let (url, asked) = server_with(status, format!("Location: {elsewhere}\r\n"), "");
            assert_eq!(send_with(&url, &json, false), Err(Failure::Unreachable), "{status}");
            assert!(asked.recv_timeout(Duration::from_secs(10)).is_ok());
            assert!(asked_elsewhere.recv_timeout(Duration::from_millis(300)).is_err(), "{status}: the redirect was followed");
        }
    }

    fn header<'a>(asked: &'a str, name: &str) -> Option<&'a str> {
        asked.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()))
    }

    #[test]
    fn a_report_is_posted_as_json_by_noobify() {
        let (url, asked) = server(200, r#"{"ok":true}"#);
        let json = body(Category::Bug, "It broke", "", Some("noobify 0.5.1")).unwrap();
        assert_eq!(send_with(&url, &json, false), Ok(()));
        let asked = asked.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(asked.starts_with("POST /api/feedback "), "{asked}");
        assert_eq!(header(&asked, "user-agent"), Some(crate::http::USER_AGENT));
        assert_eq!(header(&asked, "content-type"), Some("application/json"));
        assert!(asked.ends_with(&json), "{asked}");
    }

    #[test]
    fn what_the_server_says_is_told_apart() {
        let json = body(Category::Feedback, "Hi", "", None).unwrap();
        let (url, _) = server(429, r#"{"ok":false,"error":"too much feedback from here this hour; try again later"}"#);
        assert_eq!(send_with(&url, &json, false), Err(Failure::Limited));
        let (url, _) = server(400, r#"{"ok":false,"error":"message must be 1 to 2000 characters"}"#);
        assert_eq!(send_with(&url, &json, false), Err(Failure::Refused("message must be 1 to 2000 characters".into())));
        let (url, _) = server(502, r#"{"ok":false,"error":"feedback couldn't be passed on; try again later"}"#);
        assert_eq!(send_with(&url, &json, false), Err(Failure::Unreachable));
        // A 200 that isn't `{ ok: true }` isn't taken for sent.
        let (url, _) = server(200, "nope");
        assert_eq!(send_with(&url, &json, false), Err(Failure::Unreachable));
        // Nobody there.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(send_with(&format!("http://127.0.0.1:{port}/api/feedback"), &json, false), Err(Failure::Unreachable));
        // Plain http to anywhere but this PC is never asked.
        assert_eq!(send_with("http://example.com/api/feedback", &json, false), Err(Failure::Unreachable));
        assert!(Failure::Limited.words().contains("try again in a bit"));
        assert!(Failure::Unreachable.words().contains("Couldn't reach noobify.xyz"));
    }

    /// Working offline, or offline, nothing is asked at all.
    #[test]
    fn nothing_is_sent_while_offline() {
        let json = body(Category::Feedback, "Hi", "", None).unwrap();
        let (url, asked) = server(200, r#"{"ok":true}"#);
        assert_eq!(send_with(&url, &json, true), Err(Failure::Offline));
        crate::net::offline_here();
        crate::net::refuse_loopback_here();
        assert_eq!(send_with(&url, &json, false), Err(Failure::Offline));
        assert!(asked.recv_timeout(Duration::from_millis(300)).is_err(), "the server was asked");
    }

    /// Sent, the form is cleared; not sent, what was written stays, and can be copied.
    #[test]
    fn a_draft_is_kept_until_sent() {
        let mut d = Draft::with_facts(true, &Facts { version: "0.5.1".into(), ..Default::default() });
        d.message = "It broke".into();
        d.contact = "me".into();
        d.pending = Some(Arc::new(Mutex::new(Some(Err(Failure::Limited)))));
        d.poll();
        assert_eq!((d.message.as_str(), d.outcome.clone()), ("It broke", Some(Err(Failure::Limited))));
        let copied = d.copy_text();
        assert!(copied.starts_with("Bug report\n\nIt broke") && copied.contains("Contact: me") && copied.ends_with(&d.diagnostics), "{copied}");
        d.pending = Some(Arc::new(Mutex::new(Some(Ok(())))));
        d.poll();
        assert!(d.message.is_empty() && d.contact.is_empty() && d.outcome == Some(Ok(())) && !d.sending());
    }

    /// A rate limit's report: a bug report, ready to send, with the whole log as its
    /// details and nothing of the last error or the theme; within what the server takes.
    #[test]
    fn a_rate_limit_s_report_comes_with_its_whole_log() {
        let facts = Facts { version: "0.5.9 (stable updates)".into(), os: "Windows build 26200, x86_64".into(), theme: "Midnight".into(), work_offline: false, error: Some("Couldn't play Secret Song by Somebody".into()) };
        crate::limits::flight::pretend();
        let log = crate::limits::flight::report();
        let d = Draft::of_limit(&facts, &log);
        assert!(d.category == Category::Bug && d.include && d.about_limit && !d.about_crash);
        assert_eq!(d.diagnostics, format!("noobify 0.5.9 (stable updates)\nWindows build 26200, x86_64\n{log}"), "the log came changed or cut");
        assert!(chars(&d.diagnostics) <= DIAGNOSTICS_MAX && d.diagnostics.len() <= 4096);
        for said in ["Secret", "Somebody", "Midnight", "Last error", "http", "youtube:"] {
            assert!(!d.diagnostics.contains(said), "{said}");
        }
        assert_eq!(d.diagnostics.lines().last().unwrap().split(' ').count(), crate::limits::flight::KEPT);
        assert!(!d.message.trim().is_empty());
        assert!(d.body().is_ok_and(|b| b.len() <= BODY_MAX));
    }

    /// Closed as it came, nothing is lost: it doesn't ask. With words of the writer's it does.
    #[test]
    fn a_rate_limit_s_report_closes_at_once_until_it_is_written_in() {
        let mut d = Draft::of_limit(&Facts::default(), "");
        assert!(d.request_close(false));
        d.message.push_str(" It began today.");
        assert!(!d.request_close(false));
    }
}
