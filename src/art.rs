//! Cover art: downloaded once, kept on disk, and held in memory only while in use.
//!
//! egui keeps every picture it has ever shown (the file, the decoded pixels and the
//! texture) until told otherwise, so a long session of browsing grows without limit.
//! Here the files live in a folder on disk, a few workers fetch them, and pictures
//! that have not been drawn for a while are dropped from memory again.

use eframe::egui::{self, load};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Pictures kept in memory before the least recently drawn ones are dropped.
const KEEP: usize = 180;
/// Disk space the saved covers may take.
const DISK_LIMIT: u64 = 150 * 1024 * 1024;

enum Entry {
    Pending,
    Ready(Arc<[u8]>),
    Failed(String, Instant),
}

type Entries = Arc<Mutex<HashMap<String, Entry>>>;

pub struct Loader {
    entries: Entries,
    jobs: Sender<(String, egui::Context)>,
}

fn dir() -> PathBuf {
    crate::config::dir().join("art")
}

/// Where a picture is kept on disk: named by a hash of its address.
fn file_for(url: &str) -> PathBuf {
    let hash = url.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    dir().join(format!("{hash:016x}"))
}

fn fetch(url: &str) -> Result<Arc<[u8]>, String> {
    let file = file_for(url);
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok(bytes.into());
    }
    let mut response = ureq::get(url).call().map_err(|e| e.to_string())?;
    let bytes = response.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    let _ = crate::config::save(file, &bytes);
    Ok(bytes.into())
}

impl Loader {
    pub fn new() -> Self {
        let _ = std::fs::create_dir_all(dir());
        let entries: Entries = Default::default();
        let (jobs, queue) = channel::<(String, egui::Context)>();
        let queue = Arc::new(Mutex::new(queue));
        for _ in 0..6 {
            let (queue, entries) = (queue.clone(), entries.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok((url, ctx)) = queue.lock().unwrap().recv() else { break };
                    let entry = match fetch(&url) {
                        Ok(bytes) => Entry::Ready(bytes),
                        Err(e) => Entry::Failed(e, Instant::now()),
                    };
                    // Dropped from memory while it was on its way: leave it dropped.
                    if let Some(slot) = entries.lock().unwrap().get_mut(&url) {
                        *slot = entry;
                    }
                    ctx.request_repaint();
                }
            });
        }
        std::thread::spawn(tidy_disk);
        Self { entries, jobs }
    }
}

impl load::BytesLoader for Loader {
    fn id(&self) -> &str {
        "noobify::art"
    }

    fn load(&self, ctx: &egui::Context, uri: &str) -> load::BytesLoadResult {
        if !uri.starts_with("http://") && !uri.starts_with("https://") {
            return Err(load::LoadError::NotSupported);
        }
        let mut entries = self.entries.lock().unwrap();
        match entries.get(uri) {
            Some(Entry::Ready(bytes)) => return Ok(load::BytesPoll::Ready { size: None, bytes: load::Bytes::Shared(bytes.clone()), mime: None }),
            Some(Entry::Pending) => return Ok(load::BytesPoll::Pending { size: None }),
            // A failed download is tried again after a while (the network may be back).
            Some(Entry::Failed(why, at)) if at.elapsed() < Duration::from_secs(30) => return Err(load::LoadError::Loading(why.clone())),
            _ => {}
        }
        entries.insert(uri.to_owned(), Entry::Pending);
        let _ = self.jobs.send((uri.to_owned(), ctx.clone()));
        Ok(load::BytesPoll::Pending { size: None })
    }

    fn forget(&self, uri: &str) {
        self.entries.lock().unwrap().remove(uri);
    }

    fn forget_all(&self) {
        self.entries.lock().unwrap().clear();
    }

    fn byte_size(&self) -> usize {
        self.entries.lock().unwrap().values().map(|e| if let Entry::Ready(b) = e { b.len() } else { 0 }).sum()
    }
}

/// How much disk the saved covers use, counted at most every few seconds.
pub fn disk_bytes() -> u64 {
    static LAST: Mutex<Option<(std::time::Instant, u64)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, bytes)) = *last {
        if at.elapsed() < std::time::Duration::from_secs(3) {
            return bytes;
        }
    }
    let bytes = std::fs::read_dir(dir()).into_iter().flatten().flatten().filter_map(|f| Some(f.metadata().ok()?.len())).sum();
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
            Some((meta.accessed().or(meta.modified()).ok()?, meta.len(), f.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= DISK_LIMIT {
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

/// Once a frame: when more pictures are held than allowed, lets go of the ones that
/// have gone longest without being drawn. They come back from disk if needed again.
pub fn trim(ctx: &egui::Context) {
    let stale: Vec<String> = {
        let mut used = USED.lock().unwrap();
        used.0 += 1;
        let frame = used.0;
        let Some(map) = used.1.as_mut().filter(|m| m.len() > KEEP + 40) else { return };
        let mut idle: Vec<(u64, String)> = map.iter().filter(|(_, at)| frame - **at > 90).map(|(url, at)| (*at, url.clone())).collect();
        idle.sort();
        let drop = map.len().saturating_sub(KEEP).min(idle.len());
        let stale: Vec<String> = idle.into_iter().take(drop).map(|(_, url)| url).collect();
        for url in &stale {
            map.remove(url);
        }
        stale
    };
    for url in stale {
        ctx.forget_image(&url);
    }
}
