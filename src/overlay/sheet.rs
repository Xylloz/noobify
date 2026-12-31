//! A test run's pictures of the overlay's own window, with what is see-through left so:
//! `--overlay-sheet <folder>` goes through every layout on every surface, takes one of each
//! once it has settled, and closes. With `--overlay-hover` as if the pointer were on it;
//! `--overlay-one` takes only the one the settings have, `--overlay-menu` its menu and
//! `--overlay-said` what is said as click-through begins.

use super::look::{Dress, Layout, Surface};
use super::{ASIDE, Aside, ghost};
use crate::Locked;
use eframe::egui::{Context, ViewportCommand, ViewportId};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn has(name: &str) -> bool {
    crate::args::all().any(|a| a == name)
}

fn folder() -> Option<PathBuf> {
    static TO: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    TO.get_or_init(|| crate::args::all().skip_while(|a| a != "--overlay-sheet").nth(1).map(PathBuf::from)).clone()
}

/// Whether the pointer is to be taken as on it.
pub fn hovered() -> bool {
    folder().is_some() && has("--overlay-hover")
}

struct Job {
    at: usize,
    since: Option<Instant>,
    /// Asked for, and not there yet: nothing changes until it is.
    asked: bool,
}

static JOB: Mutex<Job> = Mutex::new(Job { at: 0, since: None, asked: false });
static WRITTEN: AtomicUsize = AtomicUsize::new(0);

/// All there are to take: the layout and surface, and the file's name.
fn all() -> Vec<(Layout, Surface, String)> {
    let name = |v: serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let each = |l: Layout, s: Surface| (l, s, format!("{}--{}", name(serde_json::json!(l)), name(serde_json::json!(s))));
    if has("--overlay-one") || has("--overlay-menu") || has("--overlay-said") {
        let d = super::now(|k| k.dress);
        return vec![each(d.layout, d.surface)];
    }
    Layout::ALL.into_iter().flat_map(|l| Surface::ALL.into_iter().map(move |s| (l, s))).map(|(l, s)| each(l, s)).collect()
}

/// Each frame of the overlay's: what it is to look like for the picture being taken.
pub fn dressed(dress: &mut Dress) {
    if folder().is_none() {
        return;
    }
    let at = JOB.locked().at;
    if let Some((layout, surface, _)) = all().get(at) {
        (dress.layout, dress.surface) = (*layout, *surface);
    }
}

/// Each frame of the overlay's, or of what is beside it (`aside`): a picture of it once it
/// has settled, and on to the next.
pub fn frame(ctx: &Context, aside: bool) {
    let Some(to) = folder() else { return };
    ctx.request_repaint();
    if aside != (has("--overlay-menu") || has("--overlay-said")) {
        let mut held = ASIDE.locked();
        if held.is_none() {
            *held = Some(if has("--overlay-menu") { Aside::Menu } else { Aside::Said(ghost::told(Some("Ctrl+Alt+Shift+F10"), true), Instant::now()) }).filter(|_| has("--overlay-menu") || has("--overlay-said"));
        }
        return;
    }
    let all = all();
    let mut job = JOB.locked();
    if job.at >= all.len() {
        if WRITTEN.load(Ordering::Relaxed) >= all.len() {
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        return;
    }
    // (The first waits for the song's cover and words.)
    let settle = if job.at == 0 { 6.0 } else { 1.2 };
    if job.asked {
        return;
    }
    if job.since.get_or_insert_with(Instant::now).elapsed().as_secs_f32() < settle {
        return;
    }
    let name = if has("--overlay-menu") { "menu".to_owned() } else if has("--overlay-said") { "said".to_owned() } else { all[job.at].2.clone() };
    job.asked = true;
    drop(job);
    let _ = std::fs::create_dir_all(&to);
    ctx.request_screenshot(move |image| {
        let [w, h] = image.size;
        // (As the file has it: the colors not yet dimmed by how solid they are.)
        let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        let _ = image::save_buffer(to.join(format!("{name}.png")), &rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8);
        WRITTEN.fetch_add(1, Ordering::Relaxed);
        let mut job = JOB.locked();
        *job = Job { at: job.at + 1, since: None, asked: false };
    });
}
