//! Extra facts about a song: its tempo and key, worked out from the audio itself, and
//! what it samples (and what samples it), from the MusicBrainz community database.

use crate::api::Track;
use crate::{lyrics, viz, youtube};
use serde_json::Value;
use std::time::Duration;

/// Another recording linked to this one: (title, artist).
pub type Link = (String, String);

const RATE: usize = 11025;

/// Tempo in beats per minute and the musical key ("F# minor"), estimated from the
/// song's saved audio. Waits a while for the download when the song has only just
/// started. `None` when the song is not in the bank or is too short to judge.
pub fn tempo_and_key(track: &Track) -> Option<(f32, String)> {
    let mut path = None;
    for _ in 0..90 {
        path = youtube::banked_file(track);
        if path.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    let path = path?;
    // Worked out once, then remembered beside the audio.
    let note = path.with_extension("info");
    if let Some(known) = std::fs::read_to_string(&note).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        return known;
    }
    // A minute and a half from past the intro says enough.
    let mut audio = youtube::decode_mono(&path, 25, 90, RATE);
    if audio.len() < RATE * 30 {
        audio = youtube::decode_mono(&path, 0, 90, RATE);
    }
    let found = (audio.len() >= RATE * 20).then(|| (tempo(&audio), key(&audio)));
    let _ = crate::config::save(note, serde_json::to_string(&found).unwrap_or_default());
    found
}

/// Magnitudes of one windowed frame.
fn spectrum(frame: &[f32]) -> Vec<f32> {
    let n = frame.len();
    let mut re: Vec<f32> = frame.iter().enumerate().map(|(i, s)| s * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())).collect();
    let mut im = vec![0.0; n];
    viz::fft(&mut re, &mut im);
    (0..n / 2).map(|k| re[k].hypot(im[k])).collect()
}

/// Finds the beat: how strongly the sound "starts" at each instant, then the delay at
/// which that pattern best repeats.
fn tempo(audio: &[f32]) -> f32 {
    const N: usize = 1024;
    const HOP: usize = 128;
    let fps = RATE as f32 / HOP as f32;
    let mut last = vec![0.0f32; N / 2];
    let mut onsets: Vec<f32> = audio
        .windows(N)
        .step_by(HOP)
        .map(|frame| {
            let now: Vec<f32> = spectrum(frame).iter().map(|m| (1.0 + 100.0 * m).ln()).collect();
            let rise = now.iter().zip(&last).map(|(a, b)| (a - b).max(0.0)).sum();
            last = now;
            rise
        })
        .collect();
    // Keep only what stands out from the half second around it.
    let around = (fps / 4.0) as usize;
    let raw = onsets.clone();
    for (i, o) in onsets.iter_mut().enumerate() {
        let near = &raw[i.saturating_sub(around)..(i + around).min(raw.len())];
        *o = (*o - near.iter().sum::<f32>() / near.len() as f32).max(0.0);
    }
    let repeat = |lag: usize| -> f32 { onsets.iter().zip(&onsets[lag.min(onsets.len())..]).map(|(a, b)| a * b).sum() };
    let (slow, fast) = ((fps * 60.0 / 62.0) as usize, (fps * 60.0 / 190.0) as usize);
    let score = |lag: usize| {
        let bpm = 60.0 * fps / lag as f32;
        // Twice and half the delay back a candidate up; mid tempos are likeliest.
        let likely = (-0.5 * ((bpm / 118.0).log2() / 0.75).powi(2)).exp();
        (repeat(lag) + 0.5 * repeat(lag * 2) + 0.25 * repeat(lag / 2)) * likely
    };
    let best = (fast..=slow).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(fast);
    // Look between whole frames for the true peak.
    let (a, b, c) = (repeat(best - 1), repeat(best), repeat(best + 1));
    let shift = if (a - 2.0 * b + c).abs() > f32::EPSILON { 0.5 * (a - c) / (a - 2.0 * b + c) } else { 0.0 };
    60.0 * fps / (best as f32 + shift.clamp(-0.5, 0.5))
}

/// Finds the key: how much of each of the twelve notes is sounding overall, matched
/// against the typical note balance of every major and minor key.
fn key(audio: &[f32]) -> String {
    const N: usize = 4096;
    const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let mut notes = [0.0f32; 12];
    for frame in audio.chunks_exact(N).step_by(1) {
        for (k, m) in spectrum(frame).iter().enumerate() {
            let hz = k as f32 * RATE as f32 / N as f32;
            if (65.0..2000.0).contains(&hz) {
                let pitch = 69.0 + 12.0 * (hz / 440.0).log2();
                notes[(pitch.round() as i32).rem_euclid(12) as usize] += m;
            }
        }
    }
    let fit = |profile: &[f32; 12], root: usize| -> f32 {
        let mean = |v: &[f32]| v.iter().sum::<f32>() / 12.0;
        let (mn, mp) = (mean(&notes), mean(profile));
        let (mut top, mut dn, mut dp) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let (a, b) = (notes[(i + root) % 12] - mn, profile[i] - mp);
            top += a * b;
            dn += a * a;
            dp += b * b;
        }
        top / (dn * dp).sqrt().max(f32::EPSILON)
    };
    let all = (0..12).flat_map(|root| [(fit(&MAJOR, root), root, "major"), (fit(&MINOR, root), root, "minor")]);
    let (_, root, mode) = all.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0, "major"));
    format!("{} {mode}", NAMES[root])
}

fn encode(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn musicbrainz(path: &str) -> Option<Value> {
    let mut r = ureq::get(&format!("https://musicbrainz.org/ws/2/{path}")).header("User-Agent", "noobify/0.1 (desktop music player)").call().ok()?;
    r.body_mut().read_json().ok()
}

/// (what this song samples, what samples this song), from MusicBrainz. Both are empty
/// The country an artist is from, as a two-letter code, when MusicBrainz is sure which
/// artist is meant.
pub fn country(artist: &str) -> Option<String> {
    let found = musicbrainz(&format!("artist?query={}&limit=1&fmt=json", encode(&format!("artist:\"{artist}\""))))?;
    let first = &found["artists"][0];
    (first["score"].as_u64()? >= 90).then(|| first["country"].as_str().map(str::to_owned)).flatten()
}

/// when the song is not listed there or nobody has recorded its samples.
pub fn samples(track: &Track) -> (Vec<Link>, Vec<Link>) {
    let (artist, title, _) = lyrics::wanted(track);
    let wanted = lyrics::norm(&title);
    let query = format!("recording:\"{}\" AND artist:\"{}\"", title.replace('"', ""), artist.replace('"', ""));
    let found = musicbrainz(&format!("recording?query={}&limit=25&fmt=json", encode(&query))).unwrap_or_default();
    // A song has many entries (album cut, radio edit, live takes). Samples are noted on
    // the widely released ones, so those are read first and their notes combined.
    let mut entries: Vec<(usize, String)> = found["recordings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| lyrics::norm(r["title"].as_str().unwrap_or_default()) == wanted)
        .filter(|r| !r["disambiguation"].as_str().unwrap_or_default().contains("live"))
        .filter_map(|r| Some((r["releases"].as_array().map_or(0, Vec::len), r["id"].as_str()?.to_owned())))
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0));
    let ids: Vec<String> = entries.into_iter().take(4).map(|(_, id)| id).collect();
    let (mut uses, mut used_by) = (Vec::new(), Vec::new());
    for id in ids {
        std::thread::sleep(Duration::from_millis(1100)); // MusicBrainz asks for one request a second
        let v = musicbrainz(&format!("recording/{id}?inc=recording-rels+artist-credits&fmt=json")).unwrap_or_default();
        for rel in v["relations"].as_array().into_iter().flatten().filter(|r| r["type"] == "samples material") {
            let other = &rel["recording"];
            let by = other["artist-credit"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).collect::<Vec<_>>().join(", ");
            let link = (other["title"].as_str().unwrap_or_default().to_owned(), by);
            let list = if rel["direction"] == "forward" { &mut uses } else { &mut used_by };
            if !link.0.is_empty() && !list.contains(&link) {
                list.push(link);
            }
        }
    }
    (uses, used_by)
}
