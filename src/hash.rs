//! FNV-1a, 64-bit: the one short, stable hash noobify names kept files and ids by (a
//! cover by its address, lyrics by a song's uri, a local file by its first bytes). Its
//! numbers are written to disk and sent, so they never change: the same bytes give the
//! same hash on every system and in every version.

/// FNV-1a's starting value (its "offset basis").
pub const START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a over `bytes`.
pub fn fnv1a64(bytes: impl IntoIterator<Item = u8>) -> u64 {
    fnv1a64_on(START, bytes)
}

/// FNV-1a carried on from `hash` (`START` for none yet), for bytes that come in parts.
pub fn fnv1a64_on(hash: u64, bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(hash, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

#[cfg(test)]
mod tests {
    /// The published FNV-1a 64 test vectors, so kept names stay what they were.
    #[test]
    fn matches_fnv1a64() {
        assert_eq!(super::fnv1a64(*b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(super::fnv1a64(*b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(super::fnv1a64(*b"foobar"), 0x8594_4171_f739_67e8);
        assert_eq!(super::fnv1a64_on(super::fnv1a64(*b"foo"), *b"bar"), super::fnv1a64(*b"foobar"));
    }
}
