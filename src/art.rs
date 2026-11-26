//! Cover art: downloaded once, kept on disk, and held in memory only while in use.
//!
//! egui keeps every picture it has ever shown (the file, the decoded pixels and the
//! texture) until told otherwise, so a long session of browsing grows without limit.
//! Here the files live in a folder on disk, a few workers fetch them, and pictures
//! that have not been drawn for a while are dropped from memory again.
//!
//! A picture is held once, as a texture, at the size it is drawn: it is asked for by
//! its address and a size step (`sized`), decoded here scaled down to that step with
//! a fine filter, and the file and the pixels are let go once the texture is made
//! (egui's `reduce_texture_memory`). A cover drawn 200 pixels wide no longer holds
//! all of its 640, three times over; and scaled down here it is sharper than the
//! GPU's plain shrinking made it.

use crate::Locked;
use eframe::egui::{self, load};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Memory the pictures may take as textures before the least recently drawn ones
/// are dropped (and no more than `MOST` of them).
const BUDGET: usize = 48 * 1024 * 1024;
const MOST: usize = 400;

/// The limits in force: `BUDGET` and `MOST`, unless a test run sets others
/// (`NB_COVER_MB`, `NB_COVER_MOST`) to measure what a smaller cache costs.
fn limits() -> (usize, usize) {
    static AT: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    *AT.get_or_init(|| {
        let var = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<usize>().ok());
        (var("NB_COVER_MB").map_or(BUDGET, |mb| mb * 1024 * 1024), var("NB_COVER_MOST").unwrap_or(MOST))
    })
}

/// For `--trace`: how often a cover was drawn as its placeholder, and for how long,
/// split into pictures shown for the first time this session and ones shown before
/// but let go to keep within the limits (what a smaller cache costs).
#[derive(Default)]
struct Waits {
    since: HashMap<String, (Instant, bool)>,
    let_go: std::collections::HashSet<String>,
    /// [first time, again]: (count, total ms, longest ms, over a tenth of a second)
    seen: [(u32, u64, u64, u32); 2],
}

static WAITS: Mutex<Option<Waits>> = Mutex::new(None);

fn tracing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::args::all().any(|a| a == "--trace"))
}

fn waiting(uri: &str) {
    if tracing() {
        let mut w = WAITS.locked();
        let w = w.get_or_insert_with(Default::default);
        let again = w.let_go.contains(uri);
        w.since.entry(uri.to_owned()).or_insert((Instant::now(), again));
    }
}

fn shown(uri: &str) {
    if tracing() {
        let mut w = WAITS.locked();
        let w = w.get_or_insert_with(Default::default);
        if let Some((at, again)) = w.since.remove(uri) {
            let ms = at.elapsed().as_millis() as u64;
            let s = &mut w.seen[again as usize];
            *s = (s.0 + 1, s.1 + ms, s.2.max(ms), s.3 + (ms > 100) as u32);
        }
    }
}

/// The waits so far, for the memory line of `--trace`.
pub fn waits() -> String {
    let w = WAITS.locked();
    let Some(w) = w.as_ref() else { return String::new() };
    let part = |(n, total, most, slow): (u32, u64, u64, u32)| format!("{n} (avg {} ms, max {most}, >100ms {slow})", total / n.max(1) as u64);
    format!("covers: first {}, again {}, let go {}", part(w.seen[0]), part(w.seen[1]), w.let_go.len())
}
/// The sizes a picture is decoded at: the first at least as large as it is drawn.
const STEPS: [u32; 8] = [96, 160, 256, 384, 512, 768, 1024, 1536];
/// Disk space the saved covers may take: a twentieth of the song bank's size (half a
/// GB for the usual 10 GB), between half a GB and 2 GB. Kept like the bank: the
/// covers gone longest without being shown go first.
pub fn disk_limit(bank_gb: u32) -> u64 {
    (bank_gb as u64 * 50_000_000).clamp(500_000_000, 2_000_000_000)
}

/// Bytes saved since the folder was last tidied: it is tidied again past 20 MB, so
/// it keeps to its limit while noobify runs, not only at start.
static SAVED_SINCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Marks a kept file as used now (its time changed), which is what keeps it: Windows
/// mostly doesn't note when a file was last read.
pub fn used_now(file: &std::path::Path) {
    if let Ok(f) = std::fs::File::options().write(true).open(file) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

enum Entry {
    Pending,
    Ready(Arc<[u8]>),
    Failed(String, Instant),
}

type Entries = Arc<Mutex<HashMap<String, Entry>>>;

pub struct Loader {
    entries: Entries,
    /// Pictures to download.
    jobs: Sender<(String, egui::Context)>,
    /// Pictures already on disk: read by workers of their own, so a cover seen before
    /// never waits behind others being downloaded (coming back to a page after
    /// browsing elsewhere showed its covers loading for seconds).
    saved: Sender<(String, egui::Context)>,
}

fn dir() -> PathBuf {
    crate::config::dir().join("art")
}

/// Where a picture is kept on disk: named by a hash of its address.
fn file_for(url: &str) -> PathBuf {
    let hash = url.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    dir().join(format!("{hash:016x}"))
}

/// The address to draw `url` by when it fills `px` screen pixels at most (its width
/// or height, whichever is larger): the picture decoded at the next size step up, or
/// in full past the largest step.
pub fn sized(url: &str, px: f32) -> String {
    let url = big_enough(url, px);
    match STEPS.iter().find(|s| **s as f32 >= px) {
        Some(step) => format!("{url}#px={step}"),
        None => url.into_owned(),
    }
}

/// The address of the same picture at a size that fills `px` pixels, where its host
/// keeps it at several: a song's small cover (Spotify's is 64 pixels, kept in the
/// play history and queue) stretched over a large tile was blurred. The next size up
/// from the one needed, so it is only ever shrunk to fit.
pub fn big_enough(url: &str, px: f32) -> std::borrow::Cow<'_, str> {
    // Spotify: album covers at 64, 300 and 640; artists' pictures at 160, 320 and 640.
    const LADDERS: [&[(&str, f32)]; 2] = [
        &[("ab67616d00004851", 64.0), ("ab67616d00001e02", 300.0), ("ab67616d0000b273", 640.0)],
        &[("ab6761610000f178", 160.0), ("ab67616100005174", 320.0), ("ab6761610000e5eb", 640.0)],
    ];
    if url.contains("scdn.co/image/") {
        for ladder in LADDERS {
            if let Some(at) = ladder.iter().position(|(mark, _)| url.contains(mark)) {
                let want = ladder.iter().position(|(_, size)| *size >= px).unwrap_or(ladder.len() - 1);
                if want > at {
                    return url.replacen(ladder[at].0, ladder[want].0, 1).into();
                }
            }
        }
    }
    // SoundCloud: 100 ("large"), 300 and 500.
    if url.contains("sndcdn.com/") {
        for (mark, size) in [("-large.", 100.0), ("-t300x300.", 300.0)] {
            if url.contains(mark) && px > size {
                let to = if px > 300.0 { "-t500x500." } else { "-t300x300." };
                return url.replacen(mark, to, 1).into();
            }
        }
    }
    url.into()
}

/// The picture's own address, and the size it is to be decoded at.
/// Whether a picture's path (as after `file://`) is on one of this PC's drives: a
/// drive letter, never a network path or a device one (`\\server`, `//server`, `\\?\`).
fn on_own_drive(path: &str) -> bool {
    let path = path.strip_prefix('/').unwrap_or(path);
    let b = path.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'/' || b[2] == b'\\')
}

#[cfg(test)]
#[test]
fn only_pictures_on_this_pcs_drives_are_opened() {
    assert!(on_own_drive("/C:/Users/me/Music/cover.jpg") && on_own_drive("D:\\Music\\Album...\\cover.png"));
    for network in ["//evil/share/x.jpg", "\\\\evil\\share\\x.jpg", "/\\\\evil\\x", "\\\\?\\UNC\\evil\\x", "\\\\.\\pipe\\x", "evil/x.jpg", "/C:x", ""] {
        assert!(!on_own_drive(network), "{network}");
    }
}

fn plain(uri: &str) -> (&str, Option<u32>) {
    match uri.rsplit_once("#px=") {
        Some((url, px)) => (url, px.parse().ok()),
        None => (uri, None),
    }
}

fn fetch(url: &str) -> Result<Arc<[u8]>, String> {
    let file = file_for(url);
    if let Ok(bytes) = std::fs::read(&file) {
        used_now(&file);
        return Ok(bytes.into());
    }
    let mut response = crate::http::get(url).call().map_err(|e| e.to_string())?;
    let bytes = response.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    let _ = crate::config::save(file, &bytes);
    if SAVED_SINCE.fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed) > 20_000_000 {
        SAVED_SINCE.store(0, std::sync::atomic::Ordering::Relaxed);
        std::thread::spawn(tidy_disk);
    }
    Ok(bytes.into())
}

impl Loader {
    pub fn new() -> Self {
        let _ = std::fs::create_dir_all(dir());
        let entries: Entries = Default::default();
        let (jobs, queue) = channel::<(String, egui::Context)>();
        let (saved, saved_queue) = channel::<(String, egui::Context)>();
        let queue = Arc::new(Mutex::new(queue));
        let saved_queue = Arc::new(Mutex::new(saved_queue));
        for n in 0..8 {
            let (queue, entries) = (if n < 6 { queue.clone() } else { saved_queue.clone() }, entries.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok((url, ctx)) = queue.locked().recv() else { break };
                    let entry = match fetch(plain(&url).0) {
                        Ok(bytes) => Entry::Ready(bytes),
                        Err(e) => Entry::Failed(e, Instant::now()),
                    };
                    // Dropped from memory while it was on its way: leave it dropped.
                    if let Some(slot) = entries.locked().get_mut(&url) {
                        *slot = entry;
                    }
                    ctx.request_repaint();
                }
            });
        }
        std::thread::spawn(tidy_disk);
        Self { entries, jobs, saved }
    }
}

/// A cover's bytes, as it is drawn: from this PC's own drives (never a network path,
/// as above) or the web, kept on disk as any picture fetched. Off the UI thread.
pub fn picture(url: &str) -> Result<Arc<[u8]>, String> {
    let url = plain(url).0;
    match url.strip_prefix("file://") {
        Some(path) if on_own_drive(path) => std::fs::read(path).map(Into::into).map_err(|e| e.to_string()),
        Some(_) => Err("That picture isn't on this PC".into()),
        None if url.starts_with("https://") || url.starts_with("http://") => fetch(url),
        None => Err("That isn't a picture's address".into()),
    }
}

impl load::BytesLoader for Loader {
    fn id(&self) -> &str {
        "noobify::art"
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> load::BytesLoadResult {
        // A picture on this PC (the demo's covers, see `App::demo_art`).
        if let Some(path) = uri.strip_prefix("file://") {
            // Only a file on this PC's own drives: a network path (\\server\share)
            // would have Windows sign in to that server, handing it the user's sign-in.
            let path = plain(path).0;
            if !on_own_drive(path) {
                return Err(load::LoadError::NotSupported);
            }
            let bytes = std::fs::read(path).map_err(|e| load::LoadError::Loading(e.to_string()))?;
            return Ok(load::BytesPoll::Ready { size: None, bytes: load::Bytes::Shared(bytes.into()), mime: None });
        }
        if !uri.starts_with("http://") && !uri.starts_with("https://") {
            return Err(load::LoadError::NotSupported);
        }
        let mut entries = self.entries.locked();
        match entries.get(uri) {
            Some(Entry::Ready(bytes)) => return Ok(load::BytesPoll::Ready { size: None, bytes: load::Bytes::Shared(bytes.clone()), mime: None }),
            Some(Entry::Pending) => return Ok(load::BytesPoll::Pending { size: None }),
            // A failed download is tried again after a while (the network may be back).
            Some(Entry::Failed(why, at)) if at.elapsed() < Duration::from_secs(30) => return Err(load::LoadError::Loading(why.clone())),
            _ => {}
        }
        entries.insert(uri.to_owned(), Entry::Pending);
        let queue = if file_for(plain(uri).0).exists() { &self.saved } else { &self.jobs };
        let _ = queue.send((uri.to_owned(), ctx.clone()));
        Ok(load::BytesPoll::Pending { size: None })
    }

    fn forget(&self, uri: &str) {
        self.entries.locked().remove(uri);
    }

    fn forget_all(&self) {
        self.entries.locked().clear();
    }

    fn byte_size(&self) -> usize {
        self.entries.locked().values().map(|e| if let Entry::Ready(b) = e { b.len() } else { 0 }).sum()
    }
}

enum Picture {
    Pending,
    Ready(Arc<egui::ColorImage>),
    Failed(String),
}

/// Decodes the pictures asked for with a size step (`sized`), scaled down to it.
pub struct Shrink {
    pictures: Arc<Mutex<HashMap<String, Picture>>>,
    jobs: Sender<(String, Arc<[u8]>, u32, egui::Context)>,
}

impl Shrink {
    pub fn new() -> Self {
        let pictures: Arc<Mutex<HashMap<String, Picture>>> = Default::default();
        let (jobs, queue) = channel::<(String, Arc<[u8]>, u32, egui::Context)>();
        let queue = Arc::new(Mutex::new(queue));
        // Decoding is work for the CPU alone: a few at a time, off the window's thread.
        for _ in 0..3 {
            let (queue, pictures) = (queue.clone(), pictures.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok((uri, bytes, px, ctx)) = queue.locked().recv() else { break };
                    // (A cover is read only once its header says it is a picture of a size
                    // covers come in, and it takes no more than such a one to read: see
                    // `profile::read`.)
                    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
                    let done = match crate::profile::read(&bytes, &[Jpeg, Png, WebP, Gif], 6000, 256 << 20) {
                        Some(picture) => Picture::Ready(Arc::new(shrunk(picture, px))),
                        None => Picture::Failed("not a picture noobify reads".into()),
                    };
                    if let Some(slot) = pictures.locked().get_mut(&uri) {
                        *slot = done;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Self { pictures, jobs }
    }
}

/// `picture` no larger than `px` on its longer side (never made larger), as egui's.
fn shrunk(picture: image::DynamicImage, px: u32) -> egui::ColorImage {
    let rgba = picture.to_rgba8();
    let (w, h) = rgba.dimensions();
    let rgba = if w.max(h) > px {
        let scale = px as f32 / w.max(h) as f32;
        let (nw, nh) = (((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1));
        image::imageops::resize(&rgba, nw, nh, image::imageops::FilterType::CatmullRom)
    } else {
        rgba
    };
    let size = [rgba.width() as usize, rgba.height() as usize];
    egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw())
}

impl load::ImageLoader for Shrink {
    fn id(&self) -> &str {
        "noobify::shrink"
    }

    fn load(&self, ctx: &egui::Context, uri: &str, _: load::SizeHint) -> load::ImageLoadResult {
        let Some(px) = plain(uri).1 else { return Err(load::LoadError::NotSupported) };
        {
            let pictures = self.pictures.locked();
            match pictures.get(uri) {
                Some(Picture::Ready(image)) => {
                    shown(uri);
                    return Ok(load::ImagePoll::Ready { image: image.clone() });
                }
                Some(Picture::Pending) => return Ok(load::ImagePoll::Pending { size: None }),
                Some(Picture::Failed(why)) => return Err(load::LoadError::Loading(why.clone())),
                None => {}
            }
        }
        waiting(uri);
        match ctx.try_load_bytes(uri)? {
            load::BytesPoll::Pending { size } => Ok(load::ImagePoll::Pending { size }),
            load::BytesPoll::Ready { bytes, .. } => {
                let bytes: Arc<[u8]> = match bytes {
                    load::Bytes::Shared(shared) => shared,
                    load::Bytes::Static(once) => once.into(),
                };
                self.pictures.locked().insert(uri.to_owned(), Picture::Pending);
                let _ = self.jobs.send((uri.to_owned(), bytes, px, ctx.clone()));
                Ok(load::ImagePoll::Pending { size: None })
            }
        }
    }

    fn forget(&self, uri: &str) {
        self.pictures.locked().remove(uri);
    }

    fn forget_all(&self) {
        self.pictures.locked().clear();
    }

    fn byte_size(&self) -> usize {
        self.pictures.locked().values().map(|p| if let Picture::Ready(i) = p { i.pixels.len() * 4 } else { 0 }).sum()
    }
}

/// How much disk the saved covers use (with the kept lyrics and answers), counted at
/// most every few seconds.
pub fn disk_bytes() -> u64 {
    static LAST: Mutex<Option<(std::time::Instant, u64)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, bytes)) = *last {
        if at.elapsed() < std::time::Duration::from_secs(3) {
            return bytes;
        }
    }
    let size = |d: PathBuf| -> u64 { std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|f| Some(f.metadata().ok()?.len())).sum() };
    let bytes = size(dir()) + size(crate::config::dir().join("lyrics")) + size(crate::config::dir().join("pages"));
    *last = Some((std::time::Instant::now(), bytes));
    bytes
}

/// Deletes every saved cover. Ones on screen stay in memory and are saved again
/// the next time they are downloaded.
pub fn clear_disk() {
    for f in std::fs::read_dir(dir()).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(f.path());
    }
}

/// Removes the covers that have gone longest without being opened once the folder is
/// over its limit.
fn tidy_disk() {
    let Ok(listing) = std::fs::read_dir(dir()) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = listing
        .flatten()
        .filter_map(|f| {
            let meta = f.metadata().ok()?;
            Some((meta.modified().ok()?, meta.len(), f.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    let limit = disk_limit(crate::config::load().bank_gb);
    files.sort();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if std::fs::remove_file(path).is_ok() {
            total -= size;
        }
    }
}

/// When each picture was last drawn (frame number), and the frame count itself.
static USED: Mutex<(u64, Option<HashMap<String, u64>>)> = Mutex::new((0, None));

/// Notes that `url` is being drawn this frame.
pub fn touch(url: &str) {
    let mut used = USED.lock().unwrap();
    let frame = used.0;
    let map = used.1.get_or_insert_with(HashMap::new);
    match map.get_mut(url) {
        Some(at) => *at = frame,
        None => {
            map.insert(url.to_owned(), frame);
        }
    }
}

/// Once a frame (looked at every half second or so): when the pictures take more
/// memory than allowed, lets go of the ones that have gone longest without being
/// drawn. They come back from disk if needed again.
pub fn trim(ctx: &egui::Context) {
    let stale: Vec<String> = {
        let mut used = USED.lock().unwrap();
        used.0 += 1;
        let frame = used.0;
        if frame % 30 != 0 {
            return;
        }
        let Some(map) = used.1.as_mut() else { return };
        // What each picture takes, as the texture it is now.
        let sizes: HashMap<String, usize> = ctx.tex_manager().read().allocated().filter(|(_, m)| map.contains_key(&m.name)).map(|(_, m)| (m.name.clone(), m.bytes_used())).collect();
        let mut held: usize = sizes.values().sum();
        let (budget, most) = limits();
        if held <= budget && map.len() <= most {
            return;
        }
        let mut idle: Vec<(u64, String)> = map.iter().filter(|(_, at)| frame - **at > 90).map(|(url, at)| (*at, url.clone())).collect();
        idle.sort();
        let mut stale = Vec::new();
        for (_, url) in idle {
            if held <= budget && map.len() <= most {
                break;
            }
            held -= sizes.get(&url).copied().unwrap_or(0);
            map.remove(&url);
            stale.push(url);
        }
        stale
    };
    if tracing() {
        WAITS.locked().get_or_insert_with(Default::default).let_go.extend(stale.iter().cloned());
    }
    for url in stale {
        ctx.forget_image(&url);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn small_covers_are_asked_for_larger_when_drawn_larger() {
        let small = "https://i.scdn.co/image/ab67616d00004851abc";
        assert_eq!(super::big_enough(small, 60.0), small);
        assert_eq!(super::big_enough(small, 150.0), "https://i.scdn.co/image/ab67616d00001e02abc");
        assert_eq!(super::big_enough(small, 500.0), "https://i.scdn.co/image/ab67616d0000b273abc");
        // Never smaller than it is.
        assert_eq!(super::big_enough("https://i.scdn.co/image/ab67616d0000b273abc", 50.0), "https://i.scdn.co/image/ab67616d0000b273abc");
        assert_eq!(super::big_enough("https://i1.sndcdn.com/artworks-x-large.jpg", 200.0), "https://i1.sndcdn.com/artworks-x-t300x300.jpg");
        assert_eq!(super::big_enough("https://i1.sndcdn.com/artworks-x-large.jpg", 80.0), "https://i1.sndcdn.com/artworks-x-large.jpg");
    }
}
