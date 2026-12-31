//! Songs of a shared playlist that are known by name only: its sharer's own files, whose
//! sound never left their computer. Asked to, noobify looks for each by its artist, title
//! and length, and offers what it found as what it is, a guess: the listener takes it or
//! leaves the song out, one by one or all at once.
//!
//! The looking is `resolve`'s (its matcher, and its memory of what was found), one song
//! at a time, with its pauses between two questions, and never more than `MOST` for one
//! click: a long playlist asks for no more than that until it is clicked again. What
//! YouTube is asked counts in `limits` as any other search, and isn't asked while that
//! holds noobify back.
//!
//! So these are real questions over the internet, and are meant to be: the click is the
//! listener asking for them. Nothing is asked before it: opening a shared list, or
//! drawing this, looks at what is here alone. And a click has its limits: `MOST` songs,
//! the pauses between two questions, and YouTube's hour as `limits` keeps it, the part
//! held back for songs that play included.

use super::*;
use crate::resolve::{Answer, ImpSong, Lookups};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The most songs one click looks for.
const MOST: usize = 20;
/// Between two questions of the catalogue, and of YouTube (as `resolve` has them).
const CATALOG_GAP: Duration = Duration::from_millis(1500);
const YOUTUBE_GAP: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(crate) enum State {
    /// Not looked for yet.
    Wanted,
    /// In this click's songs.
    Looking,
    Found(Box<Track>),
    /// Nothing has its name, artist and length.
    Nothing,
    /// It couldn't be asked now (offline, or YouTube holds noobify back).
    Later,
}

impl State {
    fn of(answer: Answer) -> State {
        match answer {
            Answer::Found(t) => State::Found(Box::new(t)),
            Answer::NotFound => State::Nothing,
            Answer::Unknown => State::Later,
        }
    }
}

/// The page visit's suggestions, by the `named:` uri of each song.
#[derive(Default)]
pub(crate) struct Suggest {
    visit: u64,
    states: std::collections::HashMap<String, State>,
    stop: Arc<AtomicBool>,
    busy: bool,
}

impl Drop for Suggest {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// What was found for one song (none: the click's songs are done).
pub(crate) struct Suggested {
    visit: u64,
    found: Option<(String, State)>,
}

fn wanted(t: &Track) -> ImpSong {
    ImpSong { name: t.name.clone(), artist: t.artists.clone(), album: t.album.clone(), dur_ms: t.duration_ms, ..Default::default() }
}

/// Looks for `songs`, the first `MOST` of them, telling what came of each; stops when
/// told to.
fn look_for(songs: Vec<(String, ImpSong)>, look: &Lookups, stop: &AtomicBool, mut tell: impl FnMut(String, State)) {
    for (uri, song) in songs.into_iter().take(MOST) {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        tell(uri, State::of(crate::resolve::resolve_with(&song, look, crate::now_secs())));
    }
}

/// Puts `found` (none: nothing) in the place of the song `named` in a page's list, and
/// in the seams of its mix.
fn settle(tracks: &mut Vec<Track>, mix: &mut Option<crate::transitions::PlaylistMix>, named: &str, found: Option<&Track>) {
    // (Already in the list as what it was found to be: once.)
    match found.filter(|f| tracks.iter().all(|t| t.uri != f.uri)) {
        Some(f) => {
            for t in tracks.iter_mut().filter(|t| t.uri == named) {
                *t = Track { added_at: t.added_at, ..f.clone() };
            }
            for e in mix.iter_mut().flat_map(|m| &mut m.edges) {
                for uri in [&mut e.from_uri, &mut e.to_uri] {
                    if uri == named {
                        uri.clone_from(&f.uri);
                    }
                }
            }
        }
        None => {
            tracks.retain(|t| t.uri != named);
            if let Some(m) = mix {
                m.edges.retain(|e| e.from_uri != named && e.to_uri != named);
            }
        }
    }
}

impl App {
    fn look_for_matches(&mut self, ctx: &egui::Context) {
        let songs: Vec<(String, ImpSong)> = self.page.tracks.iter().filter(|t| crate::resolve::is_named(&t.uri)).filter(|t| matches!(self.suggest.states.get(&t.uri), None | Some(State::Wanted | State::Later))).map(|t| (t.uri.clone(), wanted(t))).take(MOST).collect();
        for (uri, _) in &songs {
            self.suggest.states.insert(uri.clone(), State::Looking);
        }
        self.suggest.busy = true;
        let (tx, wake, visit, stop) = (self.tx.clone(), ctx.clone(), self.visit, self.suggest.stop.clone());
        crate::pool::spawn(move || {
            let tell = |found| {
                let _ = tx.send(crate::Msg::Guessed(Suggested { visit, found }));
                wake.request_repaint();
            };
            // (Waited a little at a time, so that leaving the page ends it at once.)
            let paced = |last: &std::cell::Cell<Option<Instant>>, gap: Duration| {
                while last.get().is_some_and(|at| at.elapsed() < gap) && !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                last.set(Some(Instant::now()));
            };
            let (catalog_last, youtube_last) = (Default::default(), Default::default());
            let held = || stop.load(Ordering::Relaxed) || !crate::net::up() || crate::net::sealed();
            let catalog = |artist: &str, title: &str| {
                paced(&catalog_last, CATALOG_GAP);
                if held() { None } else { crate::catalog::find_answered(artist, title) }
            };
            let youtube = |words: &str| {
                if held() || crate::limits::YOUTUBE_BROWSE.limited() {
                    return None;
                }
                paced(&youtube_last, YOUTUBE_GAP);
                (!held() && !crate::limits::YOUTUBE_BROWSE.limited()).then(|| crate::youtube::search_songs(words))
            };
            look_for(songs, &Lookups { catalog: &catalog, youtube: &youtube }, &stop, |uri, state| tell(Some((uri, state))));
            tell(None);
        });
    }

    pub(crate) fn suggested(&mut self, said: Suggested) {
        if said.visit != self.visit || self.suggest.visit != self.visit {
            return;
        }
        match said.found {
            Some((uri, state)) => drop(self.suggest.states.insert(uri, state)),
            None => self.suggest.busy = false,
        }
    }

    /// Under a shared playlist's header: its songs known by name only, and what each may
    /// be.
    pub(super) fn suggest_ui(&mut self, ui: &mut Ui) {
        if self.page.label != "shared list" {
            return;
        }
        if self.suggest.visit != self.visit {
            let mut fresh = Suggest::default();
            fresh.visit = self.visit;
            self.suggest = fresh;
        }
        let named: Vec<Track> = self.page.tracks.iter().filter(|t| crate::resolve::is_named(&t.uri)).cloned().collect();
        if named.is_empty() {
            return;
        }
        let p = pal();
        let state = |t: &Track| self.suggest.states.get(&t.uri).cloned().unwrap_or(State::Wanted);
        let left = named.iter().filter(|t| matches!(state(t), State::Wanted | State::Later)).count();
        let found: Vec<(String, Track)> = named.iter().filter_map(|t| if let State::Found(f) = state(t) { Some((t.uri.clone(), *f)) } else { None }).collect();
        let (mut look, mut picks): (bool, Vec<(String, Option<Track>)>) = (false, Vec::new());
        Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let words = match named.len() {
                1 => "1 song here is a file of its sharer's own, known by name only.".to_owned(),
                n => format!("{n} songs here are files of their sharer's own, known by name only."),
            };
            ui.add(Label::new(RichText::new(words).size(13.0).color(p.text)).wrap());
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                if self.suggest.busy {
                    ui.add(crate::spinner::Spinner::new().size(12.0).color(p.dim));
                    ui.label(RichText::new("Looking for matches, one song at a time").size(12.0).color(p.dim));
                } else if left > 0 {
                    let label = if left > MOST { format!("Suggest matches for the next {MOST}") } else { "Suggest matches".to_owned() };
                    look = chip_enabled(ui, &label, false, crate::net::up()).on_hover_text("Looks for each by its artist, title and length").on_disabled_hover_text(crate::net::NEEDS).clicked();
                }
                if found.len() > 1 && chip(ui, &format!("Use all {} suggestions", found.len()), false) {
                    picks.extend(found.iter().map(|(uri, t)| (uri.clone(), Some(t.clone()))));
                }
            });
            let looked: Vec<(&Track, State)> = named.iter().map(|t| (t, state(t))).filter(|(_, s)| !matches!(s, State::Wanted | State::Looking)).collect();
            if looked.is_empty() {
                return;
            }
            ui.add_space(6.0);
            inner_list(ui, egui::ScrollArea::vertical().id_salt("suggestions").max_height(220.0).auto_shrink([false, true]), |ui| {
                for (t, state) in looked {
                    ui.push_id(&t.uri, |ui| {
                        ui.add(Label::new(RichText::new(named_line(t)).size(13.0).color(p.text)).truncate());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                            let words = match &state {
                                State::Found(f) => format!("Suggestion: {} ({})", named_line(f), source_name(f)),
                                State::Nothing => "Nothing found that fits".to_owned(),
                                _ => "Couldn't look just now".to_owned(),
                            };
                            ui.add(Label::new(RichText::new(words).size(12.0).color(p.dim)).wrap());
                            if let State::Found(f) = &state && chip(ui, "Use it", true) {
                                picks.push((t.uri.clone(), Some((**f).clone())));
                            }
                            if chip(ui, "Leave it out", false) {
                                picks.push((t.uri.clone(), None));
                            }
                        });
                        ui.add_space(6.0);
                    });
                }
            });
        });
        if look {
            let ctx = ui.ctx().clone();
            self.look_for_matches(&ctx);
        }
        if !picks.is_empty() {
            for (uri, found) in &picks {
                settle(&mut self.page.tracks, &mut self.page.shared_mix, uri, found.as_ref());
                self.suggest.states.remove(uri);
            }
            if let Some(Nav::YouTube(url)) = &self.nav {
                crate::transitions::set_ephemeral(url, self.page.shared_mix.clone());
            }
        }
    }
}

/// "Artist - Title, 3:12".
fn named_line(t: &Track) -> String {
    let by = if t.artists.is_empty() { String::new() } else { format!("{} \u{2013} ", t.artists) };
    let long = if t.duration_ms > 0 { format!(", {}", time(t.duration_ms)) } else { String::new() };
    format!("{by}{}{long}", t.name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn named(i: usize) -> (String, ImpSong) {
        let song = ImpSong { name: format!("Suggest {} {i}", std::process::id()), artist: "Own Artist".into(), dur_ms: 200_000, ..Default::default() };
        (crate::resolve::named_uri(&song.artist, &song.name), song)
    }

    /// A long list asks for no more than `MOST` songs a click, each service once a song,
    /// and what was found before isn't asked again.
    #[test]
    fn a_long_list_never_floods() {
        let (catalog, youtube) = (Cell::new(0), Cell::new(0));
        let find = |_: &str, _: &str| { catalog.set(catalog.get() + 1); Some(None) };
        let search = |words: &str| {
            youtube.set(youtube.get() + 1);
            let name = words.trim_start_matches("Own Artist ").to_owned();
            Some(vec![Track { uri: format!("youtube:{}", youtube.get()), name, artists: "Own Artist".into(), duration_ms: 201_000, ..Default::default() }])
        };
        let look = Lookups { catalog: &find, youtube: &search };
        let stop = AtomicBool::new(false);
        let songs: Vec<_> = (0..500).map(named).collect();
        let mut told = Vec::new();
        look_for(songs.clone(), &look, &stop, |uri, s| told.push((uri, s)));
        // (Twenty, said as a number: a larger `MOST` is another promise.)
        assert_eq!((told.len(), catalog.get(), youtube.get()), (20, 20, 20));
        assert!(told.iter().all(|(_, s)| matches!(s, State::Found(t) if t.duration_ms == 201_000)));
        look_for(songs.clone(), &look, &stop, |_, _| {});
        assert_eq!((catalog.get(), youtube.get()), (MOST, MOST), "remembered");
        // Left: nothing more is asked.
        stop.store(true, Ordering::Relaxed);
        look_for(songs[100..].to_vec(), &look, &stop, |_, _| panic!("told after it was left"));
        assert_eq!((catalog.get(), youtube.get()), (MOST, MOST));
    }

    #[test]
    fn a_suggestion_is_taken_or_the_song_left_out() {
        use crate::transitions::{PlaylistMix, TransitionEdge};
        let t = |uri: &str| Track { uri: uri.into(), name: uri.into(), added_at: 7, ..Default::default() };
        let edge = |a: &str, b: &str| TransitionEdge { from_uri: a.into(), to_uri: b.into(), ..Default::default() };
        let (mut list, mut mix) = (vec![t("youtube:a"), t("named:1"), t("named:2")], Some(PlaylistMix { edges: vec![edge("youtube:a", "named:1"), edge("named:1", "named:2")], ..Default::default() }));
        settle(&mut list, &mut mix, "named:1", Some(&Track { added_at: 0, ..t("deezer:9") }));
        assert_eq!(list.iter().map(|t| (t.uri.as_str(), t.added_at)).collect::<Vec<_>>(), [("youtube:a", 7), ("deezer:9", 7), ("named:2", 7)]);
        assert_eq!(mix.as_ref().unwrap().edges.iter().map(|e| (e.from_uri.as_str(), e.to_uri.as_str())).collect::<Vec<_>>(), [("youtube:a", "deezer:9"), ("deezer:9", "named:2")]);
        settle(&mut list, &mut mix, "named:2", None);
        assert_eq!((list.len(), mix.unwrap().edges.len()), (2, 1));
        // Found to be one that is in the list already: not twice.
        let mut list = vec![t("youtube:a"), t("named:1")];
        settle(&mut list, &mut None, "named:1", Some(&t("youtube:a")));
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn a_suggestion_says_whose_song_it_is_and_how_long() {
        let t = Track { name: "Title".into(), artists: "Artist".into(), duration_ms: 192_000, ..Default::default() };
        assert_eq!(named_line(&t), "Artist \u{2013} Title, 3:12");
    }
}
