//! How fast a test run answers, measured, for the site's speed clip.
//!
//! `--speed <file> "<label>=<kind>;…"` times each step of a run driven by `--clicks`
//! and `--type` (see `record`): every click (as it is let go) and every Enter typed is
//! the input of the next step, in order, and the step is done at the first frame that
//! shows what it asked for, once that frame is drawn (the next frame begins). A sound
//! step is done when the speakers' callback takes the first sample of the new song.
//! Each step is written to `file` as it is done (JSON: its label, the second of the
//! recording its input came at, and the milliseconds), so a clip can say what it took.
//!
//! The kinds: `home`, `liked`, `dig`, `search`, `radio`, `now`, `settings`, `stats`
//! (that page on screen, done loading, with something in it), `playlist:<n>` (a
//! playlist on screen with at least `n` songs), `library` (Your Library shown),
//! `sound` (another song playing, its first sound out), `upnext` (autoplay's songs in
//! Next up), `foryou` (For You's songs like the one playing, shown), and `-` (an input
//! that isn't timed, as a right-click opening a menu). Without `--record`, the run
//! closes once its last step is written.
//!
//! Developer switch: heard only in a build with the `dev` feature (see `args`), and
//! only in a test run (`--offscreen`).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

/// What the screen shows this frame, as the steps need to know it.
#[derive(Default)]
pub struct Seen {
    /// The page open (`home`, `playlist`, `now`…), and which opening of a page it is
    /// (each counts one up, so a step waits for the one its input opened).
    pub page: &'static str,
    pub visit: u64,
    /// The page is done loading, with no error.
    pub done: bool,
    pub tracks: usize,
    pub sections: usize,
    /// Your Library is shown.
    pub library: bool,
    /// The song playing, and whether its sound is on (playing, not loading).
    pub song: Option<String>,
    pub sounding: bool,
    /// Autoplay's songs queued (Next up).
    pub picked: usize,
    /// For You is open, with this many songs like the one playing.
    pub foryou: usize,
}

struct Step {
    label: String,
    kind: String,
}

struct Going {
    step: usize,
    at: Instant,
    /// The second of the recording the input came at.
    second: f32,
    /// The song playing and the page's opening when the input came (read in the frame
    /// it is taken in, before the input is acted on).
    before: Option<(Option<String>, u64)>,
    /// The frame that shows it: when its building began, and the recording's second.
    built: Option<(Instant, f32)>,
}

struct Speed {
    file: std::path::PathBuf,
    steps: Vec<Step>,
    next: usize,
    going: Option<Going>,
    done: Vec<serde_json::Value>,
}

fn parse(spec: &str) -> Vec<Step> {
    spec.split(';')
        .filter_map(|one| {
            let (label, kind) = one.rsplit_once('=')?;
            Some(Step { label: label.trim().to_owned(), kind: kind.trim().to_owned() })
        })
        .collect()
}

fn speed() -> Option<&'static Mutex<Speed>> {
    static SPEED: std::sync::OnceLock<Option<Mutex<Speed>>> = std::sync::OnceLock::new();
    SPEED
        .get_or_init(|| {
            let mut args = crate::args::all().skip_while(|a| a != "--speed").skip(1);
            let (file, spec) = (args.next()?, args.next()?);
            crate::offscreen().then(|| Mutex::new(Speed { file: file.into(), steps: parse(&spec), next: 0, going: None, done: Vec::new() }))
        })
        .as_ref()
}

/// Whether steps are being timed.
pub fn on() -> bool {
    speed().is_some()
}

/// The clock the speakers' callback and the screen share.
fn base() -> Instant {
    static AT: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *AT.get_or_init(Instant::now)
}

/// A sound step waits for this: the first sample of the song taken by the speakers
/// (ns from `base`, 0 while none).
static LISTENING: AtomicBool = AtomicBool::new(false);
static SOUNDED: AtomicU64 = AtomicU64::new(0);

/// From the speakers' callback, with samples queued: the first is going out now.
pub fn sounding() {
    if LISTENING.load(Ordering::Relaxed) {
        let _ = SOUNDED.compare_exchange(0, base().elapsed().as_nanos().max(1) as u64, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// The speakers' queue was emptied (a skip, a new song): what went out before it was
/// the song before.
pub fn cleared() {
    if LISTENING.load(Ordering::Relaxed) {
        SOUNDED.store(0, Ordering::Relaxed);
    }
}

/// A scripted input (a click let go, Enter): the next step starts from it.
pub fn input() {
    let Some(speed) = speed() else { return };
    let mut s = speed.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(g) = &s.going {
        // (The step before, done or, if it wasn't in time for this one, not.)
        let built = g.built;
        finish(&mut s, built);
    }
    let step = s.next;
    if step >= s.steps.len() {
        return;
    }
    s.next += 1;
    if s.steps[step].kind == "-" {
        return;
    }
    if s.steps[step].kind == "sound" {
        SOUNDED.store(0, Ordering::Relaxed);
        LISTENING.store(true, Ordering::Relaxed);
    }
    s.going = Some(Going { step, at: Instant::now(), second: crate::record::now(), before: None, built: None });
}

fn wanted(kind: &str, seen: &Seen, (song, visit): &(Option<String>, u64)) -> bool {
    let (kind, n) = kind.split_once(':').map_or((kind, 0), |(k, n)| (k, n.parse().unwrap_or(0)));
    match kind {
        "library" => seen.library,
        "sound" => seen.sounding && seen.song.is_some() && seen.song != *song && SOUNDED.load(Ordering::Relaxed) != 0,
        "upnext" => seen.picked > 0,
        "foryou" => seen.foryou > 0,
        _ if seen.visit == *visit => false,
        "now" | "settings" | "stats" => seen.page == kind,
        page => seen.page == page && seen.done && (if n > 0 { seen.tracks >= n } else { seen.tracks + seen.sections > 0 }),
    }
}

/// At the start of each frame's building: a frame that showed a step was drawn.
pub fn begin(ctx: &eframe::egui::Context) {
    let Some(speed) = speed() else { return };
    let mut s = speed.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(built) = s.going.as_ref().and_then(|g| g.built) {
        finish(&mut s, Some(built));
    }
    if s.going.is_some() {
        ctx.request_repaint();
    }
    // (Unfilmed, the run ends with its steps.)
    if s.going.is_none() && s.next >= s.steps.len() && !s.done.is_empty() && !crate::args::all().any(|a| a == "--record") {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
    }
}

/// Once what this frame shows is known (after the page's news is taken in).
pub fn check(seen: &Seen) {
    let Some(speed) = speed() else { return };
    let mut s = speed.lock().unwrap_or_else(|e| e.into_inner());
    let Some(step) = s.going.as_ref().map(|g| g.step) else { return };
    let kind = s.steps[step].kind.clone();
    let g = s.going.as_mut().unwrap();
    let before = g.before.get_or_insert_with(|| (seen.song.clone(), seen.visit)).clone();
    if g.built.is_none() && wanted(&kind, seen, &before) {
        g.built = Some((Instant::now(), crate::record::now()));
    }
    if g.at.elapsed().as_secs() >= 60 {
        finish(&mut s, None);
    }
}

/// Writes the step under way down: done (the frame that showed it, built at `built`)
/// or not.
fn finish(s: &mut Speed, built: Option<(Instant, f32)>) {
    let Some(g) = s.going.take() else { return };
    let step = &s.steps[g.step];
    let ms = |at: Instant| (at.saturating_duration_since(g.at).as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
    let mut said = serde_json::json!({ "label": step.label, "kind": step.kind, "input_s": g.second });
    if let Some((frame, second)) = built {
        let shown = Instant::now();
        said["built_ms"] = ms(frame).into();
        said["shown_ms"] = ms(shown).into();
        said["shown_s"] = (second + shown.duration_since(frame).as_secs_f32()).into();
        if step.kind == "sound" {
            let heard = base() + std::time::Duration::from_nanos(SOUNDED.load(Ordering::Relaxed));
            said["sound_ms"] = ms(heard).into();
            said["device_delay_ms"] = crate::output::DEVICE_DELAY_MS.load(Ordering::Relaxed).into();
        }
    } else {
        said["not_done"] = true.into();
    }
    LISTENING.store(false, Ordering::Relaxed);
    s.done.push(said);
    let _ = std::fs::write(&s.file, serde_json::to_string_pretty(&s.done).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_read_with_their_labels_whole() {
        let steps = parse("Playlist (2,000 songs)=playlist:2000; Settings=settings;-=-");
        let got: Vec<(&str, &str)> = steps.iter().map(|s| (s.label.as_str(), s.kind.as_str())).collect();
        assert_eq!(got, vec![("Playlist (2,000 songs)", "playlist:2000"), ("Settings", "settings"), ("-", "-")]);
        assert!(speed().is_none());
    }

    #[test]
    fn a_page_step_waits_for_its_page_loaded_and_filled() {
        let mut seen = Seen { page: "playlist", done: false, tracks: 2000, ..Default::default() };
        let before = (None, 1);
        seen.visit = 2;
        assert!(!wanted("playlist:2000", &seen, &before));
        seen.done = true;
        assert!(wanted("playlist:2000", &seen, &before));
        seen.tracks = 1500;
        assert!(!wanted("playlist:2000", &seen, &before));
        assert!(wanted("now", &Seen { page: "now", visit: 2, ..Default::default() }, &before));
        assert!(!wanted("home", &Seen { page: "home", visit: 2, done: true, ..Default::default() }, &before));
        // (The page open when the input came is not the one it opens.)
        assert!(!wanted("playlist:5", &Seen { page: "playlist", visit: 1, done: true, tracks: 2000, ..Default::default() }, &before));
    }
}
