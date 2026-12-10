//! A QR code, drawn here: the phone's pairing code is shown as one (Settings >
//! Connections > Phone, see `sync`). No QR crate is in the build, and what is shown
//! is small and of one kind, so this encodes only that: text in the QR alphanumeric
//! set (0-9, A-Z, space and `$%*+-./:`), at error correction level M (about 15% of
//! it may be lost and it still reads), in the smallest of versions 1 to 10 it fits.
//! Everything else follows ISO/IEC 18004 as any reader expects: finder, timing and
//! alignment patterns, Reed-Solomon error correction over GF(256) (x^8+x^4+x^3+x^2+1)
//! with its blocks interleaved, the mask of the eight that scores least, and the
//! format and version bits.

/// The characters alphanumeric mode carries, by their value.
const ALNUM: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

/// Level M's error correction codewords per block, and its number of blocks, for
/// versions 1 to 10 (ISO/IEC 18004 table 9).
const ECC_PER_BLOCK: [usize; 10] = [10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS: [usize; 10] = [1, 1, 1, 2, 2, 4, 4, 4, 5, 5];

/// A QR code's modules: `size` by `size`, true for dark, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Qr {
    pub size: usize,
    dark: Vec<bool>,
}

impl Qr {
    /// Whether the module at column `x`, row `y` is dark.
    pub fn dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    /// `text` as a QR code, or None when it has a character alphanumeric mode can't
    /// carry, or is too long for version 10.
    pub fn encode(text: &str) -> Option<Qr> {
        let values: Vec<u32> = text.bytes().map(|b| ALNUM.iter().position(|&c| c == b).map(|v| v as u32)).collect::<Option<_>>()?;
        let version = (1..=10).find(|&v| header_bits(v) + data_bits(values.len()) <= data_codewords(v) * 8)?;
        let mut bits = Bits::default();
        bits.push(0b0010, 4);
        bits.push(values.len() as u32, if version <= 9 { 9 } else { 11 });
        for pair in values.chunks(2) {
            match pair {
                [a, b] => bits.push(a * 45 + b, 11),
                [a] => bits.push(*a, 6),
                _ => unreachable!(),
            }
        }
        let room = data_codewords(version) * 8;
        bits.push(0, (room - bits.len()).min(4));
        bits.push(0, (8 - bits.len() % 8) % 8);
        let mut data = bits.bytes();
        for pad in [0xEC, 0x11].into_iter().cycle() {
            if data.len() >= data_codewords(version) {
                break;
            }
            data.push(pad);
        }
        let codewords = interleaved(version, &data);
        let mut m = Matrix::new(version);
        m.function_patterns();
        m.place(&codewords);
        let mask = (0..8).min_by_key(|&mask| {
            let mut tried = m.clone();
            tried.mask(mask);
            tried.format(mask);
            tried.penalty()
        })?;
        m.mask(mask);
        m.format(mask);
        Some(Qr { size: m.size, dark: m.dark })
    }
}

fn header_bits(version: usize) -> usize {
    4 + if version <= 9 { 9 } else { 11 }
}

fn data_bits(chars: usize) -> usize {
    chars / 2 * 11 + chars % 2 * 6
}

/// The modules a version has for data and error correction, after its patterns.
fn raw_modules(version: usize) -> usize {
    let mut n = (16 * version + 128) * version + 64;
    if version >= 2 {
        let align = version / 7 + 2;
        n -= (25 * align - 10) * align - 55;
        if version >= 7 {
            n -= 36;
        }
    }
    n
}

fn data_codewords(version: usize) -> usize {
    raw_modules(version) / 8 - ECC_PER_BLOCK[version - 1] * BLOCKS[version - 1]
}

#[derive(Default)]
struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: u32, len: usize) {
        for i in (0..len).rev() {
            self.0.push(value >> i & 1 == 1);
        }
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn bytes(&self) -> Vec<u8> {
        self.0.chunks(8).map(|byte| byte.iter().fold(0u8, |acc, &b| acc << 1 | b as u8)).collect()
    }
}

/// Multiplies in GF(256) under x^8+x^4+x^3+x^2+1.
fn gf_mul(mut a: u8, mut b: u8) -> u8 {
    let mut out = 0u8;
    while b != 0 {
        if b & 1 == 1 {
            out ^= a;
        }
        let carry = a & 0x80 != 0;
        a <<= 1;
        if carry {
            a ^= 0x1D;
        }
        b >>= 1;
    }
    out
}

/// The Reed-Solomon generator polynomial of `degree`, its leading 1 left out,
/// highest power first.
fn divisor(degree: usize) -> Vec<u8> {
    let mut poly = vec![0u8; degree];
    poly[degree - 1] = 1;
    let mut root = 1u8;
    for _ in 0..degree {
        for j in 0..degree {
            poly[j] = gf_mul(poly[j], root);
            if j + 1 < degree {
                poly[j] ^= poly[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    poly
}

/// The error correction codewords of `data`.
fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; divisor.len()];
    for &b in data {
        let factor = b ^ out.remove(0);
        out.push(0);
        for (o, &d) in out.iter_mut().zip(divisor) {
            *o ^= gf_mul(d, factor);
        }
    }
    out
}

/// The data split into the version's blocks, each with its error correction, and
/// all of it interleaved as the symbol holds it.
fn interleaved(version: usize, data: &[u8]) -> Vec<u8> {
    let (blocks, ecc) = (BLOCKS[version - 1], ECC_PER_BLOCK[version - 1]);
    let raw = raw_modules(version) / 8;
    let short = blocks - raw % blocks;
    let short_len = raw / blocks;
    let div = divisor(ecc);
    let mut split: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut at = 0;
    for i in 0..blocks {
        let len = short_len - ecc + usize::from(i >= short);
        let block = data[at..at + len].to_vec();
        at += len;
        let check = remainder(&block, &div);
        split.push((block, check));
    }
    let mut out = Vec::with_capacity(raw);
    for i in 0..=short_len - ecc {
        for (block, _) in &split {
            if let Some(&b) = block.get(i) {
                out.push(b);
            }
        }
    }
    for i in 0..ecc {
        for (_, check) in &split {
            out.push(check[i]);
        }
    }
    out
}

#[derive(Clone)]
struct Matrix {
    version: usize,
    size: usize,
    dark: Vec<bool>,
    function: Vec<bool>,
}

impl Matrix {
    fn new(version: usize) -> Self {
        let size = version * 4 + 17;
        Self { version, size, dark: vec![false; size * size], function: vec![false; size * size] }
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        self.dark[y * self.size + x] = dark;
        self.function[y * self.size + x] = true;
    }

    fn function_patterns(&mut self) {
        let size = self.size;
        for i in 0..size {
            self.set(6, i, i % 2 == 0);
            self.set(i, 6, i % 2 == 0);
        }
        for (cx, cy) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            for dy in -4i32..=4 {
                for dx in -4i32..=4 {
                    let (x, y) = (cx as i32 + dx, cy as i32 + dy);
                    if (0..size as i32).contains(&x) && (0..size as i32).contains(&y) {
                        let dist = dx.abs().max(dy.abs());
                        self.set(x as usize, y as usize, dist != 2 && dist != 4);
                    }
                }
            }
        }
        let at = alignment_positions(self.version);
        let last = at.len().saturating_sub(1);
        for (i, &ax) in at.iter().enumerate() {
            for (j, &ay) in at.iter().enumerate() {
                if (i, j) == (0, 0) || (i, j) == (0, last) || (i, j) == (last, 0) {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        self.set((ax as i32 + dx) as usize, (ay as i32 + dy) as usize, dx.abs().max(dy.abs()) != 1);
                    }
                }
            }
        }
        // (Reserved now, written once the mask is chosen.)
        self.format(0);
        if self.version >= 7 {
            let mut rem = self.version as u32;
            for _ in 0..12 {
                rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
            }
            let bits = (self.version as u32) << 12 | rem;
            for i in 0..18 {
                let dark = bits >> i & 1 == 1;
                let (a, b) = (size - 11 + i % 3, i / 3);
                self.set(a, b, dark);
                self.set(b, a, dark);
            }
        }
    }

    /// The format bits for level M and `mask`, both copies, and the dark module.
    fn format(&mut self, mask: u32) {
        let bits = format_bits(mask);
        let bit = |i: usize| bits >> i & 1 == 1;
        let size = self.size;
        for i in 0..=5 {
            self.set(8, i, bit(i));
        }
        self.set(8, 7, bit(6));
        self.set(8, 8, bit(7));
        self.set(7, 8, bit(8));
        for i in 9..15 {
            self.set(14 - i, 8, bit(i));
        }
        for i in 0..8 {
            self.set(size - 1 - i, 8, bit(i));
        }
        for i in 8..15 {
            self.set(8, size - 15 + i, bit(i));
        }
        self.set(8, size - 8, true);
    }

    /// The codewords, two columns at a time from the right, up then down.
    fn place(&mut self, codewords: &[u8]) {
        let size = self.size;
        let mut i = 0;
        let mut right = size as i32 - 1;
        while right >= 1 {
            if right == 6 {
                right = 5;
            }
            for vert in 0..size {
                for j in 0..2 {
                    let x = right as usize - j;
                    let upward = (right + 1) & 2 == 0;
                    let y = if upward { size - 1 - vert } else { vert };
                    if !self.function[y * size + x] && i < codewords.len() * 8 {
                        self.dark[y * size + x] = codewords[i >> 3] >> (7 - (i & 7)) & 1 == 1;
                        i += 1;
                    }
                }
            }
            right -= 2;
        }
    }

    fn mask(&mut self, mask: u32) {
        for y in 0..self.size {
            for x in 0..self.size {
                let flip = match mask {
                    0 => (x + y) % 2 == 0,
                    1 => y % 2 == 0,
                    2 => x % 3 == 0,
                    3 => (x + y) % 3 == 0,
                    4 => (x / 3 + y / 2) % 2 == 0,
                    5 => x * y % 2 + x * y % 3 == 0,
                    6 => (x * y % 2 + x * y % 3) % 2 == 0,
                    _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                };
                let at = y * self.size + x;
                if flip && !self.function[at] {
                    self.dark[at] = !self.dark[at];
                }
            }
        }
    }

    /// How hard the symbol is to read, as ISO/IEC 18004's four rules score it: runs of
    /// one colour, 2x2 blocks, finder-like patterns, and dark and light out of balance.
    fn penalty(&self) -> usize {
        let n = self.size;
        let at = |x: usize, y: usize| self.dark[y * n + x];
        let mut score = 0;
        for line in 0..n {
            for across in [true, false] {
                let get = |i: usize| if across { at(i, line) } else { at(line, i) };
                let mut run = 1;
                for i in 1..n {
                    if get(i) == get(i - 1) {
                        run += 1;
                        if i == n - 1 && run >= 5 {
                            score += run - 2;
                        }
                    } else {
                        if run >= 5 {
                            score += run - 2;
                        }
                        run = 1;
                    }
                }
                // 1:1:3:1:1, with four light modules on one side (beyond the edge is light).
                let light = |i: i32| i < 0 || i >= n as i32 || !get(i as usize);
                for i in 0..n as i32 - 6 {
                    let core = [true, false, true, true, true, false, true].iter().enumerate().all(|(k, &d)| get((i + k as i32) as usize) == d);
                    if core && ((1..=4).all(|k| light(i - k)) || (1..=4).all(|k| light(i + 6 + k))) {
                        score += 40;
                    }
                }
            }
        }
        for y in 0..n - 1 {
            for x in 0..n - 1 {
                let c = at(x, y);
                if c == at(x + 1, y) && c == at(x, y + 1) && c == at(x + 1, y + 1) {
                    score += 3;
                }
            }
        }
        let dark = self.dark.iter().filter(|&&d| d).count();
        let total = n * n;
        let k = (dark * 20).abs_diff(total * 10).div_ceil(total).saturating_sub(1);
        score + k * 10
    }
}

/// Level M (00) and the mask, with their BCH check bits, masked by 101010000010010.
fn format_bits(mask: u32) -> u32 {
    let data = mask;
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    (data << 10 | rem) ^ 0x5412
}

fn alignment_positions(version: usize) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let size = version * 4 + 17;
    let count = version / 7 + 2;
    let step = (version * 4 + count * 2 + 1) / (count * 2 - 2) * 2;
    let mut out: Vec<usize> = (0..count - 1).map(|i| size - 7 - i * step).collect();
    out.push(6);
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worked example most QR references give: HELLO WORLD at 1-M.
    #[test]
    fn hello_world_at_1m_is_the_codewords_the_standard_examples_give() {
        let mut bits = Bits::default();
        bits.push(0b0010, 4);
        bits.push(11, 9);
        let v: Vec<u32> = b"HELLO WORLD".iter().map(|&b| ALNUM.iter().position(|&c| c == b).unwrap() as u32).collect();
        for pair in v.chunks(2) {
            match pair {
                [a, b] => bits.push(a * 45 + b, 11),
                [a] => bits.push(*a, 6),
                _ => unreachable!(),
            }
        }
        bits.push(0, 4);
        bits.push(0, (8 - bits.len() % 8) % 8);
        let mut data = bits.bytes();
        for pad in [0xEC, 0x11].into_iter().cycle() {
            if data.len() >= data_codewords(1) {
                break;
            }
            data.push(pad);
        }
        assert_eq!(data, [32, 91, 11, 120, 209, 114, 220, 77, 67, 64, 236, 17, 236, 17, 236, 17]);
        assert_eq!(remainder(&data, &divisor(10)), [196, 35, 39, 119, 235, 215, 231, 226, 93, 23]);
    }

    #[test]
    fn the_format_bits_are_the_standards_for_level_m() {
        let table = [0b101010000010010, 0b101000100100101, 0b101111001111100, 0b101101101001011, 0b100010111111001, 0b100000011001110, 0b100111110010111, 0b100101010100000];
        for (mask, want) in table.into_iter().enumerate() {
            assert_eq!(format_bits(mask as u32), want, "mask {mask}");
        }
    }

    #[test]
    fn versions_have_the_standards_sizes_and_alignment() {
        assert_eq!((1..=10).map(data_codewords).collect::<Vec<_>>(), [16, 28, 44, 64, 86, 108, 124, 154, 182, 216]);
        assert_eq!(alignment_positions(2), [6, 18]);
        assert_eq!(alignment_positions(7), [6, 22, 38]);
        assert_eq!(alignment_positions(10), [6, 28, 50]);
    }

    #[test]
    fn a_pairing_code_fits_version_3_with_its_finders_where_readers_look() {
        let qr = Qr::encode("NOOBIFY:SYNC2:000102030405060708090A0B0C0D0E0F").unwrap();
        assert_eq!(qr.size, 29);
        // Each finder: a dark ring, a light ring, a dark 3x3 core; then its light separator.
        for (ox, oy) in [(0, 0), (22, 0), (0, 22)] {
            for i in 0..7 {
                assert!(qr.dark(ox + i, oy) && qr.dark(ox, oy + i) && qr.dark(ox + 6, oy + i) && qr.dark(ox + i, oy + 6));
            }
            assert!(!qr.dark(ox + 1, oy + 1) && qr.dark(ox + 3, oy + 3));
        }
        assert!(!qr.dark(7, 0) && !qr.dark(0, 7));
        // Timing between the finders, and the dark module.
        assert!((8..21).all(|i| qr.dark(i, 6) == (i % 2 == 0) && qr.dark(6, i) == (i % 2 == 0)));
        assert!(qr.dark(8, 29 - 8));
        // Lower case isn't alphanumeric; too long isn't anything up to version 10.
        assert!(Qr::encode("noobify").is_none());
        assert!(Qr::encode(&"A".repeat(400)).is_none());
        assert!(Qr::encode(&"A".repeat(311)).is_some_and(|q| q.size == 57));
    }
}
