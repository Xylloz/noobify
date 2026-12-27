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
//! Next up), `foryou` (For You's songs like the one playing, shown), `chapter` (the
//! song playing heard from another of its chapters: a skip within a long mix), `video`
//! (the song's music video on screen, its picture moving) and `-` (an input that isn't
//! timed, as a right-click opening a menu, which leaves the steps before it going).
//! A kind written `+video` has no input of its own: it is timed from the input of the
//! step before, alongside it (a song clicked: its sound, then its video). Without
//! `--record`, the run closes once its last step is written.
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
    /// Which of the playing song's chapters is playing, when it has them.
    pub chapter: Option<usize>,
    /// The song's music video is on screen, a picture of it drawn.
    pub video: bool,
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
    /// The song playing, the page's opening and the chapter playing when the input
    /// came (read in the frame it is taken in, before the input is acted on).
    before: Option<Before>,
    /// The frame that shows it: when its building began, and the recording's second.
    built: Option<(Instant, f32)>,
}

type Before = (Option<String>, u64, Option<usize>);

struct Speed {
    file: std::path::PathBuf,
    steps: Vec<Step>,
    next: usize,
    /// The steps under way: the one its input began, and those timed alongside it.
    going: Vec<Going>,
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
            crate::offscreen().then(|| Mutex::new(Speed { file: file.into(), steps: parse(&spec), next: 0, going: Vec::new(), done: Vec::new() }))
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
/// A chapter step waits for the speakers' queue to be emptied by its jump first: the
/// samples still queued from before it are the old chapter.
static AWAIT_CLEAR: AtomicBool = AtomicBool::new(false);

/// From the speakers' callback, with samples queued: the first is going out now.
pub fn sounding() {
    if LISTENING.load(Ordering::Relaxed) && !AWAIT_CLEAR.load(Ordering::Relaxed) {
        let _ = SOUNDED.compare_exchange(0, base().elapsed().as_nanos().max(1) as u64, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// The speakers' queue was emptied (a skip, a new song, a jump): what went out before
/// it was the song before.
pub fn cleared() {
    if LISTENING.load(Ordering::Relaxed) {
        SOUNDED.store(0, Ordering::Relaxed);
        AWAIT_CLEAR.store(false, Ordering::Relaxed);
    }
}

/// A picture of the music video was drawn this frame (read, and forgotten, by the
/// next frame's `Seen`).
static VIDEO_DRAWN: AtomicBool = AtomicBool::new(false);

pub fn draw_video() {
    VIDEO_DRAWN.store(true, Ordering::Relaxed);
}

/// Whether a picture of the music video was drawn since this was last asked.
pub fn video_drawn() -> bool {
    VIDEO_DRAWN.swap(false, Ordering::Relaxed)
}

/// A scripted input (a click let go, Enter): the next step starts from it.
pub fn input() {
    let Some(speed) = speed() else { return };
    let mut s = speed.lock().unwrap_or_else(|e| e.into_inner());
    let step = s.next;
    // An untimed input (`-`) leaves the steps going to be done in their own time: a
    // song clicked, then Now Playing opened to see its video come.
    if s.steps.get(step).is_some_and(|st| st.kind == "-") {
        s.next += 1;
        return;
    }
    // (The steps before, done or, if they weren't in time for this one, not.)
    for g in std::mem::take(&mut s.going) {
        let built = g.built;
        finish(&mut s, g, built);
    }
    if step >= s.steps.len() {
        return;
    }
    s.next += 1;
    let (at, second) = (Instant::now(), crate::record::now());
    let mut steps = vec![step];
    while s.next < s.steps.len() && s.steps[s.next].kind.starts_with('+') {
        steps.push(s.next);
        s.next += 1;
    }
    for step in steps {
        let kind = s.steps[step].kind.trim_start_matches('+');
        if kind == "sound" || kind == "chapter" {
            SOUNDED.store(0, Ordering::Relaxed);
            AWAIT_CLEAR.store(kind == "chapter", Ordering::Relaxed);
            LISTENING.store(true, Ordering::Relaxed);
        }
        s.going.push(Going { step, at, second, before: None, built: None });
    }
}

fn wanted(kind: &str, seen: &Seen, (song, visit, chapter): &Before) -> bool {
    let kind = kind.trim_start_matches('+');
    let (kind, n) = kind.split_once(':').map_or((kind, 0), |(k, n)| (k, n.parse().unwrap_or(0)));
    match kind {
        "library" => seen.library,
        "sound" => seen.sounding && seen.song.is_some() && seen.song != *song && SOUNDED.load(Ordering::Relaxed) != 0,
        "chapter" => seen.sounding && seen.song == *song && seen.chapter.is_some() && seen.chapter != *chapter && SOUNDED.load(Ordering::Relaxed) != 0,
        "video" => seen.video,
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
    let (built, going): (Vec<Going>, Vec<Going>) = std::mem::take(&mut s.going).into_iter().partition(|g| g.built.is_some());
    s.going = going;
    for g in built {
        let at = g.built;
        finish(&mut s, g, at);
    }
    if !s.going.is_empty() {
        ctx.request_repaint();
    }
    // (Unfilmed, the run ends with its steps.)
    if s.going.is_empty() && s.next >= s.steps.len() && !s.done.is_empty() && !crate::args::all().any(|a| a == "--record") {
        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::Close);
    }
}

/// Once what this frame shows is known (after the page's news is taken in).
pub fn check(seen: &Seen) {
    let Some(speed) = speed() else { return };
    let mut s = speed.lock().unwrap_or_else(|e| e.into_inner());
    let kinds: Vec<String> = s.going.iter().map(|g| s.steps[g.step].kind.clone()).collect();
    for (g, kind) in s.going.iter_mut().zip(&kinds) {
        let before = g.before.get_or_insert_with(|| (seen.song.clone(), seen.visit, seen.chapter)).clone();
        if g.built.is_none() && wanted(kind, seen, &before) {
            g.built = Some((Instant::now(), crate::record::now()));
        }
    }
    let (late, going): (Vec<Going>, Vec<Going>) = std::mem::take(&mut s.going).into_iter().partition(|g| g.built.is_none() && g.at.elapsed().as_secs() >= 60);
    s.going = going;
    for g in late {
        finish(&mut s, g, None);
    }
}

/// Writes the step under way down: done (the frame that showed it, built at `built`)
/// or not.
fn finish(s: &mut Speed, g: Going, built: Option<(Instant, f32)>) {
    let step = &s.steps[g.step];
    let kind = step.kind.trim_start_matches('+');
    let ms = |at: Instant| (at.saturating_duration_since(g.at).as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
    let mut said = serde_json::json!({ "label": step.label, "kind": step.kind, "input_s": g.second });
    if let Some((frame, second)) = built {
        let shown = Instant::now();
        said["built_ms"] = ms(frame).into();
        said["shown_ms"] = ms(shown).into();
        said["shown_s"] = (second + shown.duration_since(frame).as_secs_f32()).into();
        if kind == "sound" || kind == "chapter" {
            let heard = base() + std::time::Duration::from_nanos(SOUNDED.load(Ordering::Relaxed));
            said["sound_ms"] = ms(heard).into();
            said["device_delay_ms"] = crate::output::DEVICE_DELAY_MS.load(Ordering::Relaxed).into();
        }
    } else {
        said["not_done"] = true.into();
    }
    if kind == "sound" || kind == "chapter" {
        LISTENING.store(false, Ordering::Relaxed);
    }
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
        let before = (None, 1, None);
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

    #[test]
    fn a_video_step_waits_for_the_picture_and_a_chapter_step_for_another_chapter() {
        let before = (Some("youtube:mix".to_owned()), 1, Some(2));
        assert!(!wanted("+video", &Seen::default(), &before));
        assert!(wanted("+video", &Seen { video: true, ..Default::default() }, &before));
        let steps = parse("Song=sound;Its video=+video");
        assert_eq!(steps[1].kind, "+video");
        // (The chapter it was in, or another song, is not the step done.)
        let playing = |chapter| Seen { song: Some("youtube:mix".into()), sounding: true, chapter, ..Default::default() };
        assert!(!wanted("chapter", &playing(Some(2)), &before));
        assert!(!wanted("chapter", &Seen { song: Some("youtube:other".into()), ..playing(Some(3)) }, &before));
    }
}
