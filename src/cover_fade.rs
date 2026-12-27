//! The playing song's cover behind Now Playing, each one giving way to the next: the
//! pictures are shown by shares that glide (see `flow::Glide`), so songs skipped through
//! quickly melt into each other rather than cut.

use crate::flow::Glide;
use eframe::egui::{Color32, Rect, TextureHandle, TextureId, Ui, pos2, vec2};

/// How long one takes to give way (seconds).
const SECS: f32 = 0.9;
/// At most this many at once: skipped through faster than they fade, the faintest goes.
const MOST: usize = 4;

#[derive(Default)]
pub struct CoverFade {
    /// The pictures still seen, the newest last.
    layers: Vec<(TextureHandle, Glide)>,
    /// Whether the newest is to be shown (else none is).
    on: bool,
    at: Option<f64>,
}

impl CoverFade {
    /// `picture` from now on, or none.
    pub fn show(&mut self, picture: Option<TextureHandle>) {
        self.on = picture.is_some();
        let Some(picture) = picture else { return };
        if self.layers.len() == MOST {
            let shares: Vec<f32> = self.layers.iter().map(|l| l.1.at).collect();
            drop(self.layers.remove(faintest(&shares)));
        }
        self.layers.push((picture, Glide::default()));
    }

    /// Draws what is seen now over `area`, `strength` strong.
    pub fn paint(&mut self, ui: &Ui, area: Rect, strength: f32) {
        let now = crate::flow::time(ui.ctx());
        let dt = self.at.map_or(0.0, |at| (now - at) as f32);
        self.at = Some(now);
        let newest = self.layers.len().wrapping_sub(1);
        for (i, (_, share)) in self.layers.iter_mut().enumerate() {
            share.step((self.on && i == newest) as u8 as f32, dt, crate::theme::secs(SECS));
        }
        let mut i = 0;
        let on = self.on;
        self.layers.retain(|(_, share)| {
            i += 1;
            share.at > 0.003 || (on && i - 1 == newest)
        });
        if self.layers.len() != on as usize || self.layers.iter().any(|l| l.1.at < 0.999) {
            ui.ctx().request_repaint();
        }
        // Fill the window without squashing the square cover: use its middle band.
        let part = (area.height() / area.width()).min(1.0);
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(1.0, part));
        let shares: Vec<f32> = self.layers.iter().map(|l| l.1.at).collect();
        for ((tex, _), alpha) in self.layers.iter().zip(alphas(&shares, strength)) {
            let tex: TextureId = tex.id();
            ui.painter().image(tex, area, uv, Color32::WHITE.gamma_multiply(alpha));
        }
    }
}

fn faintest(shares: &[f32]) -> usize {
    (0..shares.len()).min_by(|a, b| shares[*a].total_cmp(&shares[*b])).unwrap_or(0)
}

/// How solid each picture is drawn, one over the other, for each to come out at its own
/// share of `strength`: those over it take some of it away, and it is drawn that much
/// more solid.
fn alphas(shares: &[f32], strength: f32) -> Vec<f32> {
    let mut over = 0.0f32;
    let mut out: Vec<f32> = shares
        .iter()
        .rev()
        .map(|share| {
            let mine = strength * share.clamp(0.0, 1.0);
            let alpha = (mine / (1.0 - over).max(1e-3)).clamp(0.0, 1.0);
            over += mine;
            alpha
        })
        .collect();
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    /// However many covers are on their way out, what is seen of each is its share, and
    /// together they are no more than the cover's strength: nothing flashes up.
    #[test]
    fn each_cover_comes_out_at_its_share() {
        let (shares, strength) = ([0.2, 0.5, 0.3], 0.42);
        let solid = alphas(&shares, strength);
        for (i, share) in shares.iter().enumerate() {
            let left: f32 = solid[i + 1..].iter().map(|a| 1.0 - a).product();
            assert!((solid[i] * left - share * strength).abs() < 1e-5, "{i}");
        }
    }

    #[test]
    fn a_fifth_cover_takes_the_faintest_ones_place() {
        assert_eq!(faintest(&[0.4, 0.1, 0.3, 0.2]), 1);
    }

    /// Songs skipped through quickly: the pictures melt into each other, and the last one
    /// is all there in the end.
    #[test]
    fn covers_skipped_through_never_jump() {
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(160.0, 90.0));
        let mut fade = CoverFade::default();
        let mut before: Vec<(TextureId, f32)> = Vec::new();
        let mut most = 0.0f32;
        for n in 0..300 {
            if n % 12 == 0 && n < 120 {
                fade.show(Some(ctx.load_texture("cover", egui::ColorImage::filled([1, 1], Color32::GRAY), Default::default())));
            }
            let input = egui::RawInput { time: Some(10.0 + n as f64 / 60.0), screen_rect: Some(area), ..Default::default() };
            ctx.run_ui(input, |ui| fade.paint(ui, area, 1.0)).textures_delta.clear();
            let seen: Vec<(TextureId, f32)> = fade.layers.iter().map(|(t, g)| (t.id(), g.at)).collect();
            let share = |all: &[(TextureId, f32)], id| all.iter().find(|l| l.0 == id).map_or(0.0, |l| l.1);
            for (id, _) in seen.iter().chain(&before) {
                most = most.max((share(&seen, *id) - share(&before, *id)).abs());
            }
            before = seen;
        }
        assert!(most < 0.08, "a cover jumps by {most:.2}");
        assert_eq!(before.len(), 1);
        // And so does one that comes in after the window has rested, as with a song paused.
        fade.show(Some(ctx.load_texture("cover", egui::ColorImage::filled([1, 1], Color32::GRAY), Default::default())));
        let input = egui::RawInput { time: Some(40.0), screen_rect: Some(area), ..Default::default() };
        ctx.run_ui(input, |ui| fade.paint(ui, area, 1.0)).textures_delta.clear();
        assert!(fade.layers[1].1.at < 0.08, "a cover is there at once after a rest");
        assert!(before[0].1 > 0.99, "the last one is all there");
    }
}
