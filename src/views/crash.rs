//! A crash of noobify's, told of at the next start: a strip under the top bar that asks
//! once, and the report it opens, shown whole before it is sent (see `crate::crash`).

use super::*;
use crate::crash;
use crate::feedback::Draft;

/// What the strip asks.
const ASKS: &str = "Noobify closed unexpectedly last time \u{2014} send an anonymous crash report to help fix it?";
const SEND: &str = "Send report\u{2026}";
/// Narrower than this, the strip's buttons go under its words.
const BESIDE: f32 = 760.0;

impl App {
    /// Which kind of page is open, for a crash to say (never what is on it).
    pub(super) fn crash_view(&self) -> crash::View {
        use crash::View;
        if self.api.is_none() && !self.demo {
            return View::Welcome;
        }
        match &self.nav {
            None => View::Starting,
            Some(Nav::Home) => View::Home,
            Some(Nav::Liked) => View::Liked,
            Some(Nav::Playlist(_)) => View::Playlist,
            Some(Nav::Album(_)) => View::Album,
            Some(Nav::Artist(_)) => View::Artist,
            Some(Nav::Search(_)) => View::Search,
            Some(Nav::Radio(_)) => View::Radio,
            Some(Nav::NowPlaying) => View::NowPlaying,
            Some(Nav::YouTube(_)) => View::YouTube,
            Some(Nav::Shelf(_)) => View::Shelf,
            Some(Nav::Settings) => View::Settings,
            Some(Nav::Stats) => View::Stats,
        }
    }

    /// The strip, while there is a crash to tell of: `at` the window's edge it is given
    /// (under the top bar; at the foot of the first screen), what is there moved for it
    /// and nothing held up.
    pub(super) fn crash_banner(&mut self, ui: &mut Ui, at: egui::Panel) {
        if self.video_full {
            return;
        }
        let Some(found) = crash::waiting() else { return };
        let p = pal();
        let beside = ui.available_width() >= BESIDE;
        let (mut open, mut dismiss) = (false, false);
        let shown = at.resizable(false).show_separator_line(false).frame(tile(Part::Center).stroke(Stroke::new(1.0, p.accent)).inner_margin(egui::Margin::symmetric(14, 10))).show(ui, |ui| theme::trusted(ui, |ui| {
            let mut buttons = |ui: &mut Ui| {
                // (Right to left beside the words, left to right under them.)
                let asks: [(&str, bool, &str, &mut bool); 2] = [("Dismiss", false, "Don't send it, and don't ask about it again", &mut dismiss), (SEND, true, "See the whole report first, then send it or not", &mut open)];
                let mut asks = Vec::from(asks);
                if !beside {
                    asks.reverse();
                }
                for (words, on, hint, pressed) in asks {
                    *pressed = pill(ui, words, on, hint);
                }
            };
            let words = |ui: &mut Ui| {
                ui.label(RichText::new("\u{f071}").size(14.0).color(p.accent));
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(ASKS).size(13.0).color(p.text)).wrap());
            };
            ui.spacing_mut().item_spacing.x = 8.0;
            if beside {
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), Layout::right_to_left(Align::Center), |ui| {
                    buttons(ui);
                    ui.with_layout(Layout::left_to_right(Align::Center), words);
                });
            } else {
                ui.horizontal_top(words);
                ui.add_space(6.0);
                ui.horizontal(|ui| buttons(ui));
            }
        }));
        bevel(ui, shown.response.rect);
        if open {
            self.crash_report = Some(Draft::about_crash(found.details));
        } else if dismiss {
            crash::clear();
        }
    }

    /// The report the strip opens: what happened, room to say what one was doing, and all
    /// that is sent. Closed, it can be opened again from the strip; sent or dismissed, it
    /// is gone from this computer.
    pub(super) fn crash_report_ui(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.crash_report else { return };
        d.poll();
        let p = pal();
        let room = ctx.content_rect().size();
        let width = modal_width(room.x, 40.0, 300.0, 480.0);
        let offline = crate::net::working_offline();
        let (sent, locked, ready) = (d.sent(), d.locked(), d.body().is_ok());
        let (mut send, mut dismiss, mut close) = (false, false, false);
        let shown = trusted_modal(ctx, "crash-report", |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Send crash report").size(17.0).strong().family(theme::bold()).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = ctl(ui, "\u{f00d}", 12.0, p.dim, if d.sending() { "Sending\u{2026}" } else { "Close\tEsc" }).clicked();
                });
            });
            ui.add_space(2.0);
            ui.add(Label::new(RichText::new("Goes straight to noobify's developer. Only what you see here is sent, and only when you click Send.").size(12.0).color(p.dim)).wrap());
            if sent {
                ui.add_space(14.0);
                ui.label(RichText::new("Sent \u{2014} thank you!").size(13.0).color(p.accent));
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| close |= pill(ui, "Close", true, "Close\tEsc"));
                return;
            }
            egui::ScrollArea::vertical().auto_shrink([false, true]).max_height((room.y - 230.0).max(160.0)).show(ui, |ui| {
                ui.add_space(12.0);
                ui.label(RichText::new("What were you doing? (optional)").size(12.5).color(p.text));
                ui.add_space(4.0);
                let note = ui.scope(|ui| {
                    let v = ui.visuals_mut();
                    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
                        w.corner_radius = egui::CornerRadius::same(10);
                    }
                    v.widgets.inactive.bg_stroke = Stroke::new(1.0, theme::control_edge());
                    v.selection.stroke = Stroke::new(1.0, p.accent);
                    ui.add(egui::TextEdit::singleline(&mut d.message).hint_text("Scrolling down an artist's page").desired_width(f32::INFINITY).char_limit(crash::NOTE_MAX).margin(egui::Margin::symmetric(10, 8)).interactive(!locked))
                });
                if note.inner.changed() {
                    d.edited();
                }
                if d.just_opened {
                    d.just_opened = !note.inner.has_focus();
                    note.inner.request_focus();
                }
                ui.add_space(12.0);
                ui.label(RichText::new("Everything that is sent").size(12.5).color(p.text));
                ui.add_space(4.0);
                egui::Frame::new().fill(p.base).stroke(Stroke::new(1.0, p.border)).corner_radius(8.0).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    let all = crash::shown(&d.message, &d.details().unwrap_or_default());
                    let mut all = all.as_str();
                    ui.add(egui::TextEdit::multiline(&mut all).font(theme::mono(11.5)).text_color(p.dim).desired_rows(1).desired_width(f32::INFINITY).frame(egui::Frame::NONE).margin(egui::Margin::ZERO));
                });
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new("No songs, searches, playlists, files or accounts: anything quoted, every path and every link was taken out as it was written down.").size(11.5).color(p.dim)).wrap());
            });
            let said = match &d.outcome {
                Some(Err(e)) => Some((e.words(), theme::danger())),
                _ if offline => Some((crate::feedback::Failure::Offline.words(), p.dim)),
                _ => None,
            };
            if let Some((words, color)) = said {
                ui.add_space(10.0);
                ui.add(Label::new(RichText::new(words).size(12.5).color(color)).wrap());
            }
            ui.add_space(14.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let free = !d.sending();
                let why_not = if free { "Turn off Work offline to send" } else { "Sending\u{2026}" };
                send = pill_enabled(ui, if free { "Send" } else { "Sending\u{2026}" }, true, ready && free && !offline, "Send it to noobify's developer", why_not).clicked() && ready && free && !offline;
                dismiss = pill_enabled(ui, "Dismiss", false, free, "Don't send it, and don't ask about it again", "Sending\u{2026}").clicked() && free;
            });
        });
        close |= shown.should_close();
        if send {
            let wake = ctx.clone();
            d.send(move || wake.request_repaint());
        }
        if d.sending() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        if dismiss {
            crash::clear();
        }
        if dismiss || close && d.can_cancel() {
            self.crash_report = None;
        }
    }
}
