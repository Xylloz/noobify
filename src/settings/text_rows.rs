//! The theme's JSON, to type in (see `theme_text`): shown as it is typed, what is wrong with
//! it said under it, and each step undone one by one.

use super::*;
use crate::layers::{self, Before};
use crate::theme_text;
use serde_json::{Map, Value};

/// The most steps that can be undone.
const STEPS: usize = 40;

#[derive(Default)]
pub(super) struct Text {
    pub open: bool,
    /// Asked for just now: brought into view, and typed in.
    aim: bool,
    typed: String,
    /// What the text as last read said, and what the settings came to then.
    from: Map<String, Value>,
    settled: Map<String, Value>,
    wrong: Option<theme_text::Wrong>,
    notes: Vec<String>,
    /// The look before each step, and whether Party Mode was on.
    steps: Vec<(Before, bool)>,
}

impl Text {
    pub fn open(&mut self) {
        *self = Self { open: true, aim: true, ..Self::default() };
    }

    fn write(&mut self, doc: Map<String, Value>) {
        self.typed = theme_text::text(&doc);
        (self.from, self.settled) = (doc.clone(), doc);
        (self.wrong, self.notes) = Default::default();
    }

    /// Changed elsewhere since: written again, but over something that doesn't read yet, which
    /// is the listener's to finish. (Once it does, only what they changed in it changes.)
    fn follow(&mut self, now: Map<String, Value>) {
        if now != self.settled {
            if self.wrong.is_none() {
                self.write(now);
            } else {
                self.settled = now;
            }
        }
    }
}

impl App {
    /// The look as it is, as text.
    fn theme_doc(&self) -> Map<String, Value> {
        let cfg = config::load();
        // (Read off the picture it can take a moment: never the last theme's.)
        let own = if cfg.picture_colors { theme::own() } else { theme::shown_in(cfg.theme, cfg.backdrop, &theme::ThemeOverrides::default().over_kept(cfg.theme_colors.kept)) };
        theme_text::doc(&cfg, own)
    }

    pub(super) fn text_row(&mut self, ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
        let e = entry(Row::ThemeText);
        let open = self.settings.text.open;
        let mut flip = false;
        row(ui, e.title, e.about, |ui| flip = chip(ui, if open { "Close" } else { "Open" }, false));
        if flip {
            if open { self.settings.text = Text::default() } else { self.settings.text.open() }
            return;
        }
        if !open {
            return;
        }
        let doc = self.theme_doc();
        let text = &mut self.settings.text;
        if text.settled.is_empty() { text.write(doc) } else { text.follow(doc) }
        // (`--theme-json <text>`: as if it was typed, for a look at what is said of it.)
        #[cfg(feature = "dev")]
        {
            static TYPED: std::sync::Once = std::sync::Once::new();
            TYPED.call_once(|| {
                if let Some(typed) = crate::args::all().skip_while(|a| a != "--theme-json").nth(1) {
                    self.settings.text.typed = typed;
                    self.text_typed(ctx, cfg);
                }
            });
        }
        let text = &mut self.settings.text;
        let p = theme::pal();
        let (mut undo, mut reset, mut paste) = (false, false, false);
        let wrong = text.wrong.clone();
        let edge = if wrong.is_some() { theme::mark(theme::COST_HIGH) } else { theme::control_edge() };
        let frame = egui::Frame::new().fill(p.field()).stroke(egui::Stroke::new(1.0, edge)).corner_radius(control_radius()).inner_margin(10);
        let shown = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("theme json").max_height(300.0).min_scrolled_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                let mut lines = |ui: &Ui, text: &dyn egui::TextBuffer, width: f32| ui.painter().layout_job(colored(text.as_str(), width, wrong.as_ref().map(|w| w.line)));
                ui.add(egui::TextEdit::multiline(&mut text.typed).id(egui::Id::unique("theme json")).code_editor().frame(egui::Frame::NONE).char_limit(theme_text::MOST_LONG).desired_width(f32::INFINITY).desired_rows(12).layouter(&mut lines))
            })
        });
        let edit = shown.inner.inner;
        edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Theme JSON"));
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if small_chip_response(ui, "Copy", false).clicked() {
                ui.ctx().copy_text(text.typed.clone());
                self.toast = Some((std::time::Instant::now(), "Theme JSON copied".into()));
            }
            paste = small_chip_response(ui, "Paste", false).on_hover_text("In place of all of it").clicked();
            undo = ui.add_enabled_ui(!text.steps.is_empty() || text.wrong.is_some(), |ui| small_chip_response(ui, "Undo", false).on_hover_text("One step back").clicked()).inner;
            reset = small_chip_response(ui, "Reset overrides", false).on_hover_text("The theme as it comes").clicked();
            ui.add_space(4.0);
            match (&text.wrong, text.notes.as_slice()) {
                (Some(w), _) => drop(ui.add(egui::Label::new(RichText::new(format!("Line {}: {}. Nothing changes until it reads.", w.line, w.why)).size(11.5).color(theme::ink(theme::COST_HIGH))).wrap())),
                (None, []) => drop(ui.label(RichText::new("Shown as you type.").size(11.5).color(p.dim))),
                (None, notes) => drop(ui.add(egui::Label::new(RichText::new(notes.join(" \u{b7} ")).size(11.5).color(theme::ink(theme::COST_MEDIUM))).wrap())),
            }
        });
        ui.add_space(8.0);
        if std::mem::take(&mut text.aim) {
            // (The box, not the text in it, which is as long as it likes.)
            ui.scroll_to_rect(shown.response.rect, Some(Align::Center));
        }
        if paste {
            // (All of it picked, so what comes takes its place.)
            let mut state = egui::TextEdit::load_state(ctx, edit.id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text.typed.chars().count()))));
            state.store(ctx, edit.id);
            edit.request_focus();
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        let typed = edit.changed();
        if undo {
            self.text_undo(ctx);
        } else if reset {
            self.text_step(cfg);
            self.relayer(ctx, layers::reset);
            let doc = self.theme_doc();
            self.settings.text.write(doc);
        } else if typed {
            self.text_typed(ctx, cfg);
        }
    }

    fn text_step(&mut self, cfg: &config::Config) {
        let steps = &mut self.settings.text.steps;
        if steps.len() >= STEPS {
            steps.remove(0);
        }
        steps.push((layers::snapshot(cfg), cfg.party_mode));
    }

    /// Reads what is typed and shows it, if it reads.
    pub(super) fn text_typed(&mut self, ctx: &egui::Context, cfg: &config::Config) {
        let text = &mut self.settings.text;
        let to = match theme_text::read(&text.typed) {
            Ok(to) => to,
            Err(wrong) => return text.wrong = Some(wrong),
        };
        text.wrong = None;
        if to == text.from {
            return;
        }
        let from = std::mem::replace(&mut text.from, to.clone());
        let first = text.steps.is_empty();
        self.text_step(cfg);
        let mut notes = Vec::new();
        self.relayer(ctx, |c| {
            if first {
                layers::remember(c);
            }
            notes = theme_text::put(c, &from, &to);
        });
        let party = config::load().party_mode;
        if party != cfg.party_mode {
            crate::hue::set_party(party);
        }
        let settled = self.theme_doc();
        let text = &mut self.settings.text;
        (text.notes, text.settled) = (notes, settled);
    }

    /// One step back; over text that doesn't read, back to what last did.
    fn text_undo(&mut self, ctx: &egui::Context) {
        if self.settings.text.wrong.is_none()
            && let Some((before, party)) = self.settings.text.steps.pop()
        {
            self.relayer(ctx, |c| {
                layers::restore(c, before);
                c.party_mode = party;
            });
            crate::hue::set_party(party);
        }
        let doc = self.theme_doc();
        self.settings.text.write(doc);
    }
}

/// JSON with its names, words and numbers told apart, and the line that is wrong underlined.
fn colored(text: &str, width: f32, wrong: Option<usize>) -> egui::text::LayoutJob {
    let p = theme::pal();
    let (name, word, rest) = (p.text, theme::ink(p.accent), p.dim);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut at = 1;
    let mut add = |piece: &str, color: egui::Color32, line: usize| {
        let mut format = egui::TextFormat::simple(theme::mono(12.5), color);
        if wrong == Some(line) {
            format.underline = egui::Stroke::new(1.0, theme::mark(theme::COST_HIGH));
        }
        job.append(piece, 0.0, format);
    };
    let mut left = text;
    while !left.is_empty() {
        let first = left.chars().next().unwrap_or_default();
        let (piece, color) = if first == '"' {
            // (To its own end, or the line's while that isn't typed yet.)
            let end = left[1..].find(['"', '\n']).map_or(left.len(), |i| if left.as_bytes()[i + 1] == b'"' { i + 2 } else { i + 1 });
            (&left[..end], if left[end..].trim_start_matches(' ').starts_with(':') { name } else { word })
        } else if first == '\n' {
            (&left[..1], rest)
        } else {
            let end = left.find(['"', '\n']).unwrap_or(left.len());
            (&left[..end], rest)
        };
        add(piece, color, at);
        at += usize::from(first == '\n');
        left = &left[piece.len()..];
    }
    job
}
