//! The logo's shape. It has no dependencies because build.rs compiles this file too,
//! to draw the icon that is embedded in noobify.exe.

/// The logo's colours before the wallpaper has been read; also those of the embedded icon.
pub const ACCENT: [u8; 3] = [155, 125, 255];
pub const ACCENT2: [u8; 3] = [120, 200, 255];
pub const INK: [u8; 3] = [14, 14, 18];

/// The logo, drawn `size` pixels square as RGBA: a rounded badge shaded from `from`
/// to `to`, with a bold lower-case "n" cut out of it in `ink`.
pub fn draw(from: [u8; 3], to: [u8; 3], ink: [u8; 3], size: usize) -> Vec<u8> {
    const SUB: usize = 4; // samples per pixel edge, for smooth curves
    const RADIUS: f32 = 0.27;
    let inside_badge = |x: f32, y: f32| {
        let (dx, dy) = ((x - 0.5).abs() - (0.5 - RADIUS), (y - 0.5).abs() - (0.5 - RADIUS));
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) <= RADIUS
    };
    // The "n": an arch over two round-footed stems, the left one rising to the top.
    let stem = |x: f32, y: f32, cx: f32, top: f32| (x - cx).hypot(y - y.clamp(top, 0.70)) <= 0.065;
    let on_letter = |x: f32, y: f32| {
        let d = (x - 0.5).hypot(y - 0.5);
        (y <= 0.5 && (0.115..=0.245).contains(&d)) || stem(x, y, 0.32, 0.325) || stem(x, y, 0.68, 0.5)
    };
    let mut rgba = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let (mut sum, mut hits) = ([0.0f32; 3], 0u32);
            for s in 0..SUB * SUB {
                let x = (px as f32 + ((s % SUB) as f32 + 0.5) / SUB as f32) / size as f32;
                let y = (py as f32 + ((s / SUB) as f32 + 0.5) / SUB as f32) / size as f32;
                if !inside_badge(x, y) {
                    continue;
                }
                // Shade runs corner to corner, with a soft light across the top.
                let (k, lift) = (((x + y) / 2.0 - 0.15) / 0.7, (0.5 - y).max(0.0) * 0.28);
                for c in 0..3 {
                    let badge = from[c] as f32 + (to[c] as f32 - from[c] as f32) * k.clamp(0.0, 1.0);
                    sum[c] += if on_letter(x, y) { ink[c] as f32 } else { badge + (255.0 - badge) * lift };
                }
                hits += 1;
            }
            let n = hits.max(1) as f32;
            rgba.extend([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8, (hits * 255 / (SUB * SUB) as u32) as u8]);
        }
    }
    rgba
}
