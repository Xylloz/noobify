//! `--trace` only: librespot's own warnings and errors, written to trace.log beside
//! noobify's lines, so a song Spotify's player refuses says which step failed (its
//! key, its file, the CDN). Nothing is installed in any other run, and nothing leaves
//! the PC: the lines go only to the local trace.log, scrubbed first (`scrubbed`).

struct ToTrace;

impl log::Log for ToTrace {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.target().starts_with("librespot") && m.level() <= log::Level::Warn
    }

    fn log(&self, r: &log::Record) {
        if self.enabled(r.metadata()) {
            crate::trace(&format!("librespot {} [{}]: {}", r.level(), r.target(), scrubbed(&r.args().to_string())));
        }
    }

    fn flush(&self) {}
}

/// In a `--trace` run, librespot's warnings and errors go to trace.log from now on.
/// In any other run nothing is installed.
pub fn install() {
    if !crate::args::all().any(|a| a == "--trace") {
        return;
    }
    if log::set_logger(&ToTrace).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
}

/// A librespot line with nothing in it that could open anything: each address
/// (`http://…`, `https://…`, which for Spotify's CDN carries a signed token) is cut to
/// `[url]`; each long unbroken run that could be a key or token (32 characters or
/// more) to `[hidden]`; then whatever `secrets::redacted` hides (tokens known to this
/// run, and what follows "Bearer", "token=", "access_token" and the like). At most
/// 300 characters.
pub(crate) fn scrubbed(text: &str) -> String {
    const LONGEST: usize = 31;
    let token = |c: char| c.is_ascii_alphanumeric() || "-_.~+/=%".contains(c);
    // Addresses first, wherever they start ("url=https://…" too). (ASCII lowercasing
    // keeps every byte where it was.)
    let low = text.to_ascii_lowercase();
    let mut no_urls = String::with_capacity(text.len());
    let mut from = 0;
    while let Some(at) = [low[from..].find("http://"), low[from..].find("https://")].into_iter().flatten().min() {
        let start = from + at;
        no_urls.push_str(&text[from..start]);
        no_urls.push_str("[url]");
        from = start + text[start..].find(|c: char| c.is_whitespace() || "\"'<>()[]{}".contains(c)).unwrap_or(text.len() - start);
    }
    no_urls.push_str(&text[from..]);
    // Then each long run that could be a key or a token.
    let mut out = String::with_capacity(no_urls.len());
    let mut rest = no_urls.as_str();
    while let Some(start) = rest.find(token) {
        out.push_str(&rest[..start]);
        let run = rest[start..].find(|c: char| !token(c)).unwrap_or(rest.len() - start);
        out.push_str(if run > LONGEST { "[hidden]" } else { &rest[start..start + run] });
        rest = &rest[start + run..];
    }
    out.push_str(rest);
    crate::secrets::redacted(&out).chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::scrubbed;

    /// What librespot logs as a song fails says which step it was, and keeps it; an
    /// address, a token, a bearer string or anything that could be a key is never
    /// written to trace.log.
    #[test]
    fn a_librespot_line_keeps_what_failed_and_loses_addresses_tokens_and_keys() {
        // What says which step failed is kept.
        for kept in ["Unable to load key, continuing without decryption: Service unavailable", "error audio key 1a 2", "Audio key response timeout", "Unable to read audio file: end of stream", "<spotify:track:6rqhFgbbKwnb9MLmUQDhG6> is not available"] {
            assert_eq!(scrubbed(kept), kept);
        }
        // Addresses, with their signed query, wherever they are.
        let cdn = "Streamer error requesting range Range { start: 0, length: 16384 } from https://audio4-fa.scdn.co/audio/0a1b2c3d?__token__=exp=1700000000~hmac=deadbeefcafebabe0123456789 failed";
        let s = scrubbed(cdn);
        assert!(!s.contains("scdn.co") && !s.contains("hmac") && !s.contains("__token__"), "{s}");
        assert!(s.contains("[url]") && s.contains("Streamer error") && s.ends_with(" failed"), "{s}");
        let s = scrubbed("resolved url=HTTPS://example.com/a?b=c and http://x.y/z");
        assert_eq!(s, "resolved url=[url] and [url]");
        // Bearer strings, tokens, keys.
        let s = scrubbed("Authorization: Bearer BQDf8abc123xyz789");
        assert!(!s.contains("BQDf8abc123xyz789"), "{s}");
        let s = scrubbed("refresh failed: access_token=AQBabcdef0123456 refresh_token: AQCghijkl9876543");
        assert!(!s.contains("AQBabcdef0123456") && !s.contains("AQCghijkl9876543"), "{s}");
        let s = scrubbed("file 0123456789abcdef0123456789abcdef01234567 key 00112233445566778899aabbccddeeff");
        assert!(!s.contains("0123456789abcdef") && !s.contains("00112233445566778899"), "{s}");
        assert_eq!(s, "file [hidden] key [hidden]");
        // Short, and whole characters only.
        assert!(scrubbed(&"é ".repeat(400)).chars().count() <= 300);
    }
}
