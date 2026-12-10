//! The Now Playing "Sync" popover: audio source (`Auto` · `Song` · `Video`) with a live
//! status line driven by `SyncClock` and the focus gate, keyboard-accessible `Earlier` /
//! `Later` steppers for lyrics and video timing, and quick recovery actions (`Wrong video?`,
//! `Wrong lyrics?`, `Reset all`).

use crate::api::Track;
use crate::theme::{self, pal};
use crate::video::{Choice, MvAudio, Picture, Sound, UnplacedKind};
use eframe::egui::{self, Align, Color32, FontId, Label, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::time::Duration;

/// Base timing step (ms) for both lyrics and video steppers.
pub(crate) const STEP_MS: i32 = 250;
/// Fine timing step (ms) while `Shift` is held.
pub(crate) const FINE_STEP_MS: i32 = 50;

/// Inputs read from Now Playing's frame snapshot to render the Sync popover.
pub(crate) struct SyncState<'a> {
    pub track: &'a Track,
    pub timed_lyrics: bool,
    pub show_lyrics: bool,
    pub lyric_offset: i32,
    pub lyric_audio: &'a str,
    pub lyrics_on_video: bool,
    pub unplaced_reason: Option<UnplacedKind>,
    pub has_video: bool,
    pub video_on: bool,
    pub video_rendered: bool,
    pub video_failed: bool,
    pub voiced: Option<&'a str>,
    pub picture: Option<&'a Picture>,
    pub choice: Choice,
    /// Pending audio switch for this song: `Some(true)` = switching to video audio,
    /// `Some(false)` = switching to studio/record audio.
    pub revoicing: Option<bool>,
    pub can_pick_version: bool,
    pub spotify_streams: bool,
}

/// Recovery actions that need `&mut App` to carry out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SyncAction {
    /// Open "Choose a version" for the playing song.
    ChooseVersion,
    /// Hide the music video (turn off the Video switch).
    HideVideo,
    /// Clear cached lyrics & offset for the playing song and re-fetch.
    RefetchLyrics,
}

/// Pure inputs for the 1-line live audio status subtitle under the segmented control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AudioStatusInput {
    pub sound: Sound,
    pub voiced: bool,
    pub revoicing: Option<bool>,
    pub video_rendered: bool,
    pub video_failed: bool,
    pub auto_video: bool,
    pub plays_own_sound: bool,
    pub picture_clean: bool,
    pub spotify_streams: bool,
    /// Settings' "Music video audio", which a song left on Auto follows.
    pub global: MvAudio,
    pub lyrics_on_video: bool,
    pub unplaced_reason: Option<UnplacedKind>,
}

/// Live status lines rendered under the `Auto` · `Song` · `Video` control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StatusText {
    pub spinner: bool,
    pub primary: &'static str,
    pub auto_reason: Option<&'static str>,
}

/// Derives the live 1-line status subtitle (and optional `Auto` explanation) from the
/// current playback/video/lyric snapshot.
pub(crate) fn audio_status(s: &AudioStatusInput) -> StatusText {
    let (spinner, primary) = match s.revoicing {
        Some(true) => (true, "Switching to video audio\u{2026}"),
        Some(false) => (true, "Switching to studio audio\u{2026}"),
        None if !s.voiced => {
            if s.video_failed {
                (false, "Playing studio audio \u{b7} video unavailable")
            } else if !s.video_rendered {
                (false, "Playing studio audio \u{b7} waiting for video frame\u{2026}")
            } else if s.plays_own_sound {
                (false, "Playing studio audio \u{b7} switching to video audio\u{2026}")
            } else {
                (false, "Playing studio audio \u{b7} video locked")
            }
        }
        None => {
            let line = match s.unplaced_reason {
                Some(UnplacedKind::Intro) => "Playing video audio \u{b7} intro skit (lyrics paused)",
                Some(UnplacedKind::Scene) => "Playing video audio \u{b7} video scene (lyrics paused)",
                Some(UnplacedKind::Cut) => "Playing video audio \u{b7} cut section (lyrics paused)",
                Some(UnplacedKind::Outro) => "Playing video audio \u{b7} end credits (lyrics paused)",
                None if s.lyrics_on_video => "Playing video audio \u{b7} lyrics timed to video",
                None => "Playing video audio \u{b7} lyrics synced to song",
            };
            (false, line)
        }
    };
    let auto_reason = match (s.sound, s.global) {
        (Sound::Auto, MvAudio::Studio) => Some("Auto follows Settings: Always studio audio"),
        (Sound::Auto, MvAudio::Video) => Some("Auto follows Settings: Always video audio"),
        // (A Spotify stream under a clean video plays the studio copy lined up with it:
        // only one not downloaded yet goes to the video's audio.)
        (Sound::Auto, MvAudio::Auto) if s.auto_video && s.spotify_streams && s.picture_clean => Some("Auto uses video audio until the studio copy lined up with this video is downloaded"),
        (Sound::Auto, MvAudio::Auto) if s.auto_video => Some("Auto uses video audio because this video has a long intro or cuts"),
        _ => None,
    };
    StatusText { spinner, primary, auto_reason }
}

/// Timing delta in milliseconds for `steps` clicks/repeats in `way` (`-1` earlier, `+1` later).
pub(crate) fn step_delta(way: i32, steps: u32, shift: bool) -> i32 {
    let each = if shift { FINE_STEP_MS } else { STEP_MS };
    way.saturating_mul(each).saturating_mul(steps as i32)
}

/// Consistent seconds readout shared by both Lyrics timing and Video timing.
pub(crate) fn format_offset(ms: i32) -> String {
    if ms == 0 {
        "0.00 s".to_owned()
    } else {
        format!("{:+.2} s", ms as f64 / 1000.0)
    }
}

/// Whether the Sync trigger button's active override dot should light.
/// Never lights for an inert/hidden `nudge_ms` under MV audio.
pub(crate) fn has_active_override(timed_lyrics: bool, lyric_offset: i32, has_other_video: bool, voiced: bool, choice: Choice) -> bool {
    (timed_lyrics && lyric_offset != 0) || (has_other_video && (choice.sound != Sound::Auto || (!voiced && choice.nudge_ms != 0)))
}

/// Renders the redesigned Sync popover inside a `Popup::menu` body.
pub(crate) fn show(ui: &mut Ui, s: &SyncState<'_>) -> Option<SyncAction> {
    let p = pal();
    let width = (ui.ctx().content_rect().width() - 24.0).clamp(260.0, 316.0);
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 0.0;

    let mut action = None;
    let mut sections_drawn = 0usize;
    let mut choice_next = s.choice;
    let mut lyric_next = s.lyric_offset;

    let divider = |ui: &mut Ui| {
        ui.add_space(10.0);
        let y = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), y, Stroke::new(1.0, p.border));
        ui.add_space(10.0);
    };

    // Section 1: Audio Source (when non-own MV is active with Video on).
    if let Some(picture) = s.picture {
        sections_drawn += 1;
        ui.label(RichText::new("AUDIO SOURCE").size(11.0).strong().family(theme::bold()).color(p.dim));
        ui.add_space(6.0);
        if let Some(sound) = segmented_sound(ui, width, s.choice.sound) {
            choice_next = Choice { sound, ..choice_next };
        }
        ui.add_space(7.0);
        let auto_video = crate::video::plays_own_sound(s.track, picture, Choice { sound: Sound::Auto, ..s.choice });
        let plays_own = crate::video::plays_own_sound(s.track, picture, s.choice);
        let status = audio_status(&AudioStatusInput {
            sound: s.choice.sound,
            voiced: s.voiced.is_some(),
            revoicing: s.revoicing,
            video_rendered: s.video_rendered,
            video_failed: s.video_failed,
            auto_video,
            plays_own_sound: plays_own,
            picture_clean: picture.clean(),
            spotify_streams: s.spotify_streams,
            global: crate::video::mv_audio(),
            lyrics_on_video: s.lyrics_on_video,
            unplaced_reason: s.unplaced_reason,
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if status.spinner {
                ui.add(egui::Spinner::new().size(11.0).color(p.accent));
            }
            ui.add(Label::new(RichText::new(status.primary).size(11.5).color(p.dim)).wrap());
        });
        if let Some(why) = status.auto_reason {
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new(why).size(11.0).color(p.dim.gamma_multiply(0.8))).wrap());
        }
    }

    // Section 2: Lyrics timing (when timed lyrics are shown).
    if s.timed_lyrics {
        if sections_drawn > 0 {
            divider(ui);
        }
        sections_drawn += 1;
        let (by, reset) = timing_section(ui, "lyrics-timing", "Lyrics timing", width, &s.track.uri, lyric_next, "Back to as timed");
        if let Some(by) = by {
            lyric_next = lyric_next.saturating_add(by);
        }
        if reset {
            lyric_next = 0;
        }
    }

    // Section 3: Video timing (when non-own MV is active with Video on).
    if s.picture.is_some() {
        if sections_drawn > 0 {
            divider(ui);
        }
        sections_drawn += 1;
        if s.voiced.is_none() {
            let (by, reset) = timing_section(ui, "video-timing", "Video timing", width, &s.track.uri, choice_next.nudge_ms, "Back to lined up");
            if let Some(by) = by {
                choice_next = choice_next.nudged(by);
            }
            if reset {
                choice_next = Choice { nudge_ms: 0, ..choice_next };
            }
        } else {
            ui.horizontal(|ui| {
                ui.set_width(width);
                ui.label(RichText::new("Video timing").size(12.5).color(p.dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new("Locked to video audio").size(11.5).color(p.dim));
                });
            });
        }
    }

    // Section 4: Recovery Footer (always shown).
    if sections_drawn > 0 {
        divider(ui);
    }
    let can_reset_all = (s.timed_lyrics && lyric_next != 0) || (s.picture.is_some() && choice_next != Choice::default());
    ui.horizontal(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 6.0;
        let mut has_left = false;
        if s.has_video && s.can_pick_version {
            has_left = true;
            if quiet_link(ui, "Wrong video?", true, p.dim, "Choose another version of this song").clicked() {
                action = Some(SyncAction::ChooseVersion);
                ui.close();
            }
        } else if s.has_video && s.video_on {
            has_left = true;
            if quiet_link(ui, "Hide video", true, p.dim, "Show the cover instead of the music video").clicked() {
                action = Some(SyncAction::HideVideo);
                ui.close();
            }
        }
        if s.show_lyrics {
            if has_left {
                ui.label(RichText::new("\u{b7}").size(12.0).color(p.dim.gamma_multiply(0.6)));
            }
            if quiet_link(ui, "Wrong lyrics?", true, p.dim, "Clear cached lyrics and offset, then look for them again").clicked() {
                action = Some(SyncAction::RefetchLyrics);
                ui.close();
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color = if can_reset_all { p.accent } else { p.dim.gamma_multiply(0.35) };
            let hint = if can_reset_all { "Reset timing offsets and audio source to Auto" } else { "Nothing to reset" };
            if quiet_link(ui, "Reset all", can_reset_all, color, hint).clicked() && can_reset_all {
                lyric_next = 0;
                choice_next = Choice::default();
            }
        });
    });

    if s.timed_lyrics && lyric_next != s.lyric_offset {
        crate::lyrics::set_offset(&s.track.uri, s.lyric_audio, lyric_next);
    }
    if s.picture.is_some() && choice_next != s.choice {
        crate::video::choose(s.track, choice_next);
    }
    action
}

/// 3-way equal-width segmented control (`Auto` · `Song` · `Video`).
fn segmented_sound(ui: &mut Ui, width: f32, active: Sound) -> Option<Sound> {
    let p = pal();
    let (track_rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    ui.painter().rect_filled(track_rect, 8.0, p.hover.gamma_multiply(0.65));
    ui.painter().rect_stroke(track_rect, 8.0, Stroke::new(1.0, p.border.gamma_multiply(0.6)), egui::StrokeKind::Inside);

    let items = [
        (Sound::Auto, "Auto", "Follows Settings > Music video audio; there on Auto, uses studio audio when it lines up cleanly, or video audio for videos with a long intro or cuts"),
        (Sound::Song, "Song", "Always play the studio track's audio under the video"),
        (Sound::Video, "Video", "Always play the music video's own audio"),
    ];
    let seg_w = width / 3.0;
    let mut picked = None;
    for (i, (sound, label, hint)) in items.into_iter().enumerate() {
        let cell = Rect::from_min_size(pos2(track_rect.left() + seg_w * i as f32, track_rect.top()), vec2(seg_w, track_rect.height())).shrink(2.0);
        let resp = ui.interact(cell, ui.scope_id().with(("sync-sound", i)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint);
        let on = active == sound;
        if on {
            ui.painter().rect_filled(cell, 6.0, p.accent);
        } else if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(cell, 6.0, p.hover);
        }
        let ink = if on { p.on_accent() } else if resp.hovered() { p.text } else { p.dim };
        let font = if on { FontId::new(12.0, theme::bold()) } else { FontId::proportional(12.0) };
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, ink);
        ui.painter().galley(cell.center() - galley.size() / 2.0, galley, ink);
        if resp.clicked() && !on {
            picked = Some(sound);
        }
    }
    picked
}

/// One timing section: bold title + fixed-slot `Reset` on the header line, followed by
/// fixed-width `Earlier` / `Later` rounded pill steppers flanking a centered seconds readout.
fn timing_section(ui: &mut Ui, id: &str, title: &str, width: f32, track_uri: &str, current_ms: i32, reset_hint: &str) -> (Option<i32>, bool) {
    let p = pal();
    let set = current_ms != 0;
    let mut reset = false;
    ui.horizontal(|ui| {
        ui.set_width(width);
        ui.label(RichText::new(title).size(12.5).strong().family(theme::bold()).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let color = if set { p.accent } else { p.dim.gamma_multiply(0.35) };
            let hint = if set { reset_hint } else { "Already at 0.00 s" };
            if quiet_link(ui, "Reset", set, color, hint).clicked() && set {
                reset = true;
            }
        });
    });
    ui.add_space(7.0);

    let shift = ui.input(|i| i.modifiers.shift);
    let step_label = if shift { "0.05s" } else { "0.25s" };
    let btn_w = 82.0f32.min((width - 80.0) / 2.0).max(66.0);
    let mid_w = (width - btn_w * 2.0).max(64.0);
    let mut by: Option<i32> = None;

    ui.horizontal(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.x = 0.0;
        let earlier = stepper_button(
            ui,
            (id, "earlier"),
            &format!("\u{2212}{step_label}"),
            btn_w,
            "Earlier by 0.25 s (Shift: 0.05 s). Hold or press Enter to step",
        );
        let steps_e = held_or_clicked(ui, &earlier, track_uri);
        if steps_e > 0 {
            by = Some(by.unwrap_or(0) + step_delta(-1, steps_e, shift));
        }

        let (mid_rect, _) = ui.allocate_exact_size(vec2(mid_w, 28.0), Sense::hover());
        let readout = format_offset(current_ms);
        let ink = if set { p.accent } else { p.dim };
        let galley = ui.painter().layout_no_wrap(readout, FontId::monospace(12.5), ink);
        ui.painter().galley(mid_rect.center() - galley.size() / 2.0, galley, ink);

        let later = stepper_button(
            ui,
            (id, "later"),
            &format!("+{step_label}"),
            btn_w,
            "Later by 0.25 s (Shift: 0.05 s). Hold or press Enter to step",
        );
        let steps_l = held_or_clicked(ui, &later, track_uri);
        if steps_l > 0 {
            by = Some(by.unwrap_or(0) + step_delta(1, steps_l, shift));
        }
    });
    (by, reset)
}

/// Rounded 28px pill stepper button (matches Settings V2 pill geometry, keyboard-focusable).
fn stepper_button(ui: &mut Ui, id: (&str, &str), label: &str, width: f32, hint: &str) -> egui::Response {
    let p = pal();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let down = resp.is_pointer_button_down_on();
    let fill = if down { p.accent.gamma_multiply(0.24) } else if hot { p.hover } else { p.hover.gamma_multiply(0.55) };
    let edge = if hot { p.accent.gamma_multiply(0.75) } else { p.border };
    ui.painter().rect(rect, 8.0, fill, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
    let ink = if hot { p.text } else { p.dim.lerp_to_gamma(p.text, 0.5) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), FontId::monospace(12.0), ink);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint)
}

/// Quiet 12px inline link/action for fixed-slot `Reset` and footer recovery actions.
fn quiet_link(ui: &mut Ui, label: &str, enabled: bool, color: Color32, hint: &str) -> egui::Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.add(Label::new(RichText::new(label).size(12.0).color(color)).selectable(false).sense(sense));
    if enabled && (resp.hovered() || resp.has_focus()) {
        ui.painter().hline(resp.rect.x_range(), resp.rect.bottom() - 1.0, Stroke::new(1.0, color.gamma_multiply(0.7)));
    }
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.on_hover_text(hint)
}

/// How many steps a button held down for `held_ms` has made in all: one as it is
/// pressed, then, from 400 ms on, ten a second, and from 1.4 s (ten steps later) twenty.
pub(crate) fn held_steps(held_ms: u64) -> u32 {
    const FROM: u64 = 400;
    const FASTER: u64 = 1400;
    match held_ms {
        ..FROM => 1,
        ..FASTER => 2 + ((held_ms - FROM) / 100) as u32,
        _ => 2 + ((FASTER - FROM) / 100) as u32 + ((held_ms - FASTER) / 50) as u32,
    }
}

/// A button held down: which song it started on, when it was pressed (seconds, on any
/// clock), how many steps it has made since, and whether the track changed mid-hold.
#[derive(Clone, Debug, Default)]
struct Hold {
    uri: String,
    from: f64,
    made: u32,
    stale: bool,
}

impl Hold {
    fn new(uri: &str, now: f64) -> Self {
        Self { uri: uri.to_owned(), from: now, made: 0, stale: false }
    }

    /// The steps to make at `now` (see `held_steps`): one as it is pressed, and more
    /// the longer it is held, however unevenly the frames come.
    fn steps(&mut self, now: f64) -> u32 {
        if self.stale {
            return 0;
        }
        let due = held_steps(((now - self.from).max(0.0) * 1000.0) as u64);
        let steps = due.saturating_sub(self.made);
        self.made = self.made.max(due);
        steps
    }
}

/// The steps a button makes this frame: press-and-hold repeats via pointer down, OR a
/// single step on keyboard `Enter`/`Space` (or single-frame click) without double-counting
/// normal pointer press+release clicks. Track changes mid-hold never leak onto the next song.
fn held_or_clicked(ui: &Ui, resp: &egui::Response, track_uri: &str) -> u32 {
    let ctx = ui.ctx();
    let key = resp.id.with("sync-held");
    if resp.is_pointer_button_down_on() {
        let now = ctx.input(|i| i.time);
        let mut hold = ctx.data(|d| d.get_temp::<Hold>(key)).unwrap_or_else(|| Hold::new(track_uri, now));
        if hold.uri != track_uri {
            hold.stale = true;
        }
        let steps = hold.steps(now);
        ctx.data_mut(|d| d.insert_temp(key, hold));
        ctx.request_repaint_after(Duration::from_millis(30));
        return steps;
    }
    let was_held = ctx.data_mut(|d| d.remove_temp::<Hold>(key)).is_some();
    if !was_held && resp.clicked() { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_status() -> AudioStatusInput {
        AudioStatusInput {
            sound: Sound::Auto,
            voiced: false,
            revoicing: None,
            video_rendered: true,
            video_failed: false,
            auto_video: false,
            plays_own_sound: false,
            picture_clean: true,
            spotify_streams: false,
            global: MvAudio::Auto,
            lyrics_on_video: false,
            unplaced_reason: None,
        }
    }

    #[test]
    fn clean_spotify_mv_explains_spotify_streams_accurately() {
        // Fixes the old false "doesn't line up with this video cleanly" message on clean
        // Spotify MVs. (Only a stream whose studio copy isn't downloaded is on video audio.)
        let s = audio_status(&AudioStatusInput {
            sound: Sound::Auto,
            voiced: true,
            auto_video: true,
            plays_own_sound: true,
            picture_clean: true,
            spotify_streams: true,
            ..base_status()
        });
        assert!(!s.spinner);
        assert_eq!(s.primary, "Playing video audio \u{b7} lyrics synced to song");
        assert_eq!(s.auto_reason, Some("Auto uses video audio until the studio copy lined up with this video is downloaded"));
        assert!(!s.auto_reason.unwrap().contains("doesn't line up"));
    }

    /// A song left on Auto says it follows "Music video audio" when that is set; a song
    /// with its own choice says nothing of it.
    #[test]
    fn auto_says_it_follows_the_global_setting() {
        let studio = audio_status(&AudioStatusInput { global: MvAudio::Studio, ..base_status() });
        assert_eq!(studio.auto_reason, Some("Auto follows Settings: Always studio audio"));
        let video = audio_status(&AudioStatusInput { global: MvAudio::Video, voiced: true, auto_video: true, plays_own_sound: true, ..base_status() });
        assert_eq!(video.auto_reason, Some("Auto follows Settings: Always video audio"));
        let own = audio_status(&AudioStatusInput { sound: Sound::Song, global: MvAudio::Video, ..base_status() });
        assert_eq!(own.auto_reason, None);
    }

    #[test]
    fn clean_youtube_mv_plays_studio_audio_locked() {
        let s = audio_status(&base_status());
        assert!(!s.spinner);
        assert_eq!(s.primary, "Playing studio audio \u{b7} video locked");
        assert_eq!(s.auto_reason, None);
    }

    #[test]
    fn pieced_mv_and_video_captions_report_accurate_status() {
        let pieced = audio_status(&AudioStatusInput {
            sound: Sound::Auto,
            voiced: true,
            auto_video: true,
            plays_own_sound: true,
            picture_clean: false,
            spotify_streams: false,
            lyrics_on_video: false,
            ..base_status()
        });
        assert_eq!(pieced.primary, "Playing video audio \u{b7} lyrics synced to song");
        assert_eq!(pieced.auto_reason, Some("Auto uses video audio because this video has a long intro or cuts"));

        let captions = audio_status(&AudioStatusInput {
            sound: Sound::Video,
            voiced: true,
            lyrics_on_video: true,
            ..base_status()
        });
        assert_eq!(captions.primary, "Playing video audio \u{b7} lyrics timed to video");
        assert_eq!(captions.auto_reason, None);
    }

    #[test]
    fn unplaced_stretches_surface_paused_lyrics_reason() {
        for (kind, expected) in [
            (UnplacedKind::Intro, "Playing video audio \u{b7} intro skit (lyrics paused)"),
            (UnplacedKind::Scene, "Playing video audio \u{b7} video scene (lyrics paused)"),
            (UnplacedKind::Cut, "Playing video audio \u{b7} cut section (lyrics paused)"),
            (UnplacedKind::Outro, "Playing video audio \u{b7} end credits (lyrics paused)"),
        ] {
            let s = audio_status(&AudioStatusInput {
                voiced: true,
                unplaced_reason: Some(kind),
                ..base_status()
            });
            assert_eq!(s.primary, expected);
        }
    }

    #[test]
    fn revoicing_and_waiting_for_frame_states_report_clearly() {
        let to_vid = audio_status(&AudioStatusInput { revoicing: Some(true), ..base_status() });
        assert!(to_vid.spinner);
        assert_eq!(to_vid.primary, "Switching to video audio\u{2026}");

        let to_song = audio_status(&AudioStatusInput { revoicing: Some(false), ..base_status() });
        assert!(to_song.spinner);
        assert_eq!(to_song.primary, "Switching to studio audio\u{2026}");

        let waiting = audio_status(&AudioStatusInput { video_rendered: false, ..base_status() });
        assert_eq!(waiting.primary, "Playing studio audio \u{b7} waiting for video frame\u{2026}");

        let failed = audio_status(&AudioStatusInput { video_failed: true, ..base_status() });
        assert_eq!(failed.primary, "Playing studio audio \u{b7} video unavailable");
    }

    #[test]
    fn stepper_delta_uses_250ms_and_50ms_with_shift() {
        assert_eq!(step_delta(-1, 1, false), -250);
        assert_eq!(step_delta(1, 1, false), 250);
        assert_eq!(step_delta(-1, 1, true), -50);
        assert_eq!(step_delta(1, 1, true), 50);
        assert_eq!(step_delta(1, 3, false), 750);
        assert_eq!(step_delta(-1, 4, true), -200);
        assert_eq!(format_offset(0), "0.00 s");
        assert_eq!(format_offset(250), "+0.25 s");
        assert_eq!(format_offset(-50), "-0.05 s");
    }

    #[test]
    fn active_override_dot_ignores_inert_nudge_under_mv_audio() {
        let nudged_auto = Choice { nudge_ms: 500, sound: Sound::Auto };
        // Under MV audio (`voiced == true`), nudge_ms is inert -> dot stays off!
        assert!(!has_active_override(true, 0, true, true, nudged_auto));
        // Under Song audio (`voiced == false`), nudge_ms is active -> dot lights!
        assert!(has_active_override(true, 0, true, false, nudged_auto));
        // Explicit sound choice lights under MV audio too.
        assert!(has_active_override(true, 0, true, true, Choice { nudge_ms: 0, sound: Sound::Video }));
        // Lyric offset lights when timed lyrics are shown.
        assert!(has_active_override(true, -250, false, false, Choice::default()));
        assert!(!has_active_override(false, -250, false, false, Choice::default()));
    }

    #[test]
    fn a_held_nudge_waits_then_quickens_and_stops_on_track_change() {
        assert_eq!([held_steps(0), held_steps(399), held_steps(400), held_steps(499), held_steps(500)], [1, 1, 2, 2, 3]);
        assert_eq!([held_steps(1399), held_steps(1400), held_steps(1450), held_steps(2400)], [11, 12, 13, 32]);
        let mut hold = Hold::new("spotify:track:a", 100.0);
        let made: Vec<u32> = [100.0, 100.016, 100.39, 100.41, 100.45, 100.62, 101.42, 101.42, 101.52].iter().map(|now| hold.steps(*now)).collect();
        assert_eq!(made, [1, 0, 0, 1, 0, 2, 8, 0, 2]);
        assert_eq!(made.iter().sum::<u32>(), held_steps(1520));
        assert_eq!(hold.steps(99.0), 0);
        // Track change mid-hold marks it stale so zero steps leak onto the next song.
        hold.stale = true;
        assert_eq!(hold.steps(105.0), 0);
    }

    #[test]
    fn held_or_clicked_supports_keyboard_enter_and_avoids_double_counting_pointer_clicks() {
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 200.0));
        let mut btn_rect = Rect::NOTHING;

        // Frame 0: lay out button.
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), time: Some(1.0), ..Default::default() }, |ui| {
            let r = stepper_button(ui, ("t", "later"), "+0.25s", 80.0, "Later");
            btn_rect = r.rect;
            assert_eq!(held_or_clicked(ui, &r, "spotify:track:1"), 0);
        });
        out.textures_delta.clear();

        // Pointer press (frame 1) -> 1 step; pointer release (frame 2) -> 0 steps (no double count!).
        let at = btn_rect.center();
        let mut total = 0u32;
        for (t, pressed) in [(1.05, true), (1.10, false)] {
            let events = vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() },
            ];
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), time: Some(t), events, ..Default::default() }, |ui| {
                let r = stepper_button(ui, ("t", "later"), "+0.25s", 80.0, "Later");
                total += held_or_clicked(ui, &r, "spotify:track:1");
            });
            out.textures_delta.clear();
        }
        assert_eq!(total, 1, "pointer click must count exactly once, not twice");

        // Keyboard focus + Enter triggers 1 step.
        let mut kb_steps = 0u32;
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), time: Some(1.2), ..Default::default() }, |ui| {
            let r = stepper_button(ui, ("t", "later"), "+0.25s", 80.0, "Later");
            r.request_focus();
            assert_eq!(held_or_clicked(ui, &r, "spotify:track:1"), 0);
        });
        out.textures_delta.clear();
        let events = vec![egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }];
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), time: Some(1.25), events, ..Default::default() }, |ui| {
            let r = stepper_button(ui, ("t", "later"), "+0.25s", 80.0, "Later");
            kb_steps += held_or_clicked(ui, &r, "spotify:track:1");
        });
        out.textures_delta.clear();
        assert_eq!(kb_steps, 1, "keyboard Enter on focused stepper must step once");
    }
}
