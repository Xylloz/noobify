//! Spotify's playlists, kept here. Each one's songs (by uri, in order) are read once
//! and kept on disk with the playlist's revision, and from then on shown from here.
//!
//! The list of the listener's playlists, read anyway at every start, carries each
//! one's current revision and length (see `shelf::playlists`). A playlist whose
//! revision is the one kept is not asked for at all. One that changed is asked only
//! for what changed since (Spotify's diff: songs added, taken out), and read whole
//! again only when the changes can't be laid over the copy with certainty: songs
//! moved about, or a diff that doesn't come out at the length Spotify gives.
//!
//! Only the shape is kept (which songs, in which order, and when each was put in);
//! what each song is called is looked up and kept apart (see `player::tracks_of`).

use crate::shelf::{self, Listing};
use librespot_core::Session;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    /// The revision these items are of, in hex.
    revision: String,
    /// Every item, in order: songs, local files, podcast episodes.
    items: Vec<String>,
    /// When each item was put in the playlist, in unix seconds (0 when not known),
    /// beside `items`. Copies kept before these were have none.
    #[serde(default)]
    added: Vec<u64>,
}

/// An item of a playlist, and when it was put in (unix seconds; 0 when not known).
type Item = (String, u64);

impl Kept {
    fn entries(&self) -> Vec<Item> {
        self.items.iter().enumerate().map(|(i, uri)| (uri.clone(), self.added.get(i).copied().unwrap_or(0))).collect()
    }
}

/// What is kept on disk.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Store {
    /// How Spotify takes a revision to give changes from (see `revision_as`), once
    /// known, and how copies were brought up to date: by changes, by reading whole.
    form: Option<usize>,
    by_changes: u32,
    by_tail: u32,
    read_whole: u32,
    lists: HashMap<String, Kept>,
}

/// The store, read from disk the first time it's asked about.
static KEPT: Mutex<Option<Store>> = Mutex::new(None);

/// Each playlist's revision and length as Spotify last gave them, and when.
static LATEST: Mutex<Option<HashMap<String, (String, Option<usize>, std::time::Instant)>>> = Mutex::new(None);

/// How long what Spotify last said of a playlist is taken as current: past this, a
/// playlist opened is asked what changed since (a small answer, usually "nothing").
const CURRENT_FOR: std::time::Duration = std::time::Duration::from_secs(10 * 60);

fn file() -> std::path::PathBuf {
    crate::config::dir().join("spotify-playlists.json")
}

fn store<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    let mut all = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    let all = all.get_or_insert_with(|| std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default());
    f(all)
}

fn kept<T>(f: impl FnOnce(&mut HashMap<String, Kept>) -> T) -> T {
    store(|s| f(&mut s.lists))
}

/// Changes the store and saves it.
fn save(f: impl FnOnce(&mut Store)) {
    let json = store(|s| {
        f(s);
        serde_json::to_string(s).ok()
    });
    if let Some(json) = json {
        let _ = crate::config::save(file(), json);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).filter_map(|i| u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()).collect()
}

/// Notes the revision and length the list of playlists gives for the playlist `id`.
pub fn note_latest(id: &str, revision: &[u8], length: Option<usize>) {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(id.to_owned(), (hex(revision), length, std::time::Instant::now()));
}

/// Playlists to read whole the next time they're listed (see `refresh`).
static WHOLE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The playlist page's refresh: the next listing of `id` reads all of it from
/// Spotify, whatever the copy here says, so every change anywhere in it shows (what
/// was added, taken out or moved). Listing it otherwise asks only for what changed.
pub fn refresh(id: &str) {
    if let Some(l) = LATEST.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        l.remove(id);
    }
    let mut whole = WHOLE.lock().unwrap_or_else(|e| e.into_inner());
    if !whole.iter().any(|w| w == id) {
        whole.push(id.to_owned());
    }
}

fn latest(id: &str) -> Option<(String, Option<usize>)> {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(id).map(|(r, n, _)| (r.clone(), *n))
}

/// Whether Spotify said what the playlist `id`'s revision is a short while ago.
fn lately(id: &str) -> bool {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|l| l.get(id)).is_some_and(|(_, _, at)| at.elapsed() < CURRENT_FOR)
}

/// How many items Spotify says the playlist `id` has, as of the list of playlists.
pub fn length(id: &str) -> Option<usize> {
    latest(id).and_then(|l| l.1).or_else(|| kept(|all| all.get(id).map(|k| k.items.len())))
}

/// The kept copy of the playlist `id`, when it is current: its revision is the one the
/// list of playlists gives (or that list hasn't been read yet this time).
fn current(id: &str) -> Option<Kept> {
    let copy = kept(|all| all.get(id).cloned())?;
    match latest(id) {
        Some((revision, _)) if revision != copy.revision => None,
        _ => Some(copy),
    }
}

/// The songs Spotify lists in the playlist `id`, when a current copy is kept.
pub fn songs(id: &str) -> Option<Vec<String>> {
    current(id).map(|k| k.items)
}

/// Whether Spotify lists `uri` in the playlist `id`: `None` when no current copy is
/// kept (it hasn't been read yet, or changed since).
pub fn holds(id: &str, uri: &str) -> Option<bool> {
    current(id).map(|k| k.items.iter().any(|i| i == uri))
}

pub(crate) fn keep(id: &str, revision: &[u8], entries: Vec<Item>) {
    // (Just read: current, as of now.)
    note_latest(id, revision, Some(entries.len()));
    let (items, added) = entries.into_iter().unzip();
    let copy = Kept { revision: hex(revision), items, added };
    save(|s| drop(s.lists.insert(id.to_owned(), copy)));
}

/// What the playlist `id` lists, kept up to date: from the copy here when it is
/// current, else by asking Spotify what changed since the copy, else by reading it
/// whole. Says too whether Spotify was asked.
pub async fn listing(session: &Session, id: &str) -> Result<(Listing, bool), String> {
    let whole = {
        let mut w = WHOLE.lock().unwrap_or_else(|e| e.into_inner());
        let asked = w.iter().any(|x| x == id);
        w.retain(|x| x != id);
        asked
    };
    // A copy kept before the items' dates were is read whole once, for them: changes
    // laid over it would leave its songs undated for good.
    let whole = whole || kept(|all| all.get(id).is_some_and(|k| k.added.len() != k.items.len()));
    if whole {
        let (items, revision) = shelf::playlist_items(session, id).await?;
        keep(id, &revision, items.clone());
        save(|s| s.read_whole += 1);
        return Ok((Listing::of(&items), true));
    }
    if let Some(copy) = current(id).filter(|_| lately(id)) {
        return Ok((Listing::of(&copy.entries()), false));
    }
    let want = latest(id).and_then(|l| l.1);
    if let Some(copy) = kept(|all| all.get(id).cloned()) {
        match changes(session, id, &unhex(&copy.revision)).await {
            Some(Changes::Ops(ops, to)) => match apply(copy.entries(), &ops) {
                Some(items) if want.is_none_or(|n| n == items.len()) => {
                    log::info!("lists: brought a playlist up to date from {} changes", ops.len());
                    keep(id, &to, items.clone());
                    save(|s| s.by_changes += 1);
                    return Ok((Listing::of(&items), true));
                }
                _ => log::info!("lists: a playlist's changes couldn't be laid over the copy; reading it whole"),
            },
            Some(Changes::Whole(items, to)) => {
                keep(id, &to, items.clone());
                return Ok((Listing::of(&items), true));
            }
            None => {}
        }
        // Spotify couldn't say what changed: the copy's last songs on are read again,
        // which catches songs added and recent ones changed.
        let from = copy.items.len().saturating_sub(TAIL);
        if let Some((fetched, total, to)) = read_from(session, id, from).await {
            if let Some(items) = with_tail(copy.entries(), from, fetched, total).filter(|items| want.is_none_or(|n| n == items.len())) {
                log::info!("lists: brought a playlist up to date from its last songs");
                keep(id, &to, items.clone());
                save(|s| s.by_tail += 1);
                return Ok((Listing::of(&items), true));
            }
            log::info!("lists: a playlist changed before its last songs; reading it whole");
        }
    }
    let (items, revision) = shelf::playlist_items(session, id).await?;
    keep(id, &revision, items.clone());
    save(|s| s.read_whole += 1);
    Ok((Listing::of(&items), true))
}

/// `--probe-sync`: for up to three kept playlists, whether Spotify gives their changes
/// in each revision form, and whether their last songs can be read. Prints only
/// counts and what Spotify answered, never names or ids.
pub async fn probe(session: &Session) {
    let ids: Vec<(String, Kept)> = kept(|all| all.iter().take(3).map(|(id, k)| (id.clone(), k.clone())).collect());
    if ids.is_empty() {
        return println!("no playlists kept yet: start noobify signed in first, and wait a minute");
    }
    for (n, (id, copy)) in ids.iter().enumerate() {
        let n = n + 1;
        for form in 0..FORMS {
            let Some(rev) = revision_as(form, &unhex(&copy.revision)) else { continue };
            let endpoint = format!("/playlist/v2/playlist/{id}/diff?revision={rev}&handlesContent=");
            match session.spclient().request(&http::Method::GET, &endpoint, None, None).await {
                Ok(body) => match read_changes(&body) {
                    Some(Changes::Ops(ops, _)) => println!("playlist {n}, form {form}: CHANGES OK, {} changes", ops.len()),
                    Some(Changes::Whole(items, _)) => println!("playlist {n}, form {form}: answered with the whole list, {} items", items.len()),
                    None => println!("playlist {n}, form {form}: answered ({} bytes) but not readable", body.len()),
                },
                Err(e) => println!("playlist {n}, form {form}: refused: {}", e.to_string().chars().take(100).collect::<String>()),
            }
        }
        let from = copy.items.len().saturating_sub(TAIL);
        match read_from(session, id, from).await {
            Some((fetched, total, _)) => println!(
                "playlist {n}, last songs: OK, {} read of {total}; {}",
                fetched.len(),
                if with_tail(copy.entries(), from, fetched, total).is_some() { "lays over the copy" } else { "changed further up" }
            ),
            None => println!("playlist {n}, last songs: not given"),
        }
    }
}

/// How many of a copy's last songs are read again when Spotify can't say what changed.
const TAIL: usize = 20;

/// Reads the playlist `id` from the index `from` to its end, a page at a time: those
/// items, how many it has in all, and its revision. `None` when it couldn't be read.
async fn read_from(session: &Session, id: &str, from: usize) -> Option<(Vec<Item>, usize, Vec<u8>)> {
    const PAGE: usize = 100;
    let mut items = Vec::new();
    let mut revision = None;
    loop {
        let endpoint = format!("/playlist/v2/playlist/{id}?from={}&length={PAGE}", from + items.len());
        let body = match session.spclient().request(&http::Method::GET, &endpoint, None, None).await {
            Ok(body) => body,
            Err(e) => {
                log::info!("lists: a playlist's last songs not given: {}", e.to_string().chars().take(120).collect::<String>());
                return None;
            }
        };
        let total = shelf::number(&body, 2)? as usize;
        let at = shelf::inner(&body, 1).first().map(|r| r.to_vec())?;
        // (It changed while being read page by page: start over whole instead.)
        if revision.as_ref().is_some_and(|r| *r != at) {
            return None;
        }
        revision = Some(at);
        let page = shelf::inner(&body, 5).first().map(|c| entries(c)).unwrap_or_default();
        let got = page.len();
        items.extend(page);
        if from + items.len() >= total || got == 0 {
            return (from + items.len() == total).then_some((items, total, revision?));
        }
    }
}

/// The items of a list of items (`ListItems`).
fn entries(contents: &[u8]) -> Vec<Item> {
    shelf::inner(contents, 3).into_iter().map(entry).collect()
}

/// One `Item`: its uri, and when it was put in (its attributes' timestamp, in ms).
fn entry(item: &[u8]) -> Item {
    let uri = String::from_utf8_lossy(shelf::inner(item, 1).first().copied().unwrap_or_default()).into_owned();
    let at = shelf::inner(item, 2).first().and_then(|attributes| shelf::number(attributes, 2)).unwrap_or(0) / 1000;
    (uri, at)
}

/// A copy with everything from the index `from` on swapped for what Spotify lists
/// there now (`fetched`, of a playlist `total` long): `None` when the songs before
/// `from` can't be taken as unchanged. That is when the first song read again isn't
/// the one the copy has there: songs were added or taken out further up, moving
/// everything along.
fn with_tail(mut copy: Vec<Item>, from: usize, fetched: Vec<Item>, total: usize) -> Option<Vec<Item>> {
    if from > copy.len() || from + fetched.len() != total || fetched.iter().any(|(u, _)| u.is_empty()) {
        return None;
    }
    if let Some((anchor, _)) = copy.get(from) {
        if fetched.first().map(|(u, _)| u) != Some(anchor) {
            return None;
        }
    }
    copy.truncate(from);
    copy.extend(fetched);
    Some(copy)
}

/// What Spotify says changed in a playlist since a revision.
enum Changes {
    /// These changes, which lead to this revision.
    Ops(Vec<Op>, Vec<u8>),
    /// The playlist whole, as it is now (Spotify sends this when the revision asked
    /// about is too old to tell the changes from).
    Whole(Vec<Item>, Vec<u8>),
}

#[derive(Debug, PartialEq)]
enum Op {
    /// Items put in at an index (`None`: at the end).
    Add(Option<usize>, Vec<Item>),
    /// Items taken out: from an index, how many.
    Rem(usize, usize),
    /// A change that doesn't touch which items there are or their order.
    Other,
    /// A change not laid over a copy here (items moved, or their uris changed): the
    /// playlist is read whole instead.
    Unsure,
}

/// The ways Spotify might be given a revision to diff from; which one it takes is
/// remembered (on disk too) after the first that works.
static FORM: AtomicUsize = AtomicUsize::new(usize::MAX);
const FORMS: usize = 2;

fn known_form() -> Option<usize> {
    match FORM.load(Ordering::Relaxed) {
        f if f < FORMS => Some(f),
        _ => store(|s| s.form).filter(|f| *f < FORMS),
    }
}

fn revision_as(form: usize, revision: &[u8]) -> Option<String> {
    let counter = u32::from_be_bytes(revision.get(..4)?.try_into().ok()?);
    Some(match form {
        // "counter,hash", as Spotify writes revisions out.
        0 => format!("{counter}%2C{}", hex(&revision[4..])),
        _ => crate::api::encode(&base64(revision)),
    })
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Asks Spotify what changed in the playlist `id` since `revision`: `None` when it
/// couldn't say.
async fn changes(session: &Session, id: &str, revision: &[u8]) -> Option<Changes> {
    // Neither way worked this time: playlists that changed are read whole, as before.
    if FORM.load(Ordering::Relaxed) == FORMS {
        return None;
    }
    let known = known_form();
    let forms: Vec<usize> = match known {
        Some(f) => vec![f],
        None => (0..FORMS).collect(),
    };
    for form in forms {
        let endpoint = format!("/playlist/v2/playlist/{id}/diff?revision={}&handlesContent=", revision_as(form, revision)?);
        match session.spclient().request(&http::Method::GET, &endpoint, None, None).await {
            Ok(body) => {
                let read = read_changes(&body);
                if read.is_some() && known != Some(form) {
                    log::info!("lists: Spotify gives a playlist's changes (revision form {form})");
                    FORM.store(form, Ordering::Relaxed);
                    save(|s| s.form = Some(form));
                }
                return read;
            }
            Err(e) => log::info!("lists: changes not given (revision form {form}): {}", e.to_string().chars().take(120).collect::<String>()),
        }
    }
    if known.is_none() {
        FORM.store(FORMS, Ordering::Relaxed);
    }
    None
}

/// Reads Spotify's answer (`SelectedListContent`): its diff, or the playlist whole.
fn read_changes(body: &[u8]) -> Option<Changes> {
    let revision = shelf::inner(body, 1).first().map(|r| r.to_vec());
    if let Some(diff) = shelf::inner(body, 6).first() {
        let to = shelf::inner(diff, 3).first().map(|r| r.to_vec()).or(revision)?;
        return Some(Changes::Ops(shelf::inner(diff, 2).into_iter().map(read_op).collect(), to));
    }
    let contents = shelf::inner(body, 5).first().copied()?;
    // (A list sent in part can't stand for the whole.)
    if shelf::number(contents, 2).unwrap_or(0) != 0 {
        return None;
    }
    Some(Changes::Whole(entries(contents), revision?))
}

fn read_op(op: &[u8]) -> Op {
    let flag = |m: &[u8], n| shelf::number(m, n).unwrap_or(0) != 0;
    match shelf::number(op, 1) {
        Some(2) => {
            let Some(add) = shelf::inner(op, 2).first().copied() else { return Op::Unsure };
            let items: Vec<Item> = shelf::inner(add, 2).into_iter().map(entry).collect();
            // Put in next to a given item rather than at an index: read whole instead.
            if !shelf::inner(add, 6).is_empty() || !shelf::inner(add, 7).is_empty() || items.iter().any(|(u, _)| u.is_empty()) {
                return Op::Unsure;
            }
            if flag(add, 5) {
                Op::Add(Some(0), items)
            } else if flag(add, 4) {
                Op::Add(None, items)
            } else {
                Op::Add(Some(shelf::number(add, 1).unwrap_or(0) as usize), items)
            }
        }
        Some(3) => {
            let Some(rem) = shelf::inner(op, 3).first().copied() else { return Op::Unsure };
            if flag(rem, 7) || shelf::number(rem, 2).is_none() {
                return Op::Unsure;
            }
            Op::Rem(shelf::number(rem, 1).unwrap_or(0) as usize, shelf::number(rem, 2).unwrap_or(0) as usize)
        }
        Some(5 | 6) => Op::Other,
        _ => Op::Unsure,
    }
}

/// Lays changes over a copy: `None` when one can't be, with certainty.
fn apply(mut items: Vec<Item>, ops: &[Op]) -> Option<Vec<Item>> {
    for op in ops {
        match op {
            Op::Add(at, new) => {
                let at = at.unwrap_or(items.len());
                if at > items.len() {
                    return None;
                }
                items.splice(at..at, new.iter().cloned());
            }
            Op::Rem(from, n) => {
                if from + n > items.len() {
                    return None;
                }
                items.drain(*from..from + n);
            }
            Op::Other => {}
            Op::Unsure => return None,
        }
    }
    Some(items)
}

#[cfg(test)]
mod tests {
    use super::{Op, apply};

    #[test]
    fn a_playlists_changes_are_laid_over_the_copy_kept() {
        let s = |v: &[&str]| v.iter().map(|x| (x.to_string(), 0)).collect::<Vec<_>>();
        let copy = s(&["a", "b", "c"]);
        assert_eq!(apply(copy.clone(), &[Op::Add(None, s(&["d"]))]), Some(s(&["a", "b", "c", "d"])));
        assert_eq!(apply(copy.clone(), &[Op::Add(Some(0), s(&["z"])), Op::Rem(2, 1)]), Some(s(&["z", "a", "c"])));
        assert_eq!(apply(copy.clone(), &[Op::Other, Op::Rem(0, 3)]), Some(s(&[])));
        // What can't be laid over with certainty isn't guessed at.
        assert_eq!(apply(copy.clone(), &[Op::Unsure]), None);
        assert_eq!(apply(copy.clone(), &[Op::Rem(2, 5)]), None);
        assert_eq!(apply(copy, &[Op::Add(Some(9), s(&["x"]))]), None);
    }

    #[test]
    fn a_copys_last_songs_are_swapped_for_spotifys() {
        use super::with_tail;
        let s = |v: &[&str]| v.iter().map(|x| (x.to_string(), 0)).collect::<Vec<_>>();
        let copy = s(&["a", "b", "c", "d"]);
        // Two added at the end, and a recent one swapped.
        assert_eq!(with_tail(copy.clone(), 2, s(&["c", "x", "e", "f"]), 6), Some(s(&["a", "b", "c", "x", "e", "f"])));
        // The last ones taken out.
        assert_eq!(with_tail(copy.clone(), 2, s(&["c"]), 3), Some(s(&["a", "b", "c"])));
        // One taken out further up moves everything along: not guessed at.
        assert_eq!(with_tail(copy.clone(), 2, s(&["d"]), 3), None);
        // Spotify's count doesn't add up.
        assert_eq!(with_tail(copy.clone(), 2, s(&["c", "d"]), 5), None);
        // A copy shorter than the songs read again: all of it read.
        assert_eq!(with_tail(s(&[]), 0, s(&["a"]), 1), Some(s(&["a"])));
    }

    #[test]
    fn spotifys_changes_are_read_from_its_answer() {
        // An answer holding a diff of one song put at the end, then one taken out.
        fn field(n: u64, body: &[u8]) -> Vec<u8> {
            let mut out = vec![(n << 3 | 2) as u8, body.len() as u8];
            out.extend_from_slice(body);
            out
        }
        fn num(n: u64, v: u8) -> Vec<u8> {
            vec![(n << 3) as u8, v]
        }
        // (Put in on May 11, 2018: its timestamp is in ms, a varint.)
        let mut stamp = vec![2 << 3];
        let mut ms = 1_526_040_000_000u64;
        while ms >= 0x80 {
            stamp.push(ms as u8 | 0x80);
            ms >>= 7;
        }
        stamp.push(ms as u8);
        let item = [field(1, b"spotify:track:new"), field(2, &stamp)].concat();
        let add = [field(2, &item), num(4, 1)].concat();
        let op_add = [num(1, 2), field(2, &add)].concat();
        let rem = [num(1, 0), num(2, 1)].concat();
        let op_rem = [num(1, 3), field(3, &rem)].concat();
        let diff = [field(1, b"old"), field(2, &op_add), field(2, &op_rem), field(3, b"new-revision")].concat();
        let body = [field(1, b"new-revision"), field(6, &diff)].concat();
        match super::read_changes(&body) {
            Some(super::Changes::Ops(ops, to)) => {
                assert_eq!(ops, vec![Op::Add(None, vec![("spotify:track:new".into(), 1_526_040_000)]), Op::Rem(0, 1)]);
                assert_eq!(to, b"new-revision");
            }
            _ => panic!("the diff is read"),
        }
        assert_eq!(super::base64(b"Man"), "TWFu");
        assert_eq!(super::base64(b"Ma"), "TWE=");
        assert_eq!(super::revision_as(0, &[0, 0, 0, 7, 0xab, 0xcd]).as_deref(), Some("7%2Cabcd"));
    }
}
