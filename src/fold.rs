//! Text boiled down for comparing names and words in any script: accents folded away
//! (what Unicode's NFD followed by dropping the marks gives, for the Latin letters
//! songs are titled in), fullwidth letters made plain, and Chinese, Japanese and
//! Korean taken a character at a time, since they are written without spaces.

/// The plain lower-case letter `c` is with its accent taken off, for the Latin-1 and
/// Latin Extended-A letters (Spanish, Portuguese, French, German, Polish, Czech,
/// Turkish and more); `None` for any other character. A '.' in the tables is a
/// letter of its own (æ, ß, þ, œ...), kept as it is.
fn unaccented(c: char) -> Option<char> {
    const LATIN1: &[u8; 64] = b"aaaaaa.ceeeeiiiidnooooo.ouuuuy..aaaaaa.ceeeeiiiidnooooo.ouuuuy.y";
    const EXTENDED_A: &[u8; 128] = b"aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii..jjkk.llllllllllnnnnnnn..oooooo..rrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs";
    let n = c as u32;
    let b = match n {
        0xC0..=0xFF => LATIN1[(n - 0xC0) as usize],
        0x100..=0x17F => EXTENDED_A[(n - 0x100) as usize],
        _ => return None,
    };
    (b != b'.').then_some(b as char)
}

/// Whether `c` is a combining mark (as NFD splits an accent off its letter).
fn mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F)
}

/// Whether `c` is Chinese, Japanese or Korean (see `unspaced` for which are written
/// without spaces).
pub fn cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF   // hiragana, katakana
        | 0x31F0..=0x31FF // katakana extensions
        | 0x3400..=0x4DBF // CJK extension A
        | 0x4E00..=0x9FFF // CJK unified ideographs
        | 0xF900..=0xFAFF // CJK compatibility ideographs
        | 0xAC00..=0xD7AF // Hangul syllables
        | 0x1100..=0x11FF // Hangul jamo
        | 0x3130..=0x318F // Hangul compatibility jamo
        | 0xFF66..=0xFF9F // halfwidth katakana
    )
}

/// `c` folded: no accent, lower case, a fullwidth letter or digit as its plain one.
/// Marks fold to nothing.
fn folded(c: char, out: &mut String) {
    if mark(c) {
        return;
    }
    let c = match c as u32 {
        0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        0x3000 => ' ',
        _ => c,
    };
    match unaccented(c) {
        Some(plain) => out.push(plain),
        None => out.extend(c.to_lowercase()),
    }
}

/// `s` folded throughout (see `folded`).
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        folded(c, &mut out);
    }
    out
}

/// The word `word` boiled down: folded, and only its letters and digits kept.
/// Whether `c` is written as a word of its own, without spaces around it: a Chinese
/// character or Japanese kana. (Korean puts spaces between its words, as English does.)
pub fn unspaced(c: char) -> bool {
    cjk(c) && !matches!(c as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F)
}

pub fn plain(word: &str) -> String {
    fold(word).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// The words of `s` for matching, in order: each space-separated word folded (see
/// `plain`), except that Chinese characters and Japanese kana are each a word of
/// their own (see `unspaced`), as are runs of other letters between them ("MV撮影" is "mv", "撮", "影").
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for word in fold(s).split_whitespace() {
        if !word.chars().any(unspaced) {
            let p: String = word.chars().filter(|c| c.is_alphanumeric()).collect();
            if !p.is_empty() {
                out.push(p);
            }
            continue;
        }
        let mut run = String::new();
        for c in word.chars() {
            if unspaced(c) {
                if !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                }
                out.push(c.to_string());
            } else if c.is_alphanumeric() {
                run.push(c);
            } else if !run.is_empty() {
                out.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            out.push(run);
        }
    }
    out
}

/// The language `s` is written in, when its script says so: kana is Japanese, Hangul
/// Korean, Chinese characters alone Chinese. `None` for anything else (Latin letters
/// say nothing of which language).
pub fn script_lang(s: &str) -> Option<&'static str> {
    let has = |lo: u32, hi: u32| s.chars().any(|c| (lo..=hi).contains(&(c as u32)));
    if has(0x3040, 0x30FF) || has(0x31F0, 0x31FF) || has(0xFF66, 0xFF9F) {
        Some("ja")
    } else if has(0xAC00, 0xD7AF) || has(0x1100, 0x11FF) || has(0x3130, 0x318F) {
        Some("ko")
    } else if has(0x4E00, 0x9FFF) || has(0x3400, 0x4DBF) {
        Some("zh")
    } else {
        None
    }
}

/// How alike two words are, from 0 to 1: the same word is 1; otherwise their letter
/// pairs in common (Dice's coefficient), for words of four letters or more, so a
/// misheard ending ("runnin'" for "running") still counts. CJK characters are only
/// ever the same or not.
pub fn alike(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let (ca, cb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if ca.len() < 4 || cb.len() < 4 {
        return 0.0;
    }
    let pairs = |c: &[char]| c.windows(2).map(|w| (w[0], w[1])).collect::<Vec<_>>();
    let (pa, mut pb) = (pairs(&ca), pairs(&cb));
    let total = pa.len() + pb.len();
    let mut same = 0;
    for p in &pa {
        if let Some(k) = pb.iter().position(|q| q == p) {
            pb.swap_remove(k);
            same += 1;
        }
    }
    2.0 * same as f32 / total as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_fold_away_as_nfd_would() {
        assert_eq!(fold("Corazón Partío"), "corazon partio");
        assert_eq!(fold("Não Sei"), "nao sei");
        assert_eq!(fold("Señorita Ñandú"), "senorita nandu");
        assert_eq!(fold("Żółć Łódź Šťastný"), "zołc łodz stastny".replace('ł', "l"));
        // Already split apart (NFD): the marks go.
        assert_eq!(fold("Corazo\u{301}n"), "corazon");
        // Letters of their own stay.
        assert_eq!(fold("Straße"), "straße");
        // Fullwidth letters are plain ones.
        assert_eq!(fold("ＩＤＯＬ"), "idol");
    }

    #[test]
    fn chinese_and_japanese_are_a_word_a_character_and_korean_a_word_a_word() {
        assert_eq!(tokens("夜に駆ける"), ["夜", "に", "駆", "け", "る"]);
        assert_eq!(tokens("사랑해 baby"), ["사랑해", "baby"]);
        assert_eq!(tokens("사랑해, 너를!"), ["사랑해", "너를"]);
        assert_eq!(tokens("MV撮影 day"), ["mv", "撮", "影", "day"]);
        assert_eq!(tokens("Don't stop, me now!"), ["dont", "stop", "me", "now"]);
        assert_eq!(tokens("Canción del Mar"), ["cancion", "del", "mar"]);
    }

    #[test]
    fn the_script_names_the_language() {
        assert_eq!(script_lang("アイドル"), Some("ja"));
        assert_eq!(script_lang("夜に駆ける"), Some("ja"));
        assert_eq!(script_lang("다이너마이트"), Some("ko"));
        assert_eq!(script_lang("晴天"), Some("zh"));
        assert_eq!(script_lang("Despacito"), None);
    }

    #[test]
    fn a_misheard_ending_is_still_much_the_same_word() {
        assert_eq!(alike("running", "running"), 1.0);
        assert!(alike("running", "runnin") > 0.7);
        assert!(alike("forever", "whatever") < 0.7);
        assert_eq!(alike("the", "she"), 0.0);
        assert_eq!(alike("夜", "夜"), 1.0);
    }
}
