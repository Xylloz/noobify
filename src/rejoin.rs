//! Back into the listening party after an update. noobify closing to update (or to go
//! back to another version) writes down the party it was in (`rejoin.bin`, beside the
//! settings, sealed for this Windows account like the other secrets, see `secrets`):
//! its door, the token this noobify gets in on as a member (a listener's own; a host
//! that hands its party on is handed one by the relay as it goes), the version it was,
//! and when. The new version, starting, reads it once and deletes it, and follows the
//! room again on that token, with no knock, if it is another version than the one that
//! wrote it and it was written a moment ago. Closing noobify any other way (or a crash)
//! writes nothing: a party left is left. See `along::closing` and `along::rejoin_read`.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What `rejoin.bin` holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rejoin {
    pub door: String,
    pub token: String,
    /// The version that wrote it.
    pub from: String,
    /// When it was written (ms since 1970).
    pub at: u64,
    /// The number of the next ask it would have made of the party's host: it asks by the
    /// same id once back (see `along::my_by`), so it counts on from there. (None from a
    /// version that wrote none: 0.)
    #[serde(default)]
    pub seq: u64,
}

/// How long after it was written it is still used (ms): an update takes seconds; a
/// party picked up again long after it was left isn't one to walk back into unasked.
pub const FOR_MS: u64 = 180_000;

fn file(dir: &Path) -> PathBuf {
    dir.join("rejoin.bin")
}

/// Writes `r` down in `dir`, sealed. Whether it was.
pub fn write(dir: &Path, r: &Rejoin) -> bool {
    let Ok(json) = serde_json::to_vec(r) else { return false };
    let Ok(sealed) = crate::secrets::seal(&json) else { return false };
    let _ = std::fs::create_dir_all(dir);
    // (As secrets.bin is written: on macOS and Linux, where nothing seals it, the file
    // is its owner's alone.)
    crate::secrets::write(&file(dir), &sealed).is_ok()
}

/// What `write` wrote in `dir`, taken (the file is gone after, used or not), if it is
/// for this noobify to follow: written by another version (`current` is this one's),
/// within `FOR_MS` of `now`.
pub fn take(dir: &Path, current: &str, now: u64) -> Option<Rejoin> {
    let sealed = std::fs::read(file(dir)).ok()?;
    let _ = std::fs::remove_file(file(dir));
    let r: Rejoin = serde_json::from_slice(&crate::secrets::unseal(&sealed).ok()?).ok()?;
    usable(&r, current, now).then_some(r)
}

/// Whether `r` is one to follow: another version wrote it (newer or older), a moment
/// before `now`.
pub fn usable(r: &Rejoin, current: &str, now: u64) -> bool {
    r.from != current && now >= r.at && now - r.at < FOR_MS
}

/// The version this noobify is. (`--e2e-version <v>`: a test run says it is another,
/// started again on the same profile as an update would be; see scripts/party-e2e.mjs.)
pub fn current() -> String {
    #[cfg(feature = "e2e")]
    if let Some(v) = crate::args::all().skip_while(|a| a != "--e2e-version").nth(1) {
        return v;
    }
    crate::update::CURRENT.to_owned()
}

/// Now, in ms since 1970.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("noobify-rejoin-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn r(from: &str, at: u64) -> Rejoin {
        Rejoin { door: "door0123456789abcdef".into(), token: "token0123456789abcdef".into(), from: from.into(), at, seq: 7 }
    }

    #[test]
    fn a_rejoin_is_used_once() {
        let d = dir("once");
        assert!(write(&d, &r("0.5.0-beta.10", 1_000_000)));
        // (Sealed: the token isn't there to read.)
        #[cfg(windows)]
        assert!(!String::from_utf8_lossy(&std::fs::read(file(&d)).unwrap()).contains("token0123456789abcdef"));
        // (macOS, Linux: not sealed, and only its owner's to read.)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(file(&d)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert_eq!(take(&d, "0.5.0-beta.11", 1_005_000), Some(r("0.5.0-beta.10", 1_000_000)));
        assert_eq!(take(&d, "0.5.0-beta.11", 1_005_000), None, "used once");
        // (One from a version that wrote no `seq` reads as none.)
        let old: Rejoin = serde_json::from_str(r#"{"door":"d","token":"t","from":"v","at":1}"#).unwrap();
        assert_eq!(old.seq, 0);
        assert!(!file(&d).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_rejoin_is_refused_once_expired_or_by_the_same_version_and_gone_all_the_same() {
        let d = dir("refused");
        assert!(write(&d, &r("0.5.0-beta.10", 1_000_000)));
        assert_eq!(take(&d, "0.5.0-beta.11", 1_000_000 + FOR_MS), None, "expired");
        assert!(!file(&d).exists(), "and gone");
        assert!(write(&d, &r("0.5.0-beta.10", 1_000_000)));
        assert_eq!(take(&d, "0.5.0-beta.10", 1_001_000), None, "the same version: a restart, not an update");
        assert!(!file(&d).exists(), "and gone");
        // An older version (gone back to) counts as much as a newer one; a time to come doesn't.
        assert!(usable(&r("0.5.0-beta.11", 1_000_000), "0.5.0-beta.10", 1_000_001));
        assert!(!usable(&r("0.5.0-beta.11", 1_000_000), "0.5.0-beta.10", 999_000));
        assert!(usable(&r("0.5.0-beta.10", 1_000_000), "0.5.0-beta.11", 1_000_000 + FOR_MS - 1));
        let _ = std::fs::remove_dir_all(&d);
    }
}
