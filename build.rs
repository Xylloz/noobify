//! Embeds the logo in noobify.exe as its icon, so Explorer and a taskbar pin show it
//! while noobify is closed. The running window still recolours its own icon.

#[cfg(windows)]
#[path = "src/logo.rs"]
mod logo;

/// The sizes Windows picks from, small to large.
#[cfg(windows)]
const SIZES: [usize; 6] = [16, 24, 32, 48, 64, 256];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/logo.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    // noobify's version as people see it: a hotfix is a fourth number (0.3.6.1), which
    // Cargo can't hold, so Cargo.toml writes it as build metadata (0.3.6+1).
    let version = std::env::var("CARGO_PKG_VERSION").unwrap().replace('+', ".");
    println!("cargo:rustc-env=NOOBIFY_VERSION={version}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    #[cfg(windows)]
    resource(&version);
}

/// The icon and version details of noobify.exe. (On a Windows machine only: the
/// resource compiler is Windows' own.)
#[cfg(windows)]
fn resource(version: &str) {
    use std::path::PathBuf;
    // Windows' own version number, with the hotfix as its fourth part.
    // (An experimental version, 0.5.0-beta.1, is its version's numbers: 0.5.0.0.)
    let n: Vec<u64> = version.split('-').next().unwrap().split('.').map(|p| p.parse().unwrap_or(0)).chain(std::iter::repeat(0)).take(4).collect();
    let packed = n[0] << 48 | n[1] << 32 | n[2] << 16 | n[3];
    let path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("noobify.ico");
    std::fs::write(&path, ico()).unwrap();
    // The version, product and file description come from Cargo.toml by themselves;
    // these two complete what Explorer shows under Properties, Details.
    winresource::WindowsResource::new()
        .set_icon(path.to_str().unwrap())
        .set_version_info(winresource::VersionInfo::FILEVERSION, packed)
        .set_version_info(winresource::VersionInfo::PRODUCTVERSION, packed)
        .set("FileVersion", version)
        .set("ProductVersion", version)
        .set("CompanyName", "xylloz")
        .set("LegalCopyright", "Copyright (c) 2026 xylloz")
        .compile()
        .unwrap();
}

/// An .ico file holding the logo at each of `SIZES`, as 32-bit bitmaps.
#[cfg(windows)]
fn ico() -> Vec<u8> {
    let images: Vec<Vec<u8>> = SIZES.iter().map(|&size| bitmap(size)).collect();
    let mut file = Vec::new();
    file.extend([0u16, 1, SIZES.len() as u16].iter().flat_map(|v| v.to_le_bytes()));
    let mut offset = 6 + 16 * SIZES.len();
    for (&size, image) in SIZES.iter().zip(&images) {
        let edge = size as u8; // 256 is written as 0
        file.extend([edge, edge, 0, 0]);
        file.extend([1u16, 32].iter().flat_map(|v| v.to_le_bytes())); // planes, bits per pixel
        file.extend((image.len() as u32).to_le_bytes());
        file.extend((offset as u32).to_le_bytes());
        offset += image.len();
    }
    file.extend(images.concat());
    file
}

/// One icon image: a bitmap header, the pixels as BGRA from the bottom row up, then
/// the one-bit mask that 32-bit icons carry but leave empty.
#[cfg(windows)]
fn bitmap(size: usize) -> Vec<u8> {
    let rgba = logo::draw(logo::ACCENT, logo::ACCENT2, logo::INK, size);
    let mut image = Vec::new();
    image.extend(40u32.to_le_bytes());
    image.extend((size as i32).to_le_bytes());
    image.extend((size as i32 * 2).to_le_bytes()); // pixels and mask together
    image.extend([1u16, 32].iter().flat_map(|v| v.to_le_bytes()));
    image.extend([0u8; 24]); // uncompressed; the remaining fields are unused
    for row in rgba.chunks(size * 4).rev() {
        image.extend(row.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]));
    }
    image.resize(image.len() + size.div_ceil(32) * 4 * size, 0);
    image
}
