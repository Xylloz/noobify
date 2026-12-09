//! Draws noobify's logo for scripts/package-macos.sh, which makes the app's icon of it:
//! one uncompressed TIFF for each size macOS asks for, written into the folder given.
//! Compiled by that script with rustc alone: like build.rs (which draws noobify.exe's
//! icon), it uses nothing but src/logo.rs.
//!   rustc -O scripts/macos-icon.rs -o icon-gen && ./icon-gen <folder>

#[path = "../src/logo.rs"]
mod logo;

/// The sizes an .iconset holds (16 to 512 points, each also at twice the pixels).
const SIZES: [usize; 7] = [16, 32, 64, 128, 256, 512, 1024];

fn main() {
    let Some(dir) = std::env::args_os().nth(1).map(std::path::PathBuf::from) else {
        eprintln!("usage: macos-icon <folder>");
        std::process::exit(2);
    };
    for size in SIZES {
        let file = dir.join(format!("logo-{size}.tiff"));
        if let Err(e) = std::fs::write(&file, tiff(size)) {
            eprintln!("couldn't write {}: {e}", file.display());
            std::process::exit(1);
        }
    }
}

/// The logo `size` pixels square as a TIFF: a header, the pixels as they are drawn
/// (RGBA, top row first, one strip), then the fields that describe them.
fn tiff(size: usize) -> Vec<u8> {
    let rgba = logo::draw(logo::ACCENT, logo::ACCENT2, logo::INK, size);
    let (pixels_at, bits_at) = (8u32, 8 + rgba.len() as u32);
    let fields_at = bits_at + 8;
    let mut file = Vec::with_capacity(rgba.len() + 256);
    file.extend(b"II*\0");
    file.extend(fields_at.to_le_bytes());
    file.extend(&rgba);
    // Eight bits for each of the four samples (too long to sit in its field).
    file.extend([8u16; 4].iter().flat_map(|v| v.to_le_bytes()));
    // Each field: its tag, its type (3: 16 bits, 4: 32 bits), how many, the value.
    let fields: [(u16, u16, u32, u32); 11] = [
        (256, 4, 1, size as u32),       // width
        (257, 4, 1, size as u32),       // height
        (258, 3, 4, bits_at),           // bits per sample
        (259, 3, 1, 1),                 // not compressed
        (262, 3, 1, 2),                 // RGB
        (273, 4, 1, pixels_at),         // where the strip is
        (277, 3, 1, 4),                 // samples per pixel
        (278, 4, 1, size as u32),       // rows in the strip
        (279, 4, 1, rgba.len() as u32), // bytes in the strip
        (284, 3, 1, 1),                 // samples side by side
        (338, 3, 1, 2),                 // the fourth is opacity, not multiplied in
    ];
    file.extend((fields.len() as u16).to_le_bytes());
    for (tag, kind, count, value) in fields {
        file.extend(tag.to_le_bytes());
        file.extend(kind.to_le_bytes());
        file.extend(count.to_le_bytes());
        file.extend(value.to_le_bytes());
    }
    file.extend(0u32.to_le_bytes()); // no further image
    file
}
