//! The listener's Spotify library, read by way of the playback session: their
//! playlists, liked songs, saved albums and followed artists.
//!
//! The Web API has all of this too, but Spotify limits how often an app may ask it,
//! and noobify's built-in sign-in shares its allowance with every other program that
//! signs in the same way: it can be shut for hours. The session is what the Spotify
//! player itself reads its library through, and is not counted that way.

use crate::Locked;
use librespot_core::Session;

/// One field of a protobuf message: its number and what it holds.
pub(crate) enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

/// The fields of a protobuf message, in the order they come. (The two messages read
/// here are not among those librespot has types for.)
pub(crate) fn fields(mut bytes: &[u8]) -> Vec<(u64, Field<'_>)> {
    fn varint(bytes: &mut &[u8]) -> Option<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = bytes.split_first()?;
            *bytes = rest;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    let mut found = Vec::new();
    while let Some(tag) = varint(&mut bytes) {
        let field = match tag & 7 {
            0 => varint(&mut bytes).map(Field::Number),
            2 => varint(&mut bytes).and_then(|len| {
                let (taken, rest) = bytes.split_at_checked(len as usize)?;
                bytes = rest;
                Some(Field::Bytes(taken))
            }),
            fixed @ (1 | 5) => bytes.split_at_checked(if fixed == 1 { 8 } else { 4 }).map(|(_, rest)| {
                bytes = rest;
                Field::Number(0)
            }),
            _ => None,
        };
        let Some(field) = field else { break };
        found.push((tag >> 3, field));
    }
    found
}

/// The text in field `number`, or nothing.
fn text(message: &[u8], number: u64) -> String {
    inner(message, number).first().map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
}

/// The number in field `number`, if there is one.
pub(crate) fn number(message: &[u8], number: u64) -> Option<u64> {
    fields(message).into_iter().find_map(|(n, f)| match f {
        Field::Number(v) if n == number => Some(v),
        _ => None,
    })
}

/// Every length-delimited field `number` of a message.
pub(crate) fn inner(message: &[u8], number: u64) -> Vec<&[u8]> {
    fields(message).into_iter().filter_map(|(n, f)| match f {
        Field::Bytes(b) if n == number => Some(b),
        _ => None,
    }).collect()
}

/// Appends a text field to a message being written.
fn put(message: &mut Vec<u8>, number: u8, value: &str) {
    message.push(number << 3 | 2);
    let mut len = value.len();
    while len >= 0x80 {
        message.push(len as u8 | 0x80);
        len >>= 7;
    }
    message.push(len as u8);
    message.extend(value.as_bytes());
}

/// A playlist in the listener's library, as far as the list of them says.
pub struct Listed {
    pub id: String,
    pub name: String,
    /// Their user name, not what they are called.
    pub owner: String,
    pub art: Option<String>,
    /// When it was put in the list, in unix seconds (0 when not known).
    pub added: u64,
}

/// The listener's playlists, their own and the ones they follow, in their order.
pub async fn playlists(session: &Session) -> Result<Vec<Listed>, String> {
    let mut found = Vec::new();
    loop {
        let bytes = session.spclient().get_rootlist(found.len(), Some(200)).await.map_err(|e| e.to_string())?;
        let total = fields(&bytes).into_iter().find_map(|(n, f)| match f {
            Field::Number(v) if n == 2 => Some(v as usize),
            _ => None,
        });
        let Some(contents) = inner(&bytes, 5).first().copied() else { break };
        let (items, about) = (inner(contents, 3), inner(contents, 4));
        if items.is_empty() {
            break;
        }
        let before = found.len();
        for (i, item) in items.iter().enumerate() {
            let uri = text(item, 1);
            // (Folders are in the list too, as marks where one starts and ends.)
            let Some(id) = uri.strip_prefix("spotify:playlist:") else {
                found.push(None);
                continue;
            };
            let about = about.get(i).copied().unwrap_or_default();
            let attributes = inner(about, 2).first().copied().unwrap_or_default();
            // The largest picture named, or the one picture older playlists carry.
            let sized = inner(attributes, 13).into_iter().map(|size| (text(size, 1), text(size, 2))).filter(|(_, url)| !url.is_empty()).max_by_key(|(name, _)| match name.as_str() {
                "large" => 2,
                "default" => 3,
                _ => 1,
            });
            let own = inner(attributes, 3).first().filter(|p| !p.is_empty()).map(|p| format!("https://i.scdn.co/image/{}", p.iter().map(|b| format!("{b:02x}")).collect::<String>()));
            // (A playlist can have no name at all.)
            let name = Some(text(attributes, 1)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Untitled playlist".to_owned());
            // Its revision and length: what says whether the copy kept here is current
            // (see `lists`), without asking for the playlist itself.
            if let Some(revision) = inner(about, 1).first() {
                crate::lists::note_latest(id, revision, number(about, 3).map(|n| n as usize));
            }
            let added = inner(item, 2).first().and_then(|attributes| number(attributes, 2)).unwrap_or(0) / 1000;
            found.push(Some(Listed { id: id.to_owned(), name, owner: text(about, 5), art: sized.map(|(_, url)| url).or(own), added }));
        }
        if total.is_none_or(|total| found.len() >= total) || found.len() == before {
            break;
        }
    }
    Ok(found.into_iter().flatten().collect())
}

/// What the listener keeps of one kind, newest first, as (uri, when added in seconds):
/// `"collection"` is their liked songs and saved albums, `"artist"` who they follow.
pub async fn kept(session: &Session, set: &str) -> Result<Vec<(String, u64)>, String> {
    let mut found = kept_unsorted(session, set, false).await?;
    found.sort_by(|a, b| b.1.cmp(&a.1));
    Ok(found)
}

/// The collection's first page in the order Spotify sent it.
async fn kept_page_as_sent(session: &Session, set: &str) -> Result<Vec<(String, u64)>, String> {
    kept_unsorted(session, set, true).await
}

/// A collection as Spotify sends it, or only its first page (300) when `first`.
async fn kept_unsorted(session: &Session, set: &str, first: bool) -> Result<Vec<(String, u64)>, String> {
    let mut headers = http::HeaderMap::new();
    headers.insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static("application/vnd.collection-v2.spotify.proto"));
    let (mut found, mut page) = (Vec::new(), String::new());
    loop {
        let mut ask = Vec::new();
        put(&mut ask, 1, &session.username());
        put(&mut ask, 2, set);
        if !page.is_empty() {
            put(&mut ask, 3, &page);
        }
        ask.extend([4 << 3, 0xac, 0x02]); // 300 at a time
        let bytes = session.spclient().request(&http::Method::POST, "/collection/v2/paging", Some(headers.clone()), Some(&ask)).await.map_err(|e| e.to_string())?;
        for item in inner(&bytes, 1) {
            let (mut added, mut removed) = (0, false);
            for (n, f) in fields(item) {
                match f {
                    Field::Number(v) if n == 2 => added = v,
                    Field::Number(v) if n == 3 => removed = v != 0,
                    _ => {}
                }
            }
            if !removed {
                found.push((text(item, 1), added));
            }
        }
        page = text(&bytes, 2);
        if page.is_empty() || first {
            break;
        }
    }
    Ok(found)
}

/// Whether a page of the collection, as it came, runs newest first: only then is the
/// first page the newest songs of all (and not, say, the oldest, or no order at all).
fn newest_first(page: &[(String, u64)]) -> bool {
    page.windows(2).all(|w| w[0].1 >= w[1].1)
}

use crate::api::{Card, Track};
use librespot_core::SpotifyUri;
use librespot_metadata::Metadata;

/// Where Spotify keeps a picture, from the largest of the sizes it has (up to `most` wide).
fn picture<'a>(images: impl Iterator<Item = &'a librespot_metadata::image::Image>, most: i32) -> Option<String> {
    let pick = images.max_by_key(|im| im.width.min(most))?;
    Some(format!("https://i.scdn.co/image/{}", pick.id.to_base16().ok()?))
}

/// Runs `job` for each of `items`, two dozen at a time, keeping their order.
async fn each<T: Send + 'static, R: Send + 'static, F: Future<Output = Option<R>> + Send + 'static>(items: Vec<T>, job: impl Fn(T) -> F) -> Vec<R> {
    let mut done = Vec::with_capacity(items.len());
    let mut items = items.into_iter().peekable();
    while items.peek().is_some() {
        let mut jobs = tokio::task::JoinSet::new();
        for (i, item) in items.by_ref().take(24).enumerate() {
            let job = job(item);
            jobs.spawn(async move { (i, job.await) });
        }
        let mut got = jobs.join_all().await;
        got.sort_by_key(|g| g.0);
        done.extend(got.into_iter().filter_map(|g| g.1));
    }
    done
}

/// What a person is called on Spotify, from their user name.
async fn called(session: &Session, user: &str) -> Option<String> {
    let bytes = session.spclient().get_user_profile(user, None, None).await.ok()?;
    let profile: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    profile["name"].as_str().filter(|name| !name.is_empty()).map(str::to_owned)
}

/// What the listener is called on Spotify.
pub async fn name(session: &Session) -> Option<String> {
    called(session, &session.username()).await
}

/// The library's sidebar: (playlists, saved albums, followed artists).
pub async fn library(session: &Session) -> Result<(Vec<Card>, Vec<Card>, Vec<Card>), String> {
    let (lists, kept_here, followed) = tokio::join!(playlists(session), kept(session, "collection"), kept(session, "artist"));
    let lists = lists?;
    // Who made each playlist, by the name they go by.
    let mut owners: Vec<String> = lists.iter().map(|l| l.owner.clone()).filter(|o| !o.is_empty()).collect();
    owners.sort();
    owners.dedup();
    let owners: std::collections::HashMap<String, String> = each(owners, |owner| {
        let session = session.clone();
        async move { Some((owner.clone(), called(&session, &owner).await?)) }
    })
    .await
    .into_iter()
    .collect();
    let playlists = each(lists, |list| {
        let (session, owner) = (session.clone(), owners.get(&list.owner).cloned().unwrap_or_default());
        async move {
            // One with no picture of its own shows the cover of its first song.
            let art = match list.art {
                Some(art) => Some(art),
                None => first_cover(&session, &list.id).await,
            };
            Some(Card { id: list.id, name: list.name, sub: owner, art, date: String::new(), by: Vec::new(), added: list.added, explicit: false })
        }
    })
    .await;
    // (Each with when it was saved or followed.)
    let uris = |found: &Result<Vec<(String, u64)>, String>, kind: &str| -> Vec<(SpotifyUri, u64)> { found.as_ref().map(Vec::as_slice).unwrap_or_default().iter().filter(|(uri, _)| uri.starts_with(kind)).filter_map(|(uri, at)| Some((SpotifyUri::from_uri(uri).ok()?, *at))).collect() };
    let albums = each(uris(&kept_here, "spotify:album:"), |(uri, added)| {
        let session = session.clone();
        async move {
            let album = librespot_metadata::Album::get(&session, &uri).await.ok()?;
            Some(Card {
                id: uri.to_id().ok()?,
                name: album.name.clone(),
                sub: album.artists.0.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                art: picture(album.covers.0.iter().chain(album.cover_group.0.iter()), 320),
                date: format!("{:04}-{:02}-{:02}", album.date.year(), album.date.month() as u8, album.date.day()),
                by: album.artists.0.iter().map(|a| (a.name.clone(), a.id.to_id().unwrap_or_default())).collect(),
                added,
                explicit: false,
            })
        }
    })
    .await;
    let artists = each(uris(&followed, "spotify:artist:"), |(uri, added)| {
        let session = session.clone();
        async move {
            let artist = librespot_metadata::Artist::get(&session, &uri).await.ok()?;
            Some(Card { id: uri.to_id().ok()?, name: artist.name.clone(), sub: "Artist".into(), art: picture(artist.portraits.0.iter().chain(artist.portrait_group.0.iter()), 320), date: String::new(), by: Vec::new(), added, explicit: false })
        }
    })
    .await;
    Ok((playlists, albums, artists))
}

/// The cover of a playlist's first song.
async fn first_cover(session: &Session, id: &str) -> Option<String> {
    let uri = SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).ok()?;
    let list = librespot_metadata::Playlist::get(session, &uri).await.ok()?;
    let first = list.tracks().find(|u| matches!(u, SpotifyUri::Track { .. }))?.clone();
    crate::player::tracks_of(session, &[first]).await.pop()?.art_big
}

/// Spotify's own lyrics for one of its songs (`id`), each line with its time when
/// Spotify has them timed.
pub async fn lyrics(session: &Session, id: &str) -> Option<Vec<(Option<u32>, String)>> {
    let id = librespot_core::SpotifyId::from_base62(id).ok()?;
    let bytes = session.spclient().get_lyrics(&id).await.ok()?;
    let found: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let timed = found["lyrics"]["syncType"] == "LINE_SYNCED";
    let lines: Vec<(Option<u32>, String)> = found["lyrics"]["lines"]
        .as_array()?
        .iter()
        .map(|line| {
            let words = line["words"].as_str().unwrap_or_default().trim();
            // (A lone note marks a stretch with no words; here that is an empty line.)
            let at = line["startTimeMs"].as_str().and_then(|ms| ms.parse().ok()).filter(|_| timed);
            (at, if words.chars().all(|c| c == '♪' || c.is_whitespace()) { String::new() } else { words.to_owned() })
        })
        .collect();
    (!lines.is_empty()).then_some(lines)
}

/// The listener's liked songs, newest first: each one's uri and when it was liked
/// (unix seconds).
pub async fn liked_timed(session: &Session) -> Result<Vec<(String, u64)>, String> {
    Ok(kept(session, "collection").await?.into_iter().filter(|(uri, _)| uri.starts_with("spotify:track:")).collect())
}

/// What a playlist lists, as far as it can be shown: its songs by uri in order (local
/// files among them, see `local_song`), when each was put in (unix seconds, 0 when not
/// known: beside `uris`), and how many podcast episodes it also has.
pub struct Listing {
    pub uris: Vec<String>,
    pub added: Vec<u64>,
    pub episodes: usize,
}

impl Listing {
    /// A line for the page on what it shows differently from Spotify, or nothing.
    pub fn note(&self) -> String {
        let local = self.uris.iter().filter(|u| u.starts_with("spotify:local:")).count();
        let plural = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let mut said = Vec::new();
        if local > 0 {
            said.push(format!("{} from your computer {} played from YouTube", plural(local, "local file"), if local == 1 { "is" } else { "are" }));
        }
        if self.episodes > 0 {
            said.push(format!("{} {} not shown", plural(self.episodes, "podcast episode"), if self.episodes == 1 { "is" } else { "are" }));
        }
        if said.is_empty() { String::new() } else { format!("{}.", said.join(" · ")) }
    }
}

impl Listing {
    /// What a playlist lists, from all its items (songs, local files and episodes,
    /// each with when it was put in).
    pub fn of(items: &[(String, u64)]) -> Self {
        let episodes = items.iter().filter(|(u, _)| u.starts_with("spotify:episode:")).count();
        let (uris, added) = items.iter().filter(|(u, _)| u.starts_with("spotify:track:") || u.starts_with("spotify:local:")).cloned().unzip();
        Listing { uris, added, episodes }
    }
}

/// All of a playlist's items by uri, in its order, however long it is, each with when
/// it was put in (unix seconds), and its revision: one request. (Kept and brought up
/// to date by `lists`, which is what asks for this.)
pub async fn playlist_items(session: &Session, id: &str) -> Result<(Vec<(String, u64)>, Vec<u8>), String> {
    use librespot_metadata::{Metadata, Playlist};
    let uri = SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).map_err(|e| e.to_string())?;
    // Spotify refuses a playlist its owner deleted or made private, though it
    // stays in the lists of those who followed it.
    let list = Playlist::get(session, &uri).await.map_err(|e| {
        let said = e.to_string();
        if said.contains("403") || said.contains("404") || said.contains("Permission denied") || said.contains("not found") { crate::PLAYLIST_GONE.to_owned() } else { said }
    })?;
    let items = list.contents.items.iter().filter_map(|item| Some((item.id.to_uri().ok()?, item.attributes.timestamp.as_timestamp_ms().max(0) as u64 / 1000)));
    Ok((items.collect(), list.revision.clone()))
}

/// A local file in a playlist (`spotify:local:artist:album:title:seconds`, each part
/// written as a web address writes it): Spotify plays it from the listener's own
/// folders, which noobify has no list of, so it is matched on YouTube by its name.
pub fn local_song(uri: &str) -> Option<Track> {
    let parts: Vec<&str> = uri.strip_prefix("spotify:local:")?.split(':').collect();
    let [artist, album, title, secs] = parts[..] else { return None };
    let text = |s: &str| {
        let s = s.replace('+', " ");
        let bytes = s.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut i = 0;
        while i < bytes.len() {
            match (bytes[i], bytes.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok())) {
                (b'%', Some(b)) => {
                    out.push(b);
                    i += 3;
                }
                (b, _) => {
                    out.push(b);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).trim().to_owned()
    };
    let name = text(title);
    Some(Track {
        uri: uri.to_owned(),
        name: if name.is_empty() { "Local file".to_owned() } else { name },
        artists: text(artist),
        album: text(album),
        duration_ms: secs.parse::<u32>().unwrap_or(0) * 1000,
        ..Default::default()
    })
}

/// Marks a page as loading songs right now: the library being filled in behind
/// steps aside for a few seconds (see `fill`).
pub fn busy() {
    BUSY.store(crate::now_secs(), std::sync::atomic::Ordering::Relaxed);
}

static BUSY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The library being filled in behind, as (songs done, songs to do), for the sidebar.
pub static FILLING: std::sync::Mutex<Option<(usize, usize)>> = std::sync::Mutex::new(None);

/// Looks up and keeps every song of the library not looked up before, so each
/// playlist and the liked songs open whole straight away. Quietly: a few at a time,
/// waiting while a page loads its own songs or a song is starting, and saying how
/// far it is in the sidebar when there are many.
pub fn fill(player: &crate::player::PlayerHandle, uris: Vec<String>) {
    use std::time::Duration;
    if uris.is_empty() {
        return;
    }
    let total = uris.len();
    let _over = FillOver;
    for (n, some) in uris.chunks(50).enumerate() {
        *FILLING.locked() = Some((n * 50, total));
        while crate::now_secs().saturating_sub(BUSY.load(std::sync::atomic::Ordering::Relaxed)) < 4 || player.state.locked().loading {
            std::thread::sleep(Duration::from_millis(500));
        }
        if player.through(|session| async move { songs(&session, some).await }).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The filling in is over however it ended, a crash too: the sidebar says no more of it.
struct FillOver;

impl Drop for FillOver {
    fn drop(&mut self) {
        *FILLING.locked() = None;
    }
}

#[cfg(test)]
#[test]
fn a_filling_in_that_crashes_is_not_said_to_go_on() {
    let crashed = std::thread::spawn(|| {
        let _over = FillOver;
        *FILLING.locked() = Some((50, 400));
        std::panic::resume_unwind(Box::new("made to"));
    });
    assert!(crashed.join().is_err());
    assert_eq!(*FILLING.locked(), None);
}

/// A playlist's name, description and picture, for one opened from a link.
pub async fn about_playlist(session: &Session, id: &str) -> Result<(String, String, Option<String>), String> {
    let uri = SpotifyUri::from_uri(&format!("spotify:playlist:{id}")).map_err(|e| e.to_string())?;
    let list = librespot_metadata::Playlist::get(session, &uri).await.map_err(|e| {
        let said = e.to_string();
        if said.contains("403") || said.contains("404") || said.contains("Permission denied") || said.contains("not found") { crate::PLAYLIST_GONE.to_owned() } else { said }
    })?;
    let a = &list.attributes;
    let name = Some(a.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Untitled playlist".to_owned());
    let mut art = (!a.picture.is_empty()).then(|| format!("https://i.scdn.co/image/{}", a.picture.iter().map(|b| format!("{b:02x}")).collect::<String>()));
    if art.is_none() {
        let first = list.tracks().find(|u| matches!(u, SpotifyUri::Track { .. })).cloned();
        if let Some(first) = first {
            art = crate::player::tracks_of(session, &[first]).await.pop().and_then(|t| t.art_big);
        }
    }
    Ok((name, a.description.clone(), art))
}

/// The newest of the liked songs, from one page of the collection: a list of 4000
/// takes 14 pages, and the Liked Songs page shows these while the rest are read.
/// Empty when that page doesn't come newest first, so is not sure to be the newest:
/// shown first, older songs would sit above the whole list once it is read.
pub async fn liked_first(session: &Session) -> Result<Vec<(String, u64)>, String> {
    let page = kept_page_as_sent(session, "collection").await?;
    if !newest_first(&page) {
        crate::trace("liked: the collection's first page isn't newest first; reading it all before showing any");
        return Ok(Vec::new());
    }
    Ok(page.into_iter().filter(|(uri, _)| uri.starts_with("spotify:track:")).collect())
}

type Liked = (std::time::Instant, std::sync::Arc<Vec<String>>, std::sync::Arc<Vec<(String, u64)>>);
static LIKED: std::sync::Mutex<Option<Liked>> = std::sync::Mutex::new(None);

/// Forgets the liked songs read last, so the next look reads them from Spotify again
/// (the Liked Songs page's refresh).
pub fn forget_liked() {
    *LIKED.locked() = None;
}

/// How many songs are liked on Spotify, as last read (`None`: not read yet this run).
pub fn liked_count() -> Option<usize> {
    LIKED.locked().as_ref().map(|l| l.1.len())
}

/// `liked_shared` with when each was liked.
pub fn liked_timed_shared(player: &crate::player::PlayerHandle) -> Result<std::sync::Arc<Vec<(String, u64)>>, String> {
    liked_shared(player)?;
    LIKED.locked().as_ref().map(|l| l.2.clone()).ok_or_else(|| "Spotify's liked songs couldn't be read".to_owned())
}

/// The liked songs, read once and shared for a few minutes: every page that opens asks
/// which of its songs are liked, and each of them reading the whole collection again
/// (fourteen pages for 4000 songs) crowded out the Liked Songs page itself. Asked
/// while a read is under way, it waits for that read rather than starting another.
pub fn liked_shared(player: &crate::player::PlayerHandle) -> Result<std::sync::Arc<Vec<String>>, String> {
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    static READING: Mutex<()> = Mutex::new(());
    let fresh = || LIKED.locked().as_ref().filter(|(at, _, _)| at.elapsed() < Duration::from_secs(300)).map(|(_, l, _)| l.clone());
    if let Some(l) = fresh() {
        return Ok(l);
    }
    let _one = READING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(l) = fresh() {
        return Ok(l);
    }
    let timed = Arc::new(player.through(|session| async move { liked_timed(&session).await })??);
    let l = Arc::new(timed.iter().map(|(uri, _)| uri.clone()).collect::<Vec<_>>());
    *LIKED.locked() = Some((Instant::now(), l.clone(), timed));
    Ok(l)
}

/// The songs behind some of those uris.
/// Songs by uri, in the order given, gaps and all (see `Track::unloaded`): Spotify's
/// described, local files made from their names.
pub async fn songs(session: &Session, uris: &[String]) -> Vec<Track> {
    let spotify: Vec<SpotifyUri> = uris.iter().filter(|u| u.starts_with("spotify:track:")).filter_map(|uri| SpotifyUri::from_uri(uri).ok()).collect();
    let mut described = crate::player::tracks_or_gaps(session, &spotify).await.into_iter();
    uris.iter()
        .filter_map(|uri| if uri.starts_with("spotify:track:") { if SpotifyUri::from_uri(uri).is_ok() { described.next() } else { None } } else { local_song(uri) })
        .collect()
}

#[cfg(test)]
mod listing_tests {
    use super::*;

    #[test]
    fn a_local_file_is_read_from_its_uri() {
        let t = local_song("spotify:local:Burial:Untrue:Archangel+%28Live%29:238").unwrap();
        assert_eq!((t.name.as_str(), t.artists.as_str(), t.album.as_str(), t.duration_ms), ("Archangel (Live)", "Burial", "Untrue", 238_000));
        let bare = local_song("spotify:local:::Snomads+Island:127").unwrap();
        assert_eq!((bare.name.as_str(), bare.artists.as_str()), ("Snomads Island", ""));
        assert_eq!(local_song("spotify:local::::").unwrap().name, "Local file");
        assert!(local_song("spotify:track:4uLU6hMCjMI75M1A2tKUQC").is_none());
        // Played from YouTube by its name, under a key of its own.
        match crate::youtube::source_for(&t, false) {
            Some(crate::youtube::Source::Match(query, secs, key, _)) => assert!(query == "Burial - Archangel (Live)" && secs == 238 && key.starts_with("lo-")),
            _ => panic!("a local file is matched on YouTube"),
        }
    }

    #[test]
    fn the_note_says_what_is_shown_differently() {
        let l = |uris: &[&str], episodes| Listing { uris: uris.iter().map(|u| u.to_string()).collect(), added: vec![0; uris.len()], episodes };
        assert_eq!(l(&["spotify:track:a"], 0).note(), "");
        assert_eq!(l(&["spotify:local:a:b:c:1"], 0).note(), "1 local file from your computer is played from YouTube.");
        assert_eq!(l(&["spotify:local:a:b:c:1", "spotify:local:a:b:d:1"], 3).note(), "2 local files from your computer are played from YouTube · 3 podcast episodes are not shown.");
    }

    #[test]
    fn a_song_spotify_would_not_describe_is_a_gap_that_never_plays() {
        let gap = Track { uri: "spotify:track:4uLU6hMCjMI75M1A2tKUQC".into(), ..Default::default() };
        assert!(gap.unloaded());
        assert!(crate::youtube::source_for(&gap, true).is_none());
        assert!(!local_song("spotify:local::::1").unwrap().unloaded());
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_page_that_comes_newest_first_is_shown_first() {
        let page = |times: &[u64]| times.iter().map(|t| (format!("spotify:track:{t}"), *t)).collect::<Vec<_>>();
        assert!(super::newest_first(&page(&[30, 20, 20, 10])));
        assert!(!super::newest_first(&page(&[10, 20, 30])));
        assert!(!super::newest_first(&page(&[30, 10, 20])));
        assert!(super::newest_first(&page(&[])));
    }
}
