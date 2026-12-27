//! How long the library's own work takes with 5,000 and 20,000 made-up songs: run by
//! hand, `cargo test --release library_bench -- --ignored --nocapture`. Each number is
//! the middle one of several runs, in milliseconds.

use crate::api::Track;
use crate::arrange::{Arranged, Sort, View};
use crate::resolve::{ImpList, ImpSong, Imported};
use std::time::Instant;

const SIZES: [usize; 2] = [5_000, 20_000];

/// The middle one of `runs` timings of `f`, in milliseconds.
fn middle<R>(runs: usize, mut f: impl FnMut(usize) -> R) -> f64 {
    let mut took: Vec<f64> = (0..runs)
        .map(|run| {
            let began = Instant::now();
            std::hint::black_box(f(run));
            began.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    took.sort_by(f64::total_cmp);
    took[runs / 2]
}

fn songs(n: usize, run: usize) -> Vec<ImpSong> {
    (0..n).map(|i| ImpSong { name: format!("Song {} of run {run}", i * 7919 % n), artist: format!("Artist {}", i % 700), album: format!("Album {}", i % 2300), dur_ms: 120_000 + (i as u32 * 37) % 180_000, isrc: None, added: 1_700_000_000 + i as u64 }).collect()
}

#[test]
#[ignore]
fn large_libraries() {
    crate::store::test_profile();
    for n in SIZES {
        let save = |run: usize| {
            let name = format!("bench {n} {run}");
            crate::resolve::save(Imported { playlists: vec![ImpList { name: name.clone(), songs: songs(n, run), source: "CSV".into() }], ..Default::default() }).unwrap();
            crate::library::playlists(&[]).into_iter().find(|c| c.name == name).unwrap().id
        };
        let mut id = String::new();
        let import = middle(3, |run| {
            if !id.is_empty() {
                crate::library::delete(&id);
            }
            id = save(run);
        });
        println!("{n}: import {import:.1} ms");
        let rows = crate::youtube::extras(&id);
        let found: Vec<(String, Track)> = rows.iter().take(200).enumerate().map(|(i, t)| (t.uri.clone(), Track { uri: format!("deezer:{n}{i:05}"), ..t.clone() })).collect();
        let put = middle(5, |run| put_in_place(&found[run * 40..run * 40 + 40]));
        println!("{n}: 40 songs found put in their places {put:.1} ms");
        let file = crate::config::dir().join("playlist-extras.json");
        println!("{n}: the file {:.1} MB; read and understood {:.1} ms", std::fs::metadata(&file).map_or(0, |m| m.len()) as f64 / 1e6, middle(7, |_| serde_json::from_slice::<std::collections::HashMap<String, Vec<Track>>>(&std::fs::read(&file).unwrap()).unwrap().len()));
        println!("{n}: the list opened {:.2} ms", middle(9, |_| crate::youtube::extras(&id).len()));
        let rows = crate::youtube::extras(&id);
        let all = || (0..rows.len()).collect::<Vec<usize>>();
        let view = View { sort: Sort::Artist, ..Default::default() };
        println!("{n}: sorted anew {:.1} ms", middle(9, |_| Arranged::default().of(&rows, all(), &view, None).len()));
        let mut arranged = Arranged::default();
        arranged.of(&rows, all(), &view, None);
        println!("{n}: sorted already, each frame {:.3} ms", middle(101, |_| arranged.of(&rows, all(), &view, None).len()));
        let lowered: Vec<String> = rows.iter().map(|t| format!("{}\u{1}{}\u{1}{}", t.name, t.artists, t.album).to_lowercase()).collect();
        println!("{n}: filtered, each frame {:.3} ms", middle(101, |_| (crate::arrange::stamp(&rows), lowered.iter().filter(|l| l.contains("song 77")).count())));
        println!("{n}: the menu's look for a song in every playlist {:.2} ms", middle(9, |_| crate::library::holding("youtube:aaaaaaaaaaa", &[id.clone()]).len()));
        crate::library::delete(&id);
    }
}

fn put_in_place(found: &[(String, Track)]) {
    crate::resolve::replace(found);
}

/// From a tone reaching the visualizer's tap until its bar stands at half its height
/// (fed and drawn every 10 ms, as a 100 Hz screen would), and what one frame's bars
/// cost. The sound card's own delay, which the tap runs ahead of, isn't in it.
#[test]
#[ignore]
fn sound_to_bars() {
    const RATE: f32 = 48_000.0;
    for hz in [80.0, 440.0, 4_000.0] {
        let mut viz = crate::viz::Viz::new();
        let mut at = 0;
        let mut feed = |loud: f32| {
            let block: Vec<(f32, f32)> = (at..at + 480)
                .map(|i| {
                    let s = loud * (std::f32::consts::TAU * hz * i as f32 / RATE).sin();
                    (s, s)
                })
                .collect();
            at += 480;
            crate::viz::tap(crate::viz::Source::Output, &block, RATE);
        };
        // (A whisper first, so the window is full and the reference low.)
        for _ in 0..60 {
            feed(0.000_1);
            viz.bars(64, 0.01, true);
        }
        for _ in 0..200 {
            feed(0.0);
            viz.bars(64, 0.01, true);
        }
        let late = (1..100).find(|_| {
            feed(0.5);
            viz.bars(64, 0.01, true).0.iter().any(|b| *b > 0.5)
        });
        println!("{hz} Hz: half height after {} ms; one frame's bars {:.3} ms", late.unwrap_or(0) * 10, middle(301, |_| viz.bars(64, 0.01, true).0.len()));
    }
}
