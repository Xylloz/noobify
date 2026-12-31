//! The wheel that turns while something loads. egui's own asks for the next frame as
//! soon as one is drawn, so a single wheel kept the whole window redrawing as fast as
//! the screen goes (144 or 240 times a second) for as long as it was up. This one is
//! drawn the same and asks for its next frame `STEP` later. Every wheel in noobify is
//! this one (`raw-spinner` in scripts/check-invariants.mjs).

use eframe::egui::{Color32, Pos2, Rect, Response, Role, Sense, Shape, Stroke, Ui, Widget, WidgetInfo, vec2};
use std::time::Duration;

/// How long after a frame a wheel asks for the next: 30 a second, whatever the screen's.
pub const STEP: Duration = Duration::from_nanos(1_000_000_000 / 30);

#[must_use = "put it in a ui with `ui.add(..)`, or paint it with `paint_at`"]
#[derive(Default)]
pub struct Spinner {
    size: Option<f32>,
    color: Option<Color32>,
}

impl Spinner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    pub fn color(mut self, color: Color32) -> Self {
        self.color = Some(color);
        self
    }

    pub fn paint_at(&self, ui: &Ui, rect: Rect) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        ui.ctx().request_repaint_after(STEP);
        let color = self.color.unwrap_or_else(|| ui.visuals().strong_text_color());
        let radius = rect.height().min(rect.width()) * 0.5 - 2.0;
        let points = (radius.round() as u32).clamp(8, 128);
        let time = ui.input(|i| i.time);
        let start = time * std::f64::consts::TAU;
        let sweep = 240f64.to_radians() * time.sin();
        let line: Vec<Pos2> = (0..points)
            .map(|i| {
                let (sin, cos) = (start + sweep * f64::from(i) / f64::from(points)).sin_cos();
                rect.center() + radius * vec2(cos as f32, sin as f32)
            })
            .collect();
        ui.painter().add(Shape::line(line, Stroke::new(3.0, color)));
    }
}

impl Widget for Spinner {
    fn ui(self, ui: &mut Ui) -> Response {
        let size = self.size.unwrap_or_else(|| ui.style().spacing.interact_size.y);
        let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
        response.widget_info(|| WidgetInfo::new(Role::ProgressIndicator));
        self.paint_at(ui, rect);
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    /// How soon a window with only `add` in it asks to be drawn again, once settled.
    fn asks_after(add: impl Fn(&mut Ui)) -> Duration {
        let ctx = egui::Context::default();
        let mut wait = Duration::ZERO;
        for n in 0..6 {
            let input = egui::RawInput { time: Some(f64::from(n) / 30.0), ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| add(ui));
            out.textures_delta.clear();
            wait = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        }
        wait
    }

    /// A wheel turning redraws the window between 30 and 60 times a second, not as
    /// often as the screen can: and with none, nothing is redrawn at all.
    #[test]
    fn a_turning_wheel_redraws_at_thirty_to_sixty_a_second_and_no_faster() {
        let paced = Duration::from_millis(16)..=Duration::from_millis(34);
        for wait in [asks_after(|ui| drop(ui.add(Spinner::new()))), asks_after(|ui| drop(ui.add(Spinner::new().size(12.0)))), asks_after(|ui| Spinner::new().paint_at(ui, Rect::from_min_size(ui.min_rect().min, vec2(20.0, 20.0))))] {
            assert!(paced.contains(&wait), "{wait:?}");
        }
        assert!(asks_after(|ui| drop(ui.label("still"))) > Duration::from_secs(1));
        // Out of view it asks for nothing.
        assert!(asks_after(|ui| Spinner::new().paint_at(ui, Rect::from_min_size(egui::pos2(-900.0, -900.0), vec2(20.0, 20.0)))) > Duration::from_secs(1));
    }
}
