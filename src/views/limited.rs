//! What is said while YouTube limits noobify: the card with what is going on and what can
//! be done about it (on a page YouTube couldn't be asked for, on Downloads, and over the
//! player bar's note), the offer to play another take of a song, and the player bar's line
//! for a song that couldn't be played, which always says so in words that fit.

use super::*;
use crate::limits::{Check, Limiter, Why, YOUTUBE_BROWSE, YOUTUBE_MEDIA};

/// What was asked for on a card, for the app to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct CardAct {
    /// Strict Play-Only turned on.
    pub strict: bool,
    /// The rate-limit log, in the feedback form.
    pub log: bool,
}

/// The gate a page is held by: YouTube's lists', or, with those open, its player's.
pub(super) fn holding() -> &'static Limiter {
    if YOUTUBE_BROWSE.limited() { &YOUTUBE_BROWSE } else { &YOUTUBE_MEDIA }
}

/// The button that has YouTube asked now, and what the card says of the wait beside it:
/// one time counted down at once, the wait's own or, just after the listener asked, how
/// long until they may again.
fn waits(checking: bool, turn: u64, left: u64) -> (String, String) {
    let by_itself = match left {
        0 => "Checking whether YouTube answers again\u{2026}".to_owned(),
        s => format!("Checks again by itself in {}:{:02}", s / 60, s % 60),
    };
    match (checking, turn) {
        (true, _) => ("Checking\u{2026}".to_owned(), "Asking YouTube\u{2026}".to_owned()),
        (false, 0) => ("Retry now".to_owned(), by_itself),
        (false, s) => (format!("Retry in {s}s"), "Still limited. noobify also checks again by itself.".to_owned()),
    }
}

/// What the card's "Strict mode" does, under it.
const STRICT_SAID: &str = "Strict mode asks YouTube only for songs you play.";

/// The card's contents, for a place with a frame of its own.
pub(super) fn limit_body(ui: &mut Ui, yt: &'static Limiter) -> CardAct {
    let p = pal();
    let mut act = CardAct::default();
    let why = yt.said().map_or(Why::TooMany, |(why, _)| why);
    let (come, left) = yt.waited().unwrap_or((1.0, 0));
    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
    // (The badge as wide as its words, and never cut: it is what the rest is about.)
    let (icon, tone) = match why {
        Why::Bot => ("\u{f132}", p.accent2),
        Why::TooMany => ("\u{f017}", p.accent2),
    };
    let words = ui.painter().layout_no_wrap(format!("{icon}{}{}", theme::gap(), why.badge()), FontId::new(11.5, theme::bold()), tone);
    let (badge, _) = ui.allocate_exact_size(words.size() + vec2(18.0, 8.0), Sense::hover());
    ui.painter().rect(badge, badge.height() / 2.0, tone.gamma_multiply(0.12), Stroke::new(1.0, tone.gamma_multiply(0.55)), egui::StrokeKind::Inside);
    ui.painter().galley(badge.center() - words.size() / 2.0, words, tone);
    ui.add_space(2.0);
    ui.label(RichText::new("YouTube is limiting noobify for now").size(15.0).strong().family(theme::bold()).color(p.text));
    ui.add(Label::new(RichText::new(why.advice()).size(12.5).color(p.dim)).wrap());
    if let Some(hint) = crate::youtube::health::hint(yt.bot_holds()) {
        ui.add_space(2.0);
        ui.add(Label::new(RichText::new(hint).size(12.5).color(p.text)).wrap());
    }
    ui.add_space(4.0);
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
    ui.painter().rect_filled(bar, 2.0, theme::control_edge().gamma_multiply(0.45));
    ui.painter().rect_filled(bar.with_max_x(bar.left() + bar.width() * come), 2.0, p.accent);
    let checking = yt.check() == Some(Check::Checking);
    let turn = yt.turn_in();
    let (retry, said) = waits(checking, turn, left);
    let line = ui.add(Label::new(RichText::new(said).size(12.0).color(p.dim)).wrap());
    if let Some(when) = yt.said_words() {
        line.on_hover_text(format!("{when}."));
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        if pill_enabled(ui, &retry, !checking && turn == 0, !checking && turn == 0, "Ask YouTube now whether it answers again", "Asked a moment ago: once a minute at most, so the wait doesn't grow").clicked() {
            yt.try_now();
        }
        if crate::playfirst::mode() != crate::playfirst::Mode::Strict {
            act.strict = pill(ui, "Strict mode", false, "Strict Play-Only: noobify asks YouTube only for the songs you play, and gets none ready before. Changed back in Settings");
        }
        act.log = pill(ui, "Send rate-limit log", false, "Opens a bug report with what noobify asked of YouTube before this: kinds and times only, no songs. You see all of it before it is sent");
    });
    if crate::playfirst::mode() != crate::playfirst::Mode::Strict {
        ui.add(Label::new(RichText::new(STRICT_SAID).size(12.0).color(p.dim)).wrap());
    }
    ui.ctx().request_repaint_after(Duration::from_millis(500));
    act
}

/// The card on a page: raised off it, no wider than reads well.
pub(super) fn limit_card(ui: &mut Ui, yt: &'static Limiter) -> CardAct {
    let p = pal();
    let shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if p.light() { 32 } else { 80 }) };
    let shown = popover_frame().shadow(shadow).inner_margin(egui::Margin::same(16)).show(ui, |ui| {
        ui.set_width((ui.available_width()).min(520.0));
        ui.vertical(|ui| limit_body(ui, yt)).inner
    });
    crate::surface::paint_bevel(ui, shown.response.rect, &p, theme::pane().gloss);
    ui.add_space(10.0);
    shown.inner
}

impl App {
    /// Does what was asked for on a card.
    pub(super) fn limit_acts(&mut self, act: CardAct) {
        if act.strict {
            let strict = crate::playfirst::Mode::Strict;
            crate::config::update(|c| c.fetching = strict);
            crate::playfirst::set_mode(strict);
            self.toast = Some((std::time::Instant::now(), "Strict Play-Only is on: noobify asks YouTube only for the songs you play. Settings changes it back.".to_owned()));
        }
        if act.log {
            self.feedback = Some(crate::feedback::Draft::rate_limit_log());
        }
    }

    /// Over the page: the song on now couldn't be had from YouTube, and SoundCloud only
    /// has other takes of it. The closest is offered by its own name, and plays only if it
    /// is asked for.
    pub(super) fn take_banner(&mut self, ui: &mut Ui) {
        let Some(player) = &self.player else { return };
        let track = {
            let s = player.state.locked();
            if !s.failed && !self.demo {
                return;
            }
            s.current().cloned()
        };
        let Some((track, take)) = track.and_then(|t| crate::youtube::take_offered(&t).map(|take| (t, take))) else { return };
        if crate::youtube::take_playing(&track) || crate::along::following().is_some() {
            return;
        }
        let p = pal();
        let mut play = false;
        popover_frame().shadow(egui::Shadow::NONE).inner_margin(egui::Margin::symmetric(14, 10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.add(Label::new(RichText::new(crate::youtube::ONLY_TAKES).size(13.0).color(p.text)).wrap());
            let words = format!("Play closest take ({})", take.words());
            let room = ui.available_width();
            let shown = fit_words(&words, room, &|w| pill_width(ui, w));
            play = pill(ui, &shown, true, &format!("{}\nPlayed this once, from SoundCloud. It is never kept as the song, and once YouTube answers the song is its own again.", take.words()));
        });
        ui.add_space(8.0);
        if play && crate::youtube::choose_take(&track) {
            player.load_chosen();
        }
    }
}

/// `words`, or as much of them as fits `room` with "…" for the rest.
fn fit_words(words: &str, room: f32, wide: &dyn Fn(&str) -> f32) -> String {
    if wide(words) <= room {
        return words.to_owned();
    }
    let chars: Vec<char> = words.chars().collect();
    (1..chars.len()).rev().map(|n| format!("{}\u{2026})", chars[..n].iter().collect::<String>().trim_end())).find(|w| wide(w) <= room).unwrap_or_else(|| "Play closest take".to_owned())
}

/// Why a song couldn't be played, for the player bar: the whole of it, then shorter and
/// shorter ways to say it, the last a couple of words.
fn ways_to_say(e: &str) -> Vec<String> {
    let whole = crate::said::short(e, "YouTube");
    let mut ways = vec![whole];
    if e == crate::youtube::ONLY_TAKES || e == crate::youtube::NO_SOUND_COPY {
        ways.push("YouTube limited \u{b7} no SoundCloud copy".into());
        ways.push(if e == crate::youtube::ONLY_TAKES { "YT limited \u{b7} only remixes" } else { "YT limited \u{b7} no SC copy" }.into());
        ways.push("YT limited".into());
    } else if e.contains("YouTube is limiting noobify") {
        ways.push("YouTube is limiting noobify".into());
        ways.push("YouTube limited".into());
        ways.push("YT limited".into());
    } else if e.starts_with(crate::net::OFFLINE) {
        ways.push("Offline".into());
    } else {
        ways.push(crate::said::said(e, "YouTube").headline);
        ways.push("Couldn't play".into());
        ways.push("Can't play".into());
    }
    ways
}

/// How the buttons beside an error are drawn, for the room there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Acts {
    /// Each by its word.
    Words,
    /// Each as an icon, its word on hover.
    Icons,
    /// Retry alone (or Skip, once there is no Retry): the transport has the next song's
    /// button beside it anyway.
    One,
    /// None: the words alone, on the narrowest.
    None,
}

/// A button drawn as an icon.
const ICON: f32 = 22.0;
/// The "Report" link and the air before it.
const REPORT: f32 = 46.0;
/// Between the words and the buttons.
const AIR: f32 = 6.0;

impl Acts {
    /// How wide the buttons are: Retry and Skip (`acts`: whether there is a Retry; none
    /// listening along) and Report.
    pub(super) fn width(self, acts: Option<bool>) -> f32 {
        let buttons = acts.map_or(0, |retry| 1 + usize::from(retry));
        match self {
            Acts::Words => acts.map_or(0.0, |retry| failed_actions_w(retry) + AIR) + REPORT,
            Acts::Icons => (buttons + 1) as f32 * ICON + AIR,
            Acts::One => ICON + AIR,
            Acts::None => 0.0,
        }
    }
}

/// What the player bar says of an error in `room`, and how its buttons are drawn: words
/// that fit whole, always, however little room there is; the longest that do, short of
/// giving up the buttons' own words for it.
pub(super) fn bar_error(e: &str, room: f32, acts: Option<bool>, wide: &dyn Fn(&str) -> f32) -> (String, Acts) {
    let ways = ways_to_say(e);
    let last = ways.len() - 1;
    let tries = [(Acts::Words, 0..last), (Acts::Icons, 0..last), (Acts::Words, last..ways.len()), (Acts::Icons, last..ways.len()), (Acts::One, 0..ways.len()), (Acts::None, 0..ways.len())];
    for (how, which) in tries {
        if let Some(words) = ways[which].iter().find(|w| wide(w) <= room - how.width(acts)) {
            return (words.clone(), how);
        }
    }
    (ways[last].clone(), Acts::None)
}

/// `bar_error`, with the room of the heart after it (`heart`, 0 without one) where that is
/// what lets the buttons say what they do: whether the heart makes way. (The song's ⋯ has
/// it too. A song that can't be played is first one to retry or skip.)
pub(super) fn bar_error_over(e: &str, room: f32, heart: f32, acts: Option<bool>, wide: &dyn Fn(&str) -> f32) -> (String, Acts, bool) {
    let (words, how) = bar_error(e, room, acts, wide);
    if how == Acts::Icons && heart > 0.0 {
        let (more, by_word) = bar_error(e, room + heart, acts, wide);
        // (Never for less said of why.)
        if by_word == Acts::Words && wide(&more) >= wide(&words) {
            return (more, by_word, true);
        }
    }
    (words, how, false)
}

/// All there is to say of an error, on hover: what happened, and what to do.
pub(super) fn bar_error_hint(e: &str) -> String {
    let said = crate::said::said(e, "YouTube");
    let mut out = said.headline.trim_end_matches('.').to_owned();
    if !said.advice.is_empty() {
        out.push_str(&format!(".\n{}", said.advice));
    }
    let limited = [crate::youtube::ONLY_TAKES, crate::youtube::NO_SOUND_COPY].contains(&e) || e.contains("YouTube is limiting noobify");
    if limited {
        let why = YOUTUBE_MEDIA.said().map_or(Why::Bot, |(why, _)| why);
        out.push_str(&format!(concat!(".\n{} Songs already on ", crate::os::this_pc!(), " still play."), why.advice()));
    }
    out
}

/// The buttons beside an error (see `Acts`); the last says whether Report was clicked.
pub(super) fn bar_error_acts(ui: &mut Ui, how: Acts, acts: Option<bool>) -> (FailedAct, bool) {
    if how == Acts::Words {
        let act = acts.map(|retry| {
            ui.add_space(AIR);
            failed_actions(ui, retry)
        });
        ui.add_space(4.0);
        return (act.unwrap_or_default(), report_link(ui));
    }
    let mut act = FailedAct::default();
    let mut report = false;
    if how == Acts::None {
        return (act, report);
    }
    ui.add_space(AIR);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let icon = |ui: &mut Ui, icon: &str, hint: &str| {
            let (rect, resp) = ui.allocate_exact_size(vec2(ICON, 18.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, hint));
            paint_ctl(ui, rect, &resp, icon, 11.5, pal().dim);
            resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(hint).clicked()
        };
        if acts == Some(true) {
            act.retry = icon(ui, "\u{f021}", "Retry: try this song again");
        }
        if acts.is_some() && (how == Acts::Icons || acts == Some(false)) {
            act.skip = icon(ui, "\u{f051}", "Skip: go on to the next song");
        }
        if how == Acts::Icons || acts.is_none() {
            report = icon(ui, "\u{f024}", "Report: tell noobify's developer about this. You see everything before it's sent");
        }
    });
    (act, report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(f: impl Fn(&dyn Fn(&str) -> f32)) {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            f(&|w: &str| ui.painter().layout_no_wrap(w.to_owned(), theme::font(12.0), Color32::WHITE).size().x);
        });
        out.textures_delta.clear();
    }

    /// Whatever went wrong and however narrow the bar, what it says is said whole beside
    /// its buttons: never "No pla…".
    #[test]
    fn an_error_in_the_bar_is_never_cut_short() {
        let limit = crate::limits::words("YouTube", 12);
        let errors = [crate::youtube::NO_SOUND_COPY, crate::youtube::ONLY_TAKES, &limit, "This video is private", "ERROR: [youtube] x: HTTP Error 403: Forbidden", "Neither this upload nor any other of the song, on YouTube or SoundCloud, would give it", crate::net::OFFLINE];
        measured(|wide| {
            // (In the usual font, and in one half as wide again.)
            for (room, times) in (76..700).step_by(4).flat_map(|room| [(room as f32, 1.0), (room as f32 * 1.5, 1.5)]) {
                let wide = |w: &str| wide(w) * times;
                for acts in [Some(true), Some(false), None] {
                    for e in errors {
                        let (words, how) = bar_error(e, room, acts, &wide);
                        assert!(!words.contains('\u{2026}'));
                        assert!(wide(&words) + how.width(acts) <= room, "{room} points: \"{words}\" ({} wide) with {how:?} ({acts:?})", wide(&words));
                    }
                }
            }
        });
    }

    #[test]
    fn a_limit_is_named_in_the_bar_at_its_usual_width() {
        measured(|wide| {
            // (The title's room in a window as it first opens, with Download's button's.)
            let (words, how) = bar_error(crate::youtube::NO_SOUND_COPY, 228.0, Some(true), wide);
            assert_eq!((words.as_str(), how), ("YT limited \u{b7} no SC copy", Acts::Icons));
            let (words, _) = bar_error(crate::youtube::ONLY_TAKES, 260.0, Some(true), wide);
            assert_eq!(words, "YT limited \u{b7} only remixes");
            let (words, how) = bar_error(crate::youtube::ONLY_TAKES, 96.0, Some(true), wide);
            assert_eq!((words.as_str(), how), ("YT limited", Acts::One));
            assert_eq!(bar_error(crate::youtube::NO_SOUND_COPY, 700.0, Some(true), wide), (crate::youtube::NO_SOUND_COPY.to_owned(), Acts::Words));
        });
        let hint = bar_error_hint(crate::youtube::NO_SOUND_COPY);
        assert!(hint.starts_with(crate::youtube::NO_SOUND_COPY) && hint.contains("still play"), "{hint}");
    }

    /// In a window as it first opens the buttons say what they do in words: the heart
    /// makes way for them, there alone, and all of it stays within the two's room.
    #[test]
    fn the_buttons_beside_an_error_are_named_where_the_heart_can_make_way() {
        measured(|wide| {
            let words = "YT limited \u{b7} no SC copy";
            let room = wide(words) + Acts::Words.width(Some(true)) - 20.0;
            assert_eq!(bar_error_over(crate::youtube::NO_SOUND_COPY, room, 0.0, Some(true), wide), (words.to_owned(), Acts::Icons, false));
            assert_eq!(bar_error_over(crate::youtube::NO_SOUND_COPY, room, 32.0, Some(true), wide), (words.to_owned(), Acts::Words, true));
            for room in (76..700).map(|room| room as f32) {
                for e in [crate::youtube::NO_SOUND_COPY, crate::youtube::ONLY_TAKES] {
                    let plain = bar_error(e, room, Some(true), wide);
                    let (words, how, over) = bar_error_over(e, room, 32.0, Some(true), wide);
                    assert!(wide(&words) + how.width(Some(true)) <= room + if over { 32.0 } else { 0.0 }, "{room}: {words} {how:?}");
                    assert!(if over { how == Acts::Words && plain.1 == Acts::Icons && wide(&words) >= wide(&plain.0) } else { (words, how) == plain }, "{room}");
                }
            }
        });
    }

    /// One time counted down at once: the wait's, or the button's.
    #[test]
    fn the_card_counts_one_thing_down() {
        assert_eq!(waits(false, 0, 272), ("Retry now".into(), "Checks again by itself in 4:32".into()));
        assert_eq!(waits(false, 30, 272).0, "Retry in 30s");
        assert!(!waits(false, 30, 272).1.contains(char::is_numeric));
        assert_eq!(waits(true, 60, 272).0, "Checking\u{2026}");
    }

    /// The card draws in every state it has, within the width it is given.
    #[test]
    fn the_card_stays_within_its_page() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::hold(&YOUTUBE_MEDIA);
        for width in [280.0, 480.0, 900.0] {
            let ctx = egui::Context::default();
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 600.0))), ..Default::default() }, |ui| {
                    let room = ui.max_rect();
                    assert_eq!(limit_card(ui, &YOUTUBE_MEDIA), CardAct::default());
                    assert!(ui.min_rect().right() <= room.right() + 1.0, "{width}: {:?}", ui.min_rect());
                });
                out.textures_delta.clear();
            }
        }
        crate::limits::tests::open(&YOUTUBE_MEDIA);
    }

    #[test]
    fn a_takes_name_is_cut_only_when_it_has_to_be() {
        let wide = |w: &str| w.chars().count() as f32;
        assert_eq!(fit_words("Play closest take (A \u{2014} b)", 40.0, &wide), "Play closest take (A \u{2014} b)");
        let cut = fit_words("Play closest take (A very long name of it \u{2014} somebody)", 40.0, &wide);
        assert!(cut.starts_with("Play closest take (A very") && cut.ends_with("\u{2026})") && wide(&cut) <= 40.0, "{cut}");
    }
}
