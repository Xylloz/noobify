//! A test run filmed, for the site's clips: what it draws written out as frames.
//!
//! `--offscreen --record <dir> <fps> <seconds> [wait]` writes a PNG of each frame
//! (`00000.png`…) to `dir`, `fps` a second for `seconds`, from `wait` seconds in (6 by
//! default, for the covers and the page to come in), with `times.txt` beside them: the
//! second of the recording each was drawn at, as frames don't come exactly on time.
//! The run closes itself once the last frame is written.
//!
//! `--pixels 2` draws at twice the pixels, for a sharp clip: the window (`--size`) is
//! that many times larger and the layout inside it as it would be at the usual size.
//!
//! `--type <second> <words>` types `words` into the search box at that second of the
//! recording (from its start, or of the run without `--record`), a key at a time as a
//! person would, and presses Enter.
//!
//! `--clicks 2@823,103;5@410,290` clicks at those seconds of the recording, at those
//! places in the window (in points, as the layout is measured), the pointer moving
//! there a moment before.
//!
//! `--viz-still <second>` holds the demo's made-up music (see `views::made_up_music`)
//! at that second, its peaks with it, so pictures of the visualisers taken in
//! different runs show the same moment.
//!
//! `--frame-times <file>` writes how long the app's own work on each frame takes (its
//! `ui`, not the drawing that follows), averaged, to `file` every 120 frames.
//!
//! Developer switches: heard only in a build with the `dev` feature (see `args`).

use eframe::egui;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

struct Plan {
    dir: std::path::PathBuf,
    fps: f32,
    seconds: f32,
    wait: f32,
}

/// The recording asked for, if any: only ever in a test run.
fn plan() -> Option<&'static Plan> {
    static PLAN: std::sync::OnceLock<Option<Plan>> = std::sync::OnceLock::new();
    PLAN.get_or_init(|| {
        let mut args = crate::args::all().skip_while(|a| a != "--record").skip(1);
        let dir = args.next()?;
        let fps = args.next()?.parse().ok().filter(|f: &f32| *f > 0.0)?;
        let seconds = args.next()?.parse().ok().filter(|s: &f32| *s > 0.0)?;
        let wait = args.next().and_then(|w| w.parse().ok()).unwrap_or(6.0);
        crate::offscreen().then(|| Plan { dir: dir.into(), fps, seconds, wait })
    })
    .as_ref()
}

/// How many pixels a point is drawn with, times Windows' own scale (`--pixels`).
pub fn pixels() -> f32 {
    static PIXELS: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    *PIXELS.get_or_init(|| {
        let asked = crate::args::all().skip_while(|a| a != "--pixels").nth(1).and_then(|p| p.parse().ok());
        asked.filter(|p: &f32| crate::offscreen() && (1.0..=4.0).contains(p)).unwrap_or(1.0)
    })
}

/// The second `--viz-still` holds the made-up music at, in a test run.
pub fn viz_still() -> Option<f32> {
    static STILL: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *STILL.get_or_init(|| crate::args::all().skip_while(|a| a != "--viz-still").nth(1).and_then(|s| s.parse().ok()).filter(|_| crate::offscreen()))
}

/// Times one frame's `ui` for `--frame-times`, from when it is made to when it is
/// dropped. Does nothing without the switch.
pub struct FrameTimer(Option<Instant>);

impl FrameTimer {
    pub fn start() -> Self {
        static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        let on = FILE.get_or_init(|| crate::args::all().skip_while(|a| a != "--frame-times").nth(1).filter(|_| crate::offscreen()).map(Into::into)).is_some();
        Self(on.then(Instant::now))
    }
}

impl Drop for FrameTimer {
    fn drop(&mut self) {
        let Some(at) = self.0 else { return };
        static TIMES: Mutex<Vec<f32>> = Mutex::new(Vec::new());
        let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
        times.push(at.elapsed().as_secs_f32() * 1000.0);
        if times.len() % 120 == 0 {
            let Some(file) = crate::args::all().skip_while(|a| a != "--frame-times").nth(1) else { return };
            // The first frames (loading, the first layout) left out.
            let mut kept: Vec<f32> = times.iter().skip(60).copied().collect();
            kept.sort_by(f32::total_cmp);
            let mean = kept.iter().sum::<f32>() / kept.len().max(1) as f32;
            let at = |q: f32| kept.get(((kept.len() as f32 - 1.0) * q) as usize).copied().unwrap_or(0.0);
            let _ = std::fs::write(file, format!("frames {} mean {mean:.3} ms median {:.3} ms p95 {:.3} ms\n", kept.len(), at(0.5), at(0.95)));
        }
    }
}

/// The run's first frame, which the recording's seconds count from.
fn began() -> Instant {
    static AT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *AT.get_or_init(Instant::now)
}

/// The second of the recording now: negative before it starts. Without a recording,
/// the second of the run.
pub fn now() -> f32 {
    began().elapsed().as_secs_f32() - plan().map_or(0.0, |p| p.wait)
}

struct Film {
    /// Frames asked for so far.
    asked: u32,
    /// Frames written, of those.
    written: u32,
    /// Each frame's second, by number.
    times: Vec<(u32, f32)>,
    /// Hands each frame to a writer.
    to_write: Option<std::sync::mpsc::Sender<(u32, std::sync::Arc<egui::ColorImage>)>>,
}

static FILM: Mutex<Film> = Mutex::new(Film { asked: 0, written: 0, times: Vec::new(), to_write: None });
static DONE: AtomicBool = AtomicBool::new(false);

/// Each frame: asks for a picture of it when one is due, and closes the run once
/// all are written.
pub fn frame(ctx: &egui::Context) {
    began();
    crate::along::demo_tick(now());
    let Some(plan) = plan() else { return };
    let t = now();
    let total = (plan.seconds * plan.fps).round() as u32;
    let mut film = FILM.lock().unwrap_or_else(|e| e.into_inner());
    if film.to_write.is_none() && !DONE.load(Ordering::Relaxed) {
        let _ = std::fs::create_dir_all(&plan.dir);
        film.to_write = Some(writers(plan.dir.clone(), ctx.clone()));
    }
    if film.written >= total {
        if !DONE.swap(true, Ordering::Relaxed) {
            let times: String = {
                film.times.sort_by_key(|(n, _)| *n);
                film.times.iter().map(|(n, at)| format!("{n:05} {at:.4}\n")).collect()
            };
            let _ = std::fs::write(plan.dir.join("times.txt"), times);
            film.to_write = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        return;
    }
    // Frames come as fast as they can while filming, and each due one is asked for.
    ctx.request_repaint();
    if t < 0.0 || film.asked >= total || t < film.asked as f32 / plan.fps {
        return;
    }
    let n = film.asked;
    film.asked += 1;
    film.times.push((n, t));
    let tx = film.to_write.clone();
    ctx.request_screenshot(move |image| {
        if let Some(tx) = tx {
            let _ = tx.send((n, image));
        }
    });
}

/// Three threads writing frames as PNGs (quickly, not small), counting each written.
fn writers(dir: std::path::PathBuf, ctx: egui::Context) -> std::sync::mpsc::Sender<(u32, std::sync::Arc<egui::ColorImage>)> {
    let (tx, rx) = std::sync::mpsc::channel::<(u32, std::sync::Arc<egui::ColorImage>)>();
    let rx = std::sync::Arc::new(Mutex::new(rx));
    for _ in 0..3 {
        let (rx, dir, ctx) = (rx.clone(), dir.clone(), ctx.clone());
        std::thread::spawn(move || {
            loop {
                let next = rx.lock().unwrap_or_else(|e| e.into_inner()).recv();
                let Ok((n, image)) = next else { break };
                let _ = write_png(&dir.join(format!("{n:05}.png")), &image);
                FILM.lock().unwrap_or_else(|e| e.into_inner()).written += 1;
                ctx.request_repaint();
            }
        });
    }
    tx
}

fn write_png(path: &std::path::Path, image: &egui::ColorImage) -> image::ImageResult<()> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let [w, h] = image.size;
    // Opaque: the frame is the window as it would be seen.
    let rgb: Vec<u8> = image.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    PngEncoder::new_with_quality(file, CompressionType::Fast, FilterType::Sub).write_image(&rgb, w as u32, h as u32, image::ExtendedColorType::Rgb8)
}

/// What `--type` says: the second, and the words.
fn typing() -> Option<&'static (f32, Vec<char>)> {
    static TYPE: std::sync::OnceLock<Option<(f32, Vec<char>)>> = std::sync::OnceLock::new();
    TYPE.get_or_init(|| {
        let mut args = crate::args::all().skip_while(|a| a != "--type").skip(1);
        let at = args.next()?.parse().ok()?;
        let words = args.next()?;
        crate::offscreen().then(|| (at, words.chars().collect()))
    })
    .as_ref()
}

/// `--clicks`, read: each click's second and place.
fn parse_clicks(text: &str) -> Vec<(f32, egui::Pos2)> {
    text.split(';')
        .filter_map(|one| {
            let (at, place) = one.trim().split_once('@')?;
            let (x, y) = place.split_once(',')?;
            Some((at.parse().ok()?, egui::pos2(x.parse().ok()?, y.parse().ok()?)))
        })
        .collect()
}

/// The clicks `--clicks` asks for, as they come due: the pointer goes there a quarter
/// of a second before, presses, and lets go a frame later.
fn clicks(raw: &mut egui::RawInput) {
    static CLICKS: std::sync::OnceLock<Vec<(f32, egui::Pos2)>> = std::sync::OnceLock::new();
    static DONE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static HELD: AtomicBool = AtomicBool::new(false);
    let all = CLICKS.get_or_init(|| {
        let text = crate::args::all().skip_while(|a| a != "--clicks").nth(1).filter(|_| crate::offscreen());
        text.map(|t| parse_clicks(&t)).unwrap_or_default()
    });
    let done = DONE.load(Ordering::Relaxed);
    let Some(&(at, pos)) = all.get(done) else { return };
    crate::remote::repaint();
    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let t = now();
    if HELD.swap(false, Ordering::Relaxed) {
        raw.events.push(button(false));
        DONE.store(done + 1, Ordering::Relaxed);
    } else if t >= at {
        raw.events.push(egui::Event::PointerMoved(pos));
        raw.events.push(button(true));
        HELD.store(true, Ordering::Relaxed);
    } else if t >= at - 0.25 {
        raw.events.push(egui::Event::PointerMoved(pos));
    }
}

/// The keys and clicks asked for (`--type`, `--clicks`), as they come due.
pub fn keys(raw: &mut egui::RawInput) {
    clicks(raw);
    typed(raw);
}

/// The keys `--type` presses, as they come due: `/` to reach the search box, then the
/// words a letter every 110 ms, then Enter.
fn typed(raw: &mut egui::RawInput) {
    let Some((at, words)) = typing() else { return };
    static PRESSED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let done = PRESSED.load(Ordering::Relaxed);
    // Step 0 is the `/`, then one per letter, then Enter.
    if done > words.len() + 1 {
        return;
    }
    crate::remote::repaint();
    let due = ((now() - at) / 0.11).floor();
    if due < done as f32 {
        return;
    }
    let key = |key, pressed| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() };
    if done == 0 {
        raw.events.push(key(egui::Key::Slash, true));
        raw.events.push(key(egui::Key::Slash, false));
    } else if done <= words.len() {
        raw.events.push(egui::Event::Text(words[done - 1].to_string()));
    } else {
        raw.events.push(key(egui::Key::Enter, true));
        raw.events.push(key(egui::Key::Enter, false));
    }
    PRESSED.store(done + 1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_run_not_filmed_draws_at_the_usual_pixels() {
        assert!(super::plan().is_none());
        assert_eq!(super::pixels(), 1.0);
        assert_eq!(crate::scale::zoom(0), 1.0);
    }

    #[test]
    fn clicks_are_read_as_seconds_and_places() {
        let read = super::parse_clicks("2@823,103; 5.5@410,290;bad;7@1,x");
        assert_eq!(read, vec![(2.0, eframe::egui::pos2(823.0, 103.0)), (5.5, eframe::egui::pos2(410.0, 290.0))]);
    }
}
