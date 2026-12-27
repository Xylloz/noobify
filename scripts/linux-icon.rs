//! Draws noobify's logo for scripts/package-linux.sh, as the icon a Linux desktop shows
//! for it: one PNG, 256 pixels square, written to the file given. Compiled by that
//! script with rustc alone: like build.rs (which draws noobify.exe's icon) and
//! scripts/macos-icon.rs, it uses nothing but src/logo.rs.
//!   rustc -O scripts/linux-icon.rs -o icon-gen && ./icon-gen <file.png>

#[path = "../src/logo.rs"]
mod logo;

/// What a desktop's menu and its window list ask for at most; smaller ones are scaled
/// from it.
const SIZE: usize = 256;

fn main() {
    let Some(file) = std::env::args_os().nth(1).map(std::path::PathBuf::from) else {
        eprintln!("usage: linux-icon <file.png>");
        std::process::exit(2);
    };
    if let Err(e) = std::fs::write(&file, png(SIZE)) {
        eprintln!("couldn't write {}: {e}", file.display());
        std::process::exit(1);
    }
}

/// The logo `size` pixels square as a PNG: RGBA, eight bits a sample, its rows kept as
/// they are (no filter) and stored uncompressed, which needs no compressor here and
/// costs a quarter of a megabyte once.
fn png(size: usize) -> Vec<u8> {
    let rgba = logo::draw(logo::ACCENT, logo::ACCENT2, logo::INK, size);
    // Each row: the filter it was written with (0: none), then its pixels.
    let mut rows = Vec::with_capacity(rgba.len() + size);
    for row in rgba.chunks(size * 4) {
        rows.push(0);
        rows.extend(row);
    }
    // A zlib stream of stored blocks: at most 65535 bytes each, its length written
    // twice (the second time inverted), then the checksum of what was stored.
    let mut data = vec![0x78, 0x01];
    let blocks = rows.chunks(65535).count();
    for (i, block) in rows.chunks(65535).enumerate() {
        data.push(u8::from(i + 1 == blocks));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    data.extend(adler32(&rows).to_be_bytes());

    let mut header = Vec::with_capacity(13);
    header.extend((size as u32).to_be_bytes());
    header.extend((size as u32).to_be_bytes());
    // Eight bits, colour type 6 (RGBA), then deflate, the usual filters, not interlaced.
    header.extend([8, 6, 0, 0, 0]);

    let mut file = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, body) in [(b"IHDR", header.as_slice()), (b"IDAT", data.as_slice()), (b"IEND", [].as_slice())] {
        file.extend((body.len() as u32).to_be_bytes());
        let from = file.len();
        file.extend(kind);
        file.extend(body);
        let sum = crc32(&file[from..]);
        file.extend(sum.to_be_bytes());
    }
    file
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    b << 16 | a
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
