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

// Through the one pace every MusicBrainz question keeps (at most one a second, as
// MusicBrainz asks), with the same name, beside the artist pages' (see `brainz`).
fn musicbrainz(path: &str) -> Option<Value> {
    crate::brainz::pace();
    let mut r = crate::http::get(&format!("https://musicbrainz.org/ws/2/{path}")).header("User-Agent", crate::brainz::AGENT).call().ok()?;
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

/// A song's map, worked out ahead from its whole audio file: where its beats and bars
/// fall and how its parts go, so the visualiser and the Orca plugin can see a drop
/// coming instead of only reacting to it. Coarse by design: bars of four beats from
/// one steady tempo, parts from jumps in loudness at phrase lines.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SongMap {
    pub bpm: f32,
    /// Seconds to the first downbeat.
    pub beat0: f32,
    /// Each part: where it starts (seconds), what kind it is, how loud (0 to 1).
    pub sections: Vec<(f32, String, f32)>,
    /// Where the drops land (seconds).
    pub drops: Vec<f32>,
    /// Where the loudest bars start (seconds).
    pub peaks: Vec<f32>,
    /// How loud each bar is (0 to 1), from `beat0`, a bar every `240 / bpm` seconds.
    pub bars: Vec<f32>,
}

impl SongMap {
    /// Seconds a bar lasts.
    pub fn bar_secs(&self) -> f32 {
        240.0 / self.bpm
    }

    /// The part playing at `secs`.
    pub fn section_at(&self, secs: f32) -> Option<&(f32, String, f32)> {
        self.sections.iter().rev().find(|s| s.0 <= secs)
    }

    /// How loud the song is at `secs`, from its bars, blending between neighbours.
    pub fn energy_at(&self, secs: f32) -> Option<f32> {
        let at = (secs - self.beat0) / self.bar_secs();
        if self.bars.is_empty() || at < -1.0 {
            return None;
        }
        let at = at.max(0.0);
        let (i, k) = (at as usize, at.fract());
        let get = |i: usize| {
            self.bars
                .get(i.min(self.bars.len() - 1))
                .copied()
                .unwrap_or(0.0)
        };
        Some(get(i) * (1.0 - k) + get(i + 1) * k)
    }
}

/// The map of `track`, once its audio is saved, worked out once and remembered beside
/// the audio. `bpm` is its tempo, from `tempo_and_key`.
pub fn song_map(track: &Track, bpm: f32) -> Option<SongMap> {
    let path = youtube::banked_file(track)?;
    let note = path.with_extension("map");
    if let Some(known) = std::fs::read_to_string(&note)
        .ok()
        .and_then(|s| serde_json::from_str::<Option<SongMap>>(&s).ok())
    {
        return known;
    }
    let audio = youtube::decode_mono(&path, 0, 1200, RATE);
    let found = map_of(&audio, bpm);
    let _ = crate::config::save(note, serde_json::to_string(&found).unwrap_or_default());
    found
}

fn map_of(audio: &[f32], bpm: f32) -> Option<SongMap> {
    const N: usize = 1024;
    const HOP: usize = 256;
    if !(55.0..=210.0).contains(&bpm) || audio.len() < RATE * 30 {
        return None;
    }
    let fps = RATE as f32 / HOP as f32;
    // How strongly the sound starts at each step, how loud it is, and how loud the
    // bass alone is (the sound through a gentle low-pass at about 150 Hz).
    let mut last = vec![0.0f32; N / 2];
    let onsets: Vec<f32> = audio
        .windows(N)
        .step_by(HOP)
        .map(|frame| {
            let now: Vec<f32> = spectrum(frame)
                .iter()
                .map(|m| (1.0 + 100.0 * m).ln())
                .collect();
            let rise = now.iter().zip(&last).map(|(a, b)| (a - b).max(0.0)).sum();
            last = now;
            rise
        })
        .collect();
    let a = (-std::f32::consts::TAU * 150.0 / RATE as f32).exp();
    let mut held = 0.0f32;
    let low_signal: Vec<f32> = audio
        .iter()
        .map(|s| {
            held = a * held + (1.0 - a) * s;
            held
        })
        .collect();
    let rms = |x: &[f32]| -> Vec<f32> {
        x.chunks(HOP)
            .map(|c| (c.iter().map(|s| s * s).sum::<f32>() / c.len() as f32).sqrt())
            .collect()
    };
    let (loud, low) = (rms(audio), rms(&low_signal));
    let steps = onsets.len().min(loud.len());
    // The beat's place: the offset within one beat that the onsets favour.
    let period = 60.0 * fps / bpm;
    let along = |from: f32, every: f32, of: &[f32]| -> f32 {
        let mut sum = 0.0;
        let mut t = from;
        while (t as usize) < steps {
            sum += of[t as usize];
            t += every;
        }
        sum
    };
    let beat = (0..period as usize)
        .max_by(|x, y| {
            along(*x as f32, period, &onsets).total_cmp(&along(*y as f32, period, &onsets))
        })
        .unwrap_or(0) as f32;
    // The downbeat: whichever of the four beats of a bar the bass hits hardest.
    let down = (0..4)
        .map(|j| beat + j as f32 * period)
        .max_by(|x, y| along(*x, period * 4.0, &low).total_cmp(&along(*y, period * 4.0, &low)))
        .unwrap_or(beat);
    let bar = period * 4.0;
    // Each bar's loudness and its share of bass.
    let mut bars: Vec<(f32, f32)> = Vec::new();
    let mut t = down;
    while ((t + bar) as usize) <= steps {
        let span = t as usize..(t + bar) as usize;
        let l = loud[span.clone()].iter().sum::<f32>() / bar;
        let b = low[span].iter().sum::<f32>() / bar;
        bars.push((l, b / l.max(1e-6)));
        t += bar;
    }
    if bars.len() < 8 {
        return None;
    }
    // Loudness from 0 to 1, against the loudest bars bar a few.
    let mut sorted: Vec<f32> = bars.iter().map(|b| b.0).collect();
    sorted.sort_by(f32::total_cmp);
    let top = sorted[(sorted.len() as f32 * 0.95) as usize].max(1e-6);
    let energy: Vec<f32> = bars.iter().map(|b| (b.0 / top).min(1.0)).collect();
    let bass_usual = {
        let mut s: Vec<f32> = bars.iter().map(|b| b.1).collect();
        s.sort_by(f32::total_cmp);
        s[s.len() / 2]
    };
    // Parts change at phrase lines (every four bars) where the loudness moves enough.
    let mean =
        |r: std::ops::Range<usize>| energy[r.clone()].iter().sum::<f32>() / r.len().max(1) as f32;
    let mut cuts = vec![0usize];
    for i in (4..energy.len().saturating_sub(3)).step_by(4) {
        if (mean(i..(i + 4).min(energy.len())) - mean(i - 4..i)).abs() > 0.15
            && i - cuts.last().unwrap() >= 4
        {
            cuts.push(i);
        }
    }
    cuts.push(energy.len());
    let parts: Vec<(usize, usize, f32, f32)> = cuts
        .windows(2)
        .map(|w| {
            let bass = bars[w[0]..w[1]].iter().map(|b| b.1).sum::<f32>() / (w[1] - w[0]) as f32;
            (w[0], w[1], mean(w[0]..w[1]), bass)
        })
        .collect();
    let mut sections: Vec<(f32, String, f32)> = Vec::new();
    let secs = |b: usize| (down + b as f32 * bar) / fps;
    for (n, &(from, to, e, bass)) in parts.iter().enumerate() {
        let before = n.checked_sub(1).map(|p| parts[p].2);
        let after = parts.get(n + 1).map(|p| p.2);
        let kind = if n == 0 && e < 0.6 {
            "intro"
        } else if n == parts.len() - 1 && e < 0.6 {
            "outro"
        } else if e >= 0.72 {
            if before.is_some_and(|b| b < e - 0.3) && bass > bass_usual * 1.1 {
                "drop"
            } else {
                "chorus"
            }
        } else if e < 0.45 {
            if sections
                .last()
                .is_some_and(|s| s.1 == "chorus" || s.1 == "drop")
            {
                "break"
            } else {
                "verse"
            }
        } else if after.is_some_and(|a| a > e + 0.2) && energy[to - 1] > energy[from] {
            "build"
        } else {
            "verse"
        };
        let e = (e * 100.0).round() / 100.0;
        match sections.last_mut() {
            Some(last) if last.1 == kind => last.2 = last.2.max(e),
            _ => sections.push(((secs(from) * 10.0).round() / 10.0, kind.to_owned(), e)),
        }
    }
    let mut drops: Vec<f32> = sections
        .iter()
        .filter(|s| s.1 == "drop")
        .map(|s| s.0)
        .collect();
    if drops.is_empty() {
        drops = sections
            .windows(2)
            .filter(|w| w[1].1 == "chorus" && w[1].2 - w[0].2 >= 0.3)
            .map(|w| w[1].0)
            .collect();
    }
    // The loudest bars, eight bars apart at least.
    let mut order: Vec<usize> = (0..energy.len()).collect();
    order.sort_by(|x, y| energy[*y].total_cmp(&energy[*x]));
    let mut peaks: Vec<usize> = Vec::new();
    for i in order {
        if peaks.len() < 6 && peaks.iter().all(|p| p.abs_diff(i) >= 8) {
            peaks.push(i);
        }
    }
    peaks.sort();
    Some(SongMap {
        bpm: (bpm * 10.0).round() / 10.0,
        beat0: ((down / fps) * 100.0).round() / 100.0,
        sections,
        drops,
        peaks: peaks
            .into_iter()
            .map(|b| (secs(b) * 10.0).round() / 10.0)
            .collect(),
        bars: energy.iter().map(|e| (e * 100.0).round() / 100.0).collect(),
    })
}

#[cfg(test)]
mod map_tests {
    use super::*;

    /// A made-up song at 120 beats a minute: a quiet intro of kicks, a louder verse,
    /// a short build, then a loud bass-heavy drop. The map should find the tempo's
    /// downbeat and place the drop where it is.
    #[test]
    fn a_quiet_start_and_a_loud_bass_drop_are_mapped() {
        let bar = RATE * 2; // four beats at 120
        let mut audio = Vec::new();
        for b in 0..48 {
            let (level, bass) = match b {
                0..8 => (0.1, 0.2),
                8..24 => (0.35, 0.3),
                24..32 => (0.5, 0.3),
                _ => (1.0, 0.9),
            };
            for i in 0..bar {
                let t = i as f32 / RATE as f32;
                let beat_t = t % 0.5;
                let kick = (-beat_t * 30.0).exp() * (std::f32::consts::TAU * 55.0 * t).sin();
                let hiss = ((i * 7919 % 1000) as f32 / 500.0 - 1.0) * 0.3;
                audio.push(level * (kick * (0.5 + bass) + hiss * (1.0 - bass * 0.5)));
            }
        }
        let map = map_of(&audio, 120.0).expect("a map");
        assert!(map.beat0 < 2.05, "first downbeat at {}", map.beat0);
        assert_eq!(map.sections.first().map(|s| s.1.as_str()), Some("intro"));
        let loud_from = 32.0 * 2.0;
        assert!(
            map.sections
                .iter()
                .any(|s| (s.1 == "drop" || s.1 == "chorus") && (s.0 - loud_from).abs() < 2.5),
            "{:?}",
            map.sections
        );
        assert!(
            map.drops.iter().any(|d| (d - loud_from).abs() < 2.5),
            "drops {:?}",
            map.drops
        );
    }
}

#[cfg(test)]
mod map_real {
    /// Maps a real song: `NOOB_MAP=<path to audio> NOOB_BPM=<tempo>`, run by hand with
    /// `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn map_a_real_song() {
        let path = std::env::var("NOOB_MAP").expect("NOOB_MAP");
        let bpm: f32 = std::env::var("NOOB_BPM").expect("NOOB_BPM").parse().unwrap();
        let audio = crate::youtube::decode_mono(std::path::Path::new(&path), 0, 1200, super::RATE);
        let map = super::map_of(&audio, bpm).expect("a map");
        println!("beat0 {} sections {:?}\ndrops {:?} peaks {:?}", map.beat0, map.sections, map.drops, map.peaks);
    }
}
