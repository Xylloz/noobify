//! The phone copies the listener's own songs from this computer: at home over Wi-Fi, or
//! from outside over Tailscale. docs/lan-transfer-v1.md is the contract, byte for byte,
//! with its test vectors beside it; this is what it says, without the network: the keys,
//! a request's signature, an answer's proof, the nonces already used, Range, and the
//! addresses. `lan_server` listens and answers; `lan_index` keeps the list of songs.
//!
//! Nothing here keeps a secret anywhere: the keys come from the phone's pairing key
//! (see `sync`) each time the function is turned on, and are never written, shown or
//! printed (their `Debug` hides them).

use ring::{hkdf, hmac};
use std::collections::HashMap;
use std::net::Ipv4Addr;

/// HKDF-SHA256's salt, and the first line of every signed and proven text.
pub const SALT: &[u8] = b"noobify-lan-v1";
const TAG: &str = "noobify-lan-v1";
/// How far apart the phone's clock and this computer's may be, either way, in seconds.
pub const WINDOW: u64 = 300;
/// The most nonces remembered at once.
pub const NONCES: usize = 8192;
/// The most tracks a manifest lists.
pub const MOST_TRACKS: usize = 50_000;
/// The largest manifest body.
pub const MOST_MANIFEST: usize = 32 * 1024 * 1024;
/// The largest cover.
pub const MOST_ART: u64 = 8 * 1024 * 1024;
/// The port asked for first.
pub const PORT: u16 = 47823;
/// Bonjour's service type.
pub const SERVICE: &str = "_noobify._tcp.local.";

/// The two keys and the public id, from the pairing key.
pub struct Keys {
    request: hmac::Key,
    response: hmac::Key,
    /// The first 8 bytes of the `id` output, as 16 lower-case hex characters.
    pub public_id: String,
}

// (Never a key, wherever it is printed.)
impl std::fmt::Debug for Keys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Keys").field("public_id", &self.public_id).field("request", &"<hidden>").field("response", &"<hidden>").finish()
    }
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, info: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    prk.expand(&[info], Len(32)).and_then(|okm| okm.fill(&mut out)).expect("HKDF output within its limit");
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// `text` as bytes, when it is exactly `2 * N` lower-case hex characters.
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let b = text.as_bytes();
    if b.len() != 2 * N || !b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0u8; N];
    for (i, pair) in b.chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(out)
}

pub fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

impl Keys {
    /// The keys of the pairing key `secret` (the 16 raw bytes, not its text).
    pub fn derive(secret: &[u8; 16]) -> Self {
        Self::derive_raw(secret).0
    }

    /// The same, and the raw request, response and id outputs (for the vectors' test).
    fn derive_raw(secret: &[u8; 16]) -> (Self, [[u8; 32]; 3]) {
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, SALT).extract(secret);
        let (request, response, id) = (expand(&prk, b"request"), expand(&prk, b"response"), expand(&prk, b"id"));
        let keys = Self { request: hmac::Key::new(hmac::HMAC_SHA256, &request), response: hmac::Key::new(hmac::HMAC_SHA256, &response), public_id: hex(&id[..8]) };
        (keys, [request, response, id])
    }

    /// `X-Noobify-Auth` for a request, as the phone makes it (here: for the tests).
    #[cfg(test)]
    pub fn sign(&self, method: &str, path: &str, range: Option<&str>, time: &str, nonce: &str) -> String {
        hex(hmac::sign(&self.request, signed_text(method, path, range, time, nonce).as_bytes()).as_ref())
    }

    /// `X-Noobify-Proof` for an answer with `status` and `body` to the request whose
    /// nonce was `nonce`.
    pub fn proof(&self, nonce: &str, status: u16, body: &[u8]) -> String {
        hex(hmac::sign(&self.response, proof_text(nonce, status, body).as_bytes()).as_ref())
    }

    /// Whether `proof` is this computer's for that answer (as the phone checks it).
    #[cfg(test)]
    pub fn proven(&self, nonce: &str, status: u16, body: &[u8], proof: &str) -> bool {
        unhex::<32>(proof).is_some_and(|tag| hmac::verify(&self.response, proof_text(nonce, status, body).as_bytes(), &tag).is_ok())
    }
}

/// The six lines a request's signature is made over.
pub fn signed_text(method: &str, path: &str, range: Option<&str>, time: &str, nonce: &str) -> String {
    [TAG, method, path, range.unwrap_or(""), time, nonce].join("\n")
}

/// The four lines an answer's proof is made over.
pub fn proof_text(nonce: &str, status: u16, body: &[u8]) -> String {
    format!("{TAG}\n{nonce}\n{status:03}\n{}", hex(ring::digest::digest(&ring::digest::SHA256, body).as_ref()))
}

/// `X-Noobify-Time` as the contract writes it: `0`, or 1-9 and at most 11 more digits.
fn time_of(text: &str) -> Option<u64> {
    let b = text.as_bytes();
    let ok = match b {
        [b'0'] => true,
        [b'1'..=b'9', rest @ ..] => rest.len() <= 11 && rest.iter().all(u8::is_ascii_digit),
        _ => false,
    };
    if ok { text.parse().ok() } else { None }
}

/// A request's line and headers, as received.
#[derive(Debug, Clone)]
pub struct Head {
    pub method: String,
    /// The request target exactly as on the request line.
    pub target: String,
    /// Each header, its name in lower case and its value without the spaces around it.
    headers: Vec<(String, String)>,
}

impl Head {
    /// A head made by hand (for the tests).
    #[cfg(test)]
    pub fn new(method: &str, target: &str, headers: &[(&str, &str)]) -> Self {
        Self { method: method.into(), target: target.into(), headers: headers.iter().map(|(n, v)| (n.to_ascii_lowercase(), (*v).into())).collect() }
    }

    fn count(&self, name: &str) -> usize {
        self.headers.iter().filter(|(n, _)| n == name).count()
    }

    /// The header's value when it is there exactly once.
    pub fn one(&self, name: &str) -> Option<&str> {
        (self.count(name) == 1).then(|| self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str()))?
    }
}

/// The head of an HTTP/1.x request, from its bytes up to and with the blank line.
/// None for anything that isn't plainly one (the connection is then closed unanswered).
pub fn parse_head(bytes: &[u8]) -> Option<Head> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.strip_suffix("\r\n\r\n")?;
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target, version) = (first.next()?, first.next()?, first.next()?);
    if first.next().is_some() || method.is_empty() || !method.bytes().all(|c| c.is_ascii_uppercase()) || target.is_empty() || !target.bytes().all(|c| c.is_ascii_graphic()) || !matches!(version, "HTTP/1.1" | "HTTP/1.0") {
        return None;
    }
    let mut headers = Vec::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_graphic()) || !line.bytes().all(|c| c == b'\t' || (b' '..=b'~').contains(&c)) {
            return None;
        }
        headers.push((name.to_ascii_lowercase(), value.trim_matches([' ', '\t']).to_owned()));
    }
    Some(Head { method: method.into(), target: target.into(), headers })
}

/// Nonces accepted, each until its request's time and `WINDOW` have passed.
pub struct Nonces {
    until: HashMap<[u8; 16], u64>,
    most: usize,
}

impl Default for Nonces {
    fn default() -> Self {
        Self::new(NONCES)
    }
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    Used,
    Full,
}

impl Nonces {
    pub fn new(most: usize) -> Self {
        Self { until: HashMap::new(), most }
    }

    /// Takes `nonce`, remembered until `until`. Refused when it was taken before, or when
    /// the list is full of nonces still in their window: never forgotten early, which
    /// would let a request be used twice.
    pub fn take(&mut self, nonce: [u8; 16], until: u64, now: u64) -> Result<(), Refused> {
        if self.until.get(&nonce).is_some_and(|&u| u >= now) {
            return Err(Refused::Used);
        }
        if self.until.len() >= self.most {
            // (Past their window, or dated so far ahead that the clock must have been
            // set back since: neither can pass the time check now.)
            self.until.retain(|_, u| *u >= now && *u <= now + 2 * WINDOW);
        }
        if self.until.len() >= self.most {
            return Err(Refused::Full);
        }
        self.until.insert(nonce, until);
        Ok(())
    }
}

/// What the signature check comes to.
#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// Signed, in time and new: answered, with a proof over this nonce.
    Pass(String),
    /// Signed, but its time is out of the window: 401 `clock`, with a proof.
    Clock(String),
    /// Anything else: 401 `auth`, the same few bytes always, no proof.
    Auth,
    /// Signed and in time, but the nonce list is full: 503 `busy`, with a proof.
    Busy(String),
}

/// Checks a request in the contract's order: the headers' forms, the signature (in
/// constant time), the time, then the nonce.
pub fn check(keys: &Keys, nonces: &std::sync::Mutex<Nonces>, head: &Head, now: u64) -> Verdict {
    let (Some(time_text), Some(nonce), Some(auth)) = (head.one("x-noobify-time"), head.one("x-noobify-nonce"), head.one("x-noobify-auth")) else {
        return Verdict::Auth;
    };
    let (Some(time), Some(nonce_bytes), Some(tag)) = (time_of(time_text), unhex::<16>(nonce), unhex::<32>(auth)) else {
        return Verdict::Auth;
    };
    if head.count("range") > 1 {
        return Verdict::Auth;
    }
    let text = signed_text(&head.method, &head.target, head.one("range"), time_text, nonce);
    if hmac::verify(&keys.request, text.as_bytes(), &tag).is_err() {
        return Verdict::Auth;
    }
    if time.abs_diff(now) > WINDOW {
        return Verdict::Clock(nonce.to_owned());
    }
    match crate::lock(nonces).take(nonce_bytes, time.saturating_add(WINDOW), now) {
        Ok(()) => Verdict::Pass(nonce.to_owned()),
        Err(Refused::Used) => Verdict::Auth,
        Err(Refused::Full) => Verdict::Busy(nonce.to_owned()),
    }
}

/// The four addresses, matched as sent: no decoding, no case folding, no query.
#[derive(Debug, PartialEq)]
pub enum Route {
    Ping,
    Manifest,
    /// The phone as speakers and remote (see `companion`), by its own contract.
    Companion,
    Track(String),
    Art(String),
    NotFound,
}

pub fn route(target: &str) -> Route {
    match target {
        "/v1/ping" => Route::Ping,
        "/v1/manifest" => Route::Manifest,
        "/v1/companion" => Route::Companion,
        _ => match (target.strip_prefix("/v1/track/"), target.strip_prefix("/v1/art/")) {
            (Some(id), _) if is_hex(id, 32) => Route::Track(id.into()),
            (_, Some(hash)) if is_hex(hash, 64) => Route::Art(hash.into()),
            _ => Route::NotFound,
        },
    }
}

/// Which bytes of a file of `size` bytes a `Range` asks for.
#[derive(Debug, PartialEq)]
pub enum Want {
    Whole,
    /// The first and last byte, both included.
    Part(u64, u64),
    /// 416.
    Unsatisfiable,
}

fn number(text: &str) -> Option<u64> {
    (1..=19).contains(&text.len()).then_some(())?;
    text.bytes().all(|c| c.is_ascii_digit()).then(|| text.parse().ok())?
}

/// One of `bytes=a-b`, `bytes=a-` or `bytes=-n`, strictly; anything else can't be had.
/// `if_range` is the request's `If-Range`, `etag` the file's: when they differ the
/// whole file is sent (RFC 9110).
pub fn want(range: Option<&str>, if_range: Option<&str>, etag: &str, size: u64) -> Want {
    let Some(range) = range else { return Want::Whole };
    if if_range.is_some_and(|tag| tag != etag) {
        return Want::Whole;
    }
    let Some((a, b)) = range.strip_prefix("bytes=").and_then(|r| r.split_once('-')) else { return Want::Unsatisfiable };
    let part = match (a, b) {
        ("", n) => number(n).filter(|&n| n > 0 && size > 0).map(|n| (size - n.min(size), size - 1)),
        (a, "") => number(a).filter(|&a| a < size).map(|a| (a, size - 1)),
        (a, b) => number(a).zip(number(b)).filter(|&(a, b)| a <= b && a < size).map(|(a, b)| (a, b.min(size - 1))),
    };
    part.map_or(Want::Unsatisfiable, |(a, b)| Want::Part(a, b))
}

/// The ETag of a file whose SHA-256 is `sha256`.
pub fn etag(sha256: &str) -> String {
    format!("\"{sha256}\"")
}

/// The exact 401 body for a caller whose signature is wrong.
pub const AUTH_BODY: &[u8] = br#"{"error":"auth"}"#;
pub const BUSY_BODY: &[u8] = br#"{"error":"busy"}"#;
pub const NOT_FOUND_BODY: &[u8] = br#"{"error":"not_found"}"#;
pub const UPGRADE_BODY: &[u8] = br#"{"error":"upgrade"}"#;
pub const METHOD_BODY: &[u8] = br#"{"error":"method"}"#;
pub const CHANGED_BODY: &[u8] = br#"{"error":"changed"}"#;

pub fn clock_body(now: u64) -> Vec<u8> {
    format!(r#"{{"error":"clock","now":{now}}}"#).into_bytes()
}

/// The MIME type the contract gives a file's extension (`lan_index` lists no other).
pub fn mime(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "m4a" | "alac" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wma" => "audio/x-ms-wma",
        "aif" | "aiff" => "audio/aiff",
        _ => return None,
    })
}

/// A cover's type, by its first bytes.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    })
}

/// The most home addresses the phone is told.
pub const MOST_IPS: usize = 4;

/// Where the phone finds this computer, as the library sent to it says, encrypted (see
/// `sync::Payload` and docs/mobile-sync-v2-protocol.md, section 5): so nobody types an
/// address. Written in this order, and what isn't there is left out, never `null`.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Endpoint {
    lan_capable: bool,
    lan_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    port: Option<u16>,
    lan_ips: Vec<Ipv4Addr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tailscale_ip: Option<Ipv4Addr>,
}

impl Endpoint {
    /// Songs can be copied by this noobify, but nothing listens.
    pub fn off() -> Self {
        Self { lan_capable: true, lan_version: 1, port: None, lan_ips: Vec::new(), tailscale_ip: None }
    }

    /// Listening at `port`: the first `MOST_IPS` of `home` that are a home network's,
    /// each once, in their order, and the first of `tailscale` that is Tailscale's.
    pub fn on(port: u16, home: &[Ipv4Addr], tailscale: &[Ipv4Addr]) -> Self {
        if port == 0 {
            return Self::off();
        }
        let mut lan_ips: Vec<Ipv4Addr> = Vec::new();
        for ip in home.iter().filter(|ip| ip.is_private()) {
            if lan_ips.len() < MOST_IPS && !lan_ips.contains(ip) {
                lan_ips.push(*ip);
            }
        }
        Self { port: Some(port), lan_ips, tailscale_ip: tailscale.iter().copied().find(|ip| self::tailscale(*ip)), ..Self::off() }
    }
}

/// Whether `ip` is in Tailscale's range, 100.64.0.0/10.
pub fn tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

/// Bonjour's instance name: neutral, nothing of the computer's own name.
pub fn instance_name(public_id: &str) -> String {
    format!("Noobify {}", public_id.get(..4).unwrap_or(public_id))
}

/// Bonjour's TXT record: the version and the public id, nothing else.
pub fn txt(public_id: &str) -> [(&'static str, String); 2] {
    [("v", "1".into()), ("id", public_id.into())]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::Value;
    use std::sync::Mutex;

    #[test]
    fn a_short_or_wide_public_id_still_has_a_name() {
        assert_eq!(instance_name("abcdef"), "Noobify abcd");
        assert_eq!(instance_name("ab"), "Noobify ab");
        assert_eq!(instance_name("aéé"), "Noobify aéé");
    }

    pub(crate) fn vectors() -> Value {
        serde_json::from_str(include_str!("../docs/lan-transfer-v1.vectors.json")).unwrap()
    }

    pub(crate) fn test_keys() -> Keys {
        Keys::derive(&std::array::from_fn(|i| i as u8))
    }

    fn s(v: &Value) -> Option<&str> {
        v.as_str()
    }

    #[test]
    fn keys_match_the_vectors() {
        let v = vectors();
        let k = &v["keys"];
        let secret: [u8; 16] = unhex(k["secret"].as_str().unwrap()).unwrap();
        let (keys, [req, resp, id]) = Keys::derive_raw(&secret);
        assert_eq!(k["salt"], "noobify-lan-v1");
        assert_eq!(hex(&req), k["request"]);
        assert_eq!(hex(&resp), k["response"]);
        assert_eq!(hex(&id), k["id"]);
        assert_eq!(keys.public_id, k["publicId"]);
        assert!(!format!("{keys:?}").contains(&hex(&req)[..16]), "Debug hides the keys");
    }

    #[test]
    fn requests_are_signed_as_the_vectors_say() {
        let keys = test_keys();
        let v = vectors();
        let all = v["requests"].as_array().unwrap();
        assert!(all.len() >= 6);
        for r in all {
            let (m, p, range, t, n) = (r["method"].as_str().unwrap(), r["path"].as_str().unwrap(), s(&r["range"]), r["time"].to_string(), r["nonce"].as_str().unwrap());
            assert_eq!(signed_text(m, p, range, &t, n), r["signedText"], "{}", r["name"]);
            assert_eq!(keys.sign(m, p, range, &t, n), r["auth"], "{}", r["name"]);
        }
    }

    #[test]
    fn answers_are_proven_as_the_vectors_say() {
        let keys = test_keys();
        let v = vectors();
        for p in v["proofs"].as_array().unwrap() {
            let (n, st, body) = (p["nonce"].as_str().unwrap(), p["status"].as_u64().unwrap() as u16, p["body"].as_str().unwrap().as_bytes());
            assert_eq!(proof_text(n, st, body), p["proofText"]);
            assert_eq!(keys.proof(n, st, body), p["proof"]);
            assert!(keys.proven(n, st, body, p["proof"].as_str().unwrap()));
            assert!(!keys.proven(n, st.wrapping_add(1), body, p["proof"].as_str().unwrap()), "the status is bound");
        }
        let first = &v["proofs"][0];
        assert!(!keys.proven(first["nonce"].as_str().unwrap(), 200, first["body"].as_str().unwrap().as_bytes(), v["wrongProof"]["proof"].as_str().unwrap()));
        assert_eq!(AUTH_BODY, v["bodies"]["auth"].as_str().unwrap().as_bytes());
        assert_eq!(BUSY_BODY, v["bodies"]["busy"].as_str().unwrap().as_bytes());
        assert_eq!(clock_body(1767225901), v["proofs"][2]["body"].as_str().unwrap().as_bytes());
    }

    /// A vector's request as the computer receives it.
    pub(crate) fn head_of(c: &Value) -> Head {
        let mut h: Vec<(&str, &str)> = Vec::new();
        for (name, field) in [("X-Noobify-Time", "time"), ("X-Noobify-Nonce", "nonce"), ("X-Noobify-Auth", "auth"), ("Range", "range")] {
            if let Some(value) = c[field].as_str() {
                h.push((name, value));
            }
        }
        Head::new(c["method"].as_str().unwrap(), c["path"].as_str().unwrap(), &h)
    }

    #[test]
    fn every_verdict_is_the_vectors_one() {
        let keys = test_keys();
        let v = vectors();
        let cases = v["verdicts"].as_array().unwrap();
        assert!(cases.len() >= 20);
        for c in cases {
            let nonces = Mutex::new(Nonces::default());
            let got = check(&keys, &nonces, &head_of(c), c["now"].as_u64().unwrap());
            let name = c["name"].as_str().unwrap();
            match (c["expect"].as_u64().unwrap(), c["body"].as_str()) {
                (401, Some("auth")) => assert_eq!(got, Verdict::Auth, "{name}"),
                (401, Some("clock")) => assert!(matches!(got, Verdict::Clock(_)), "{name}: {got:?}"),
                (200 | 404 | 405, _) => assert!(matches!(got, Verdict::Pass(_)), "{name}: {got:?}"),
                other => panic!("{name}: {other:?}"),
            }
        }
    }

    #[test]
    fn a_nonce_is_taken_once() {
        let keys = test_keys();
        let v = vectors();
        let c = &v["verdicts"][0];
        let nonces = Mutex::new(Nonces::default());
        let now = c["now"].as_u64().unwrap();
        assert!(matches!(check(&keys, &nonces, &head_of(c), now), Verdict::Pass(_)));
        assert_eq!(check(&keys, &nonces, &head_of(c), now + 10), Verdict::Auth, "the same request again");
        // After its window it is forgotten, and the time check refuses it instead.
        assert!(matches!(check(&keys, &nonces, &head_of(c), now + WINDOW + 1), Verdict::Clock(_)));
    }

    #[test]
    fn a_full_nonce_list_refuses_rather_than_forgets() {
        let mut n = Nonces::new(2);
        assert_eq!(n.take([1; 16], 100, 0), Ok(()));
        assert_eq!(n.take([2; 16], 100, 0), Ok(()));
        assert_eq!(n.take([3; 16], 100, 50), Err(Refused::Full));
        assert_eq!(n.take([1; 16], 100, 50), Err(Refused::Used), "nothing was forgotten to make room");
        // Once theirs have passed, there is room again.
        assert_eq!(n.take([3; 16], 300, 101), Ok(()));
    }

    /// The reviewer's way to show it: the clock set back while the list is full keeps
    /// it full of nonces dated ahead, which the time check refuses anyway.
    #[test]
    fn a_clock_set_back_does_not_keep_the_list_full() {
        let mut n = Nonces::new(2);
        assert_eq!(n.take([1; 16], 5300, 5000), Ok(()));
        assert_eq!(n.take([2; 16], 5300, 5000), Ok(()));
        assert_eq!(n.take([3; 16], 1300, 1000), Ok(()));
    }

    #[test]
    fn ranges_are_the_vectors_ones() {
        let v = vectors();
        let size = v["ranges"]["size"].as_u64().unwrap();
        let tag = etag("x");
        for c in v["ranges"]["cases"].as_array().unwrap() {
            let got = want(s(&c["header"]), None, &tag, size);
            match c["status"].as_u64().unwrap() {
                200 => assert_eq!(got, Want::Whole),
                206 => assert_eq!(got, Want::Part(c["start"].as_u64().unwrap(), c["end"].as_u64().unwrap()), "{}", c["header"]),
                416 => assert_eq!(got, Want::Unsatisfiable, "{}", c["header"]),
                other => panic!("{other}"),
            }
        }
        // If-Range: the same ETag honours the Range; another sends the whole file.
        assert_eq!(want(Some("bytes=10-19"), Some(&tag), &tag, size), Want::Part(10, 19));
        assert_eq!(want(Some("bytes=10-19"), Some("\"old\""), &tag, size), Want::Whole);
        assert_eq!(want(Some("bytes=-1"), None, &tag, 0), Want::Unsatisfiable, "an empty file has no last byte");
    }

    #[test]
    fn only_the_four_addresses_are_found() {
        let v = vectors();
        for p in v["paths"]["notFound"].as_array().unwrap() {
            assert_eq!(route(p.as_str().unwrap()), Route::NotFound, "{p}");
        }
        assert_eq!(route("/v1/ping"), Route::Ping);
        assert_eq!(route("/v1/manifest"), Route::Manifest);
        assert_eq!(route("/v1/track/3f1c9a0d5e7b2468ace013579bdf0246"), Route::Track("3f1c9a0d5e7b2468ace013579bdf0246".into()));
        let art = v["requests"][5]["path"].as_str().unwrap();
        assert!(matches!(route(art), Route::Art(_)));
    }

    #[test]
    fn heads_are_read_strictly() {
        let h = parse_head(b"GET /v1/ping HTTP/1.1\r\nHost: x\r\nRange:  bytes=0-1 \r\nX-Noobify-Time: 5\r\n\r\n").unwrap();
        assert_eq!((h.method.as_str(), h.target.as_str()), ("GET", "/v1/ping"));
        assert_eq!(h.one("range"), Some("bytes=0-1"));
        assert_eq!(h.one("x-noobify-time"), Some("5"));
        for bad in [&b"GET /v1/ping HTTP/1.1\r\n"[..], b"GET  /v1/ping HTTP/1.1\r\n\r\n", b"get /v1/ping HTTP/1.1\r\n\r\n", b"GET /v1/ping HTTP/2\r\n\r\n", b"GET /v1/ping HTTP/1.1\r\n folded\r\n\r\n", b"GET /v1/p\xffng HTTP/1.1\r\n\r\n"] {
            assert!(parse_head(bad).is_none(), "{:?}", String::from_utf8_lossy(bad));
        }
        let twice = Head::new("GET", "/", &[("Range", "a"), ("range", "b")]);
        assert_eq!(twice.one("range"), None);
    }

    #[test]
    fn bonjour_says_only_the_version_and_the_public_id() {
        let v = vectors();
        let b = &v["bonjour"];
        let id = v["keys"]["publicId"].as_str().unwrap();
        assert_eq!(format!("{}.local.", b["type"].as_str().unwrap()), SERVICE);
        assert_eq!(instance_name(id), b["instance"]);
        let txt = txt(id);
        assert_eq!(txt.len(), b["txt"].as_object().unwrap().len());
        for (k, val) in txt {
            assert_eq!(b["txt"][k], val);
        }
        assert_eq!(etag(v["etag"]["sha256"].as_str().unwrap()), v["etag"]["etag"]);
    }

    #[test]
    fn an_endpoint_names_only_addresses_of_the_kinds_the_protocol_does() {
        let ips = |v: &[&str]| v.iter().map(|ip| ip.parse().unwrap()).collect::<Vec<Ipv4Addr>>();
        let written = |e: &Endpoint| serde_json::to_string(e).unwrap();
        let off = r#"{"lanCapable":true,"lanVersion":1,"lanIps":[]}"#;
        assert_eq!(written(&Endpoint::off()), off);
        assert_eq!(Endpoint::on(0, &ips(&["192.168.1.20"]), &ips(&["100.64.0.7"])), Endpoint::off(), "no port: not listening");
        let e = Endpoint::on(47823, &ips(&["192.168.1.20"]), &ips(&["100.64.0.7"]));
        assert_eq!(written(&e), r#"{"lanCapable":true,"lanVersion":1,"port":47823,"lanIps":["192.168.1.20"],"tailscaleIp":"100.64.0.7"}"#);
        // Never a public, loopback or link-local one, nor one just outside a range.
        let odd = ips(&["8.8.8.8", "127.0.0.1", "169.254.1.1", "0.0.0.0", "172.15.0.1", "172.32.0.1", "192.169.0.1", "100.64.0.1", "172.31.0.9"]);
        let e = Endpoint::on(1, &odd, &ips(&["100.63.255.255", "100.128.0.0", "10.0.0.1"]));
        assert_eq!(written(&e), r#"{"lanCapable":true,"lanVersion":1,"port":1,"lanIps":["172.31.0.9"]}"#);
        // At most four, each once, in the order given (the default route's first).
        let many = ips(&["192.168.9.9", "10.0.0.1", "10.0.0.1", "10.0.0.2", "10.0.0.3", "10.0.0.4"]);
        assert_eq!(Endpoint::on(65535, &many, &[]).lan_ips, ips(&["192.168.9.9", "10.0.0.1", "10.0.0.2", "10.0.0.3"]));
        assert_eq!(Endpoint::on(1, &[], &[]).lan_ips, ips(&[]), "no home network: still listening, still said");
    }

    #[test]
    fn mime_types_follow_the_contract() {
        for kind in crate::local::KINDS {
            assert!(mime(kind).is_some(), "{kind}");
        }
        assert_eq!(mime("exe"), None);
    }
}
