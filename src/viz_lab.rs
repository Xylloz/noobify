//! Test runs of the visualisers (a developer build's `--offscreen`): what they hear and
//! what changes under them, at set seconds, so two builds can be filmed on the same cues.
//!
//! `--viz-sound <file.wav>` plays a sound file into the visualisers' tap from the run's
//! first frame on, in its own time, round and round. It goes nowhere near a sound device:
//! nothing is heard. (It takes the place of the showcase's made-up music.)
//!
//! `--viz-cues "8@look=0;9.5@theme=3;11@next"` picks a look (`scenes::LOOKS`' number), a
//! theme (`theme::THEMES`' place) or the next song at those seconds of the recording;
//! "lose" loses the graphics card, as far as the visualisers go (`--viz-no-card` never
//! has one, and `--viz-shader <file>` reads the Liquid Horizon's shader from a file).

use crate::Locked;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

fn said(switch: &str) -> Option<String> {
    crate::args::all().skip_while(|a| a != switch).nth(1).filter(|_| crate::offscreen())
}

/// A sound file's two sides and its rate.
struct Sound {
    sides: Vec<(f32, f32)>,
    rate: u32,
}

/// Reads a WAV file of 16-bit whole numbers or 32-bit floats, of one side or two.
fn read_wav(bytes: &[u8]) -> Option<Sound> {
    let word = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut kind) = (12, None);
    loop {
        let (name, size) = (bytes.get(at..at + 4)?, long(at + 4)? as usize);
        let body = at + 8;
        if name == b"fmt " {
            kind = Some((word(body + 2)? as usize, long(body + 4)?, word(body + 14)? as usize));
        } else if name == b"data" {
            let (channels, rate, bits) = kind?;
            let data = &bytes[body..(body + size).min(bytes.len())];
            let one = |b: &[u8]| if bits == 16 { i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0 } else { f32::from_le_bytes([b[0], b[1], b[2], b[3]]) };
            if !matches!(bits, 16 | 32) || channels == 0 {
                return None;
            }
            let (wide, step) = (bits / 8, channels * bits / 8);
            let sides = data.chunks_exact(step).map(|f| (one(f), one(&f[if channels > 1 { wide } else { 0 }..]))).collect();
            return Some(Sound { sides, rate });
        }
        at = body + size + size % 2;
    }
}

fn sound() -> Option<&'static Sound> {
    static SOUND: OnceLock<Option<Sound>> = OnceLock::new();
    SOUND.get_or_init(|| read_wav(&std::fs::read(said("--viz-sound")?).ok()?).filter(|s| !s.sides.is_empty())).as_ref()
}

/// Whether this run's visualisers hear a sound file.
pub fn heard() -> bool {
    sound().is_some()
}

/// Each frame: what of the sound file has played since the last goes to the tap.
pub fn listen() {
    let Some(sound) = sound() else { return };
    static FED: Mutex<Option<(Instant, u64)>> = Mutex::new(None);
    let mut fed = FED.locked();
    let (began, done) = fed.get_or_insert_with(|| (Instant::now(), 0));
    let due = (began.elapsed().as_secs_f64() * sound.rate as f64) as u64;
    // (After a long stop only the last of it: the tap keeps no more.)
    let from = (*done).max(due.saturating_sub(8192));
    let block: Vec<_> = (from..due).map(|n| sound.sides[(n % sound.sides.len() as u64) as usize]).collect();
    *done = due;
    drop(fed);
    crate::viz::tap(crate::viz::Source::Output, &block, sound.rate as f32);
}

enum Cue {
    Look(u8),
    Theme(u8),
    Next,
    /// The graphics card is lost, as far as the visualisers go.
    Lose,
}

fn parse_cues(text: &str) -> Vec<(f32, Cue)> {
    text.split(';')
        .filter_map(|one| {
            let (at, what) = one.trim().split_once('@')?;
            let cue = match what.split_once('=') {
                Some(("look", n)) => Cue::Look(n.parse().ok()?),
                Some(("theme", n)) => Cue::Theme(n.parse().ok()?),
                None if what == "next" => Cue::Next,
                None if what == "lose" => Cue::Lose,
                _ => return None,
            };
            Some((at.parse().ok()?, cue))
        })
        .collect()
}

/// Each frame: the cues that have come due are done, as the listener would do them.
pub fn cues(app: &mut crate::App, ctx: &eframe::egui::Context) {
    static CUES: OnceLock<Mutex<Vec<(f32, Cue)>>> = OnceLock::new();
    let mut cues = CUES.get_or_init(|| Mutex::new(said("--viz-cues").map(|t| parse_cues(&t)).unwrap_or_default())).locked();
    while cues.first().is_some_and(|(at, _)| crate::record::now() >= *at) {
        match cues.remove(0).1 {
            Cue::Look(style) => app.viz_style = style,
            Cue::Theme(n) => app.set_theme(ctx, n),
            Cue::Lose => app.flow.lose_card(),
            // (Shown playing though nothing is heard, as `--playing` is.)
            Cue::Next => {
                if let Some(p) = &app.player {
                    let (songs, at) = {
                        let s = p.state.locked();
                        (s.queue.clone(), s.index)
                    };
                    let next = at.map_or(0, |at| at + 1) % songs.len().max(1);
                    p.seem_playing(songs, next, 0, true);
                }
            }
        }
    }
}
