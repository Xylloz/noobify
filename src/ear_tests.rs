use super::*;
use std::f32::consts::TAU;

const RATE: f32 = 48_000.0;

/// `secs` of `sound` (its left and right at a time) heard at `fps`, and what is heard at
/// each frame.
fn hear(rate: f32, secs: f32, fps: f32, sound: impl Fn(f32) -> (f32, f32)) -> Vec<Heard> {
    let mut ear = Ear::default();
    (1..=(secs * fps) as usize)
        .map(|n| {
            let end = n as f32 / fps;
            for i in 0..TRACE {
                let t = end - (TRACE - i) as f32 / rate;
                (ear.left[i], ear.right[i]) = if t < 0.0 { (0.0, 0.0) } else { sound(t) };
            }
            ear.work(Some(rate), 1.0 / fps)
        })
        .collect()
}

fn tone(hz: f32, t: f32) -> f32 {
    ((t * hz).fract() * TAU).sin()
}

fn top(side: &[f32; BANDS]) -> usize {
    (0..BANDS).max_by(|a, b| side[*a].total_cmp(&side[*b])).unwrap()
}

#[test]
fn notes_climb_the_bands_and_each_side_keeps_its_own() {
    let mut last = None;
    for hz in [40.0, 110.0, 440.0, 1_000.0, 3_500.0, 9_000.0] {
        let h = *hear(RATE, 1.0, 60.0, |t| (tone(hz, t) * 0.3, 0.0)).last().unwrap();
        let at = top(&h.left);
        assert!(last.is_none_or(|l| at > l), "{hz} Hz stands in band {at}, after {last:?}");
        assert!(h.left[at] > 0.8, "{hz} Hz: {}", h.left[at]);
        assert!(h.right.iter().all(|v| *v < 0.12), "{hz} Hz on the left is heard on the right: {:?}", h.right);
        last = Some(at);
    }
}

/// The same song mastered quietly fills the picture as the loud one does.
#[test]
fn a_quiet_piece_is_seen_as_well_as_a_loud_one() {
    let piece = |level: f32| *hear(RATE, 8.0, 60.0, |t| { let v = level * (tone(220.0, t) + 0.5 * tone(660.0, t)); (v, v) }).last().unwrap();
    let (loud, quiet) = (piece(0.4), piece(0.02));
    assert!((loud.body - quiet.body).abs() < 0.05, "{} and {}", loud.body, quiet.body);
    assert!(quiet.left[top(&quiet.left)] > 0.8);
}

/// Kicks strike; a held pad does not, however loud.
#[test]
fn what_strikes_is_told_from_what_is_held() {
    let kick = |t: f32| { let t = t % 0.5; tone(55.0, t) * (-t * 14.0).exp() * 0.8 };
    let strikes = |frames: &[Heard]| frames.windows(2).filter(|w| w[0].hit <= 0.45 && w[1].hit > 0.45).count();
    let kicks = strikes(&hear(RATE, 6.0, 60.0, |t| (kick(t), kick(t)))[120..]);
    assert!((7..=9).contains(&kicks), "{kicks} of 8 kicks strike");
    let pad = |t: f32| 0.2 * (tone(110.0, t) + tone(165.0, t) + tone(220.0, t));
    assert_eq!(strikes(&hear(RATE, 6.0, 60.0, |t| (pad(t), pad(t)))[60..]), 0);
}

/// A bass drum is a kick; a voice that strikes as hard, higher up, is none.
#[test]
fn a_drum_is_a_kick_and_a_voice_is_not() {
    let most = |hz: f32| hear(RATE, 4.0, 60.0, |t| { let v = tone(hz, t) * (-(t % 0.5) * 9.0).exp() * 0.8 + 0.02 * tone(1_000.0, t); (v, v) })[60..].iter().map(|h| h.kick).fold(0.0, f32::max);
    assert!(most(50.0) > 0.6 && most(190.0) < 0.1, "{} and {}", most(50.0), most(190.0));
}

/// What is already playing when it begins to listen (a look picked in the middle of a
/// song) is no strike.
#[test]
fn what_already_plays_is_no_strike() {
    let mut ear = Ear::default();
    for n in 0..30 {
        for i in 0..TRACE {
            let t = 5.0 + n as f32 / 60.0 + i as f32 / RATE;
            let v = 0.3 * (tone(80.0, t) + tone(900.0, t));
            (ear.left[i], ear.right[i]) = (v, v);
        }
        let h = ear.work(Some(RATE), 1.0 / 60.0);
        assert!(h.hit < 0.1, "frame {n} strikes by {}", h.hit);
    }
}

#[test]
fn it_moves_the_same_at_every_frame_rate() {
    let sound = |t: f32| { let v = tone(80.0, t) * 0.5 * (-(t % 0.6) * 5.0).exp() + 0.1 * tone(900.0, t); (v, v * 0.7) };
    let at = |fps: f32| { let f = hear(RATE, 3.95, fps, sound); let h = f[f.len() - 1]; [h.bass, h.body, h.bright, h.width, h.left[3], h.left[12]] };
    let (slow, usual, fast) = (at(30.0), at(60.0), at(144.0));
    for i in 0..slow.len() {
        assert!((slow[i] - usual[i]).abs() < 0.06 && (fast[i] - usual[i]).abs() < 0.06, "{i}: {} {} {}", slow[i], usual[i], fast[i]);
    }
}

#[test]
fn bright_wide_and_pitch_are_what_they_say() {
    let last = |sound: fn(f32) -> (f32, f32)| *hear(RATE, 2.0, 60.0, sound).last().unwrap();
    let dark = last(|t| (tone(90.0, t) * 0.4, tone(90.0, t) * 0.4));
    let bright = last(|t| (tone(6_000.0, t) * 0.4, tone(6_000.0, t) * 0.4));
    assert!(dark.bright < 0.2 && bright.bright > 0.7, "{} {}", dark.bright, bright.bright);
    assert!(dark.width < 0.02, "one sound on both sides is not wide: {}", dark.width);
    let wide = last(|t| (tone(220.0, t) * 0.4, tone(331.0, t) * 0.4));
    assert!(wide.width > 0.8, "{}", wide.width);
    assert!((dark.period - RATE / 90.0).abs() < 12.0, "{} samples to a wave of 90 Hz", dark.period);
}

/// Silence is settled into within seconds, nothing left standing; and other sample rates
/// put a note in the same band.
#[test]
fn silence_settles_and_the_sample_rate_does_not_matter() {
    let f = hear(RATE, 8.0, 60.0, |t| if t < 2.0 { (tone(200.0, t) * 0.4, tone(200.0, t) * 0.4) } else { (0.0, 0.0) });
    let end = f.last().unwrap();
    assert!(f[110].alive > 0.9 && end.alive < 0.01 && end.body < 0.01, "{} {} {}", f[110].alive, end.alive, end.body);
    for rate in [44_100.0, 96_000.0] {
        let at = |rate| top(&hear(rate, 1.0, 60.0, |t| (tone(1_500.0, t) * 0.3, 0.0)).last().unwrap().left);
        assert_eq!(at(rate), at(RATE), "{rate}");
    }
}

/// Noise on the edge of silence neither fills the picture nor flickers between the two.
#[test]
fn a_whisper_of_hiss_stays_dark() {
    let hiss = |t: f32| ((t * 48_000.0).round() * 12.9898).sin() * 43_758.547 % 1.0 * 0.0004;
    let f = hear(RATE, 4.0, 60.0, |t| (hiss(t), hiss(t + 0.3)));
    assert!(f[60..].iter().all(|h| h.alive < 0.05), "{}", f.last().unwrap().alive);
}

/// A broken sample through the tap never poisons the ear, and `follow` recovers from
/// non-finite state instead of keeping it for the rest of the run.
#[test]
fn broken_samples_and_non_finite_state_do_not_spoil_the_ear() {
    let mut at = f32::NAN;
    follow(&mut at, 0.5, 1.0 / 60.0, 0.1, 0.2);
    assert_eq!(at, 0.5);
    follow(&mut at, f32::NAN, 1.0 / 60.0, 0.1, 0.2);
    assert_eq!(at, 0.5);

    let (mut tap, mut ear, now) = (crate::viz::Tap::new(), Ear::default(), std::time::Instant::now());
    let mut bad: Vec<(f32, f32)> = (0..TRACE).map(|i| (tone(440.0, i as f32 / RATE) * 0.4, tone(660.0, i as f32 / RATE) * 0.4)).collect();
    bad[0] = (f32::NAN, f32::INFINITY);
    bad[1] = (f32::NEG_INFINITY, f32::MAX);
    tap.feed(crate::viz::Source::Output, &bad, RATE, now);
    let rate = tap.latest(&mut ear.left, &mut ear.right);
    let h = ear.work(rate, 1.0 / 60.0);
    assert!(h.left.iter().chain(&h.right).all(|v| v.is_finite()));
    assert!([h.hit, h.low_hit, h.high_hit, h.kick, h.heavy, h.bass, h.body, h.bright, h.width, h.alive, h.period, h.gain].iter().all(|v| v.is_finite()), "{h:?}");
}

/// Non-finite and negative time steps neither poison `Ear::imagine` nor move it backwards.
#[test]
fn imagine_ignores_nan_and_negative_time_steps() {
    let mut ear = Ear::default();
    let bars = [0.6; 64];
    let before = ear.imagine(&bars, 0.8, 5.0, 1.0 / 60.0);
    for bad_dt in [f32::NAN, -0.1, f32::NEG_INFINITY] {
        let h = ear.imagine(&bars, 0.8, 5.0, bad_dt);
        assert!(h.left.iter().chain(&h.right).all(|v| v.is_finite()), "dt={bad_dt}");
        assert!([h.body, h.bass, h.bright, h.width, h.alive, h.period, h.gain].iter().all(|v| v.is_finite()), "dt={bad_dt}: {h:?}");
        assert!((h.body - before.body).abs() < 1e-6, "dt={bad_dt} changed body from {} to {}", before.body, h.body);
    }
}

/// A broken beat strikes nothing in made-up music, and one out of bounds no harder than a
/// beat can: the Liquid Horizon hands it to the graphics card as it is.
#[test]
fn imagine_ignores_a_broken_beat() {
    for (beat, struck) in [(f32::NAN, 0.0), (f32::INFINITY, 0.0), (f32::NEG_INFINITY, 0.0), (-3.0, 0.0), (7.0, 1.0), (0.8, 0.8)] {
        let h = Ear::default().imagine(&[0.6; 64], beat, 5.0, 1.0 / 60.0);
        assert_eq!((h.kick, h.low_hit), (struck, struck), "beat {beat}");
        assert!([h.hit, h.heavy].iter().all(|v| (0.0..=1.0).contains(v)), "beat {beat}: {h:?}");
    }
}

impl Ear {
    /// One that has just heard `sound`, for the tests of what draws it.
    pub fn sounding(rate: f32, sound: impl Fn(f32) -> (f32, f32)) -> Self {
        let mut ear = Self { rate, ..Self::default() };
        for i in 0..TRACE {
            (ear.left[i], ear.right[i]) = sound(i as f32 / rate);
        }
        ear
    }
}
