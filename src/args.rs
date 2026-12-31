//! The command line noobify acts on.
//!
//! A public build hears only what Windows and noobify itself pass it: `--open <link>`
//! (a noobify:// link), `--discord` (Discord's Join) and `--apply-update` (the updater's
//! hand-off). Everything else on the command line (`--offscreen`, `--pretend-limit`,
//! `--find`, the probes…) is a developer switch, heard only by a build made with the
//! `dev` feature, so nobody can steer a released noobify with one.

use std::sync::OnceLock;

/// The switches a public build keeps, with how many values follow each.
const PUBLIC: &[(&str, usize)] = &[("--open", 1), ("--discord", 0), ("--apply-update", 0)];

/// The app's switches for a copy of the tests that runs the app itself.
#[cfg(test)]
pub const TEST_ARGS: &str = "NOOBIFY_TEST_ARGS";

/// The command line, the program's own path first, as `std::env::args` gives it.
pub fn all() -> std::vec::IntoIter<String> {
    static ARGS: OnceLock<Vec<String>> = OnceLock::new();
    // (The sweep's copies of the tests run the app itself, with its switches: see
    // `views::sweep`; § is a space within one.)
    #[cfg(test)]
    if let Ok(line) = std::env::var(TEST_ARGS) {
        return ARGS.get_or_init(|| std::iter::once("noobify".to_owned()).chain(line.split_whitespace().map(|word| word.replace('§', " "))).collect()).clone().into_iter();
    }
    ARGS.get_or_init(|| heard(std::env::args().collect(), cfg!(feature = "dev"))).clone().into_iter()
}

/// A developer setting from the environment (`NOOBIFY_RELAY`, `NOOBIFY_DEMO_ART`…):
/// none in a public build, whatever the environment holds.
pub fn var_os(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|_| cfg!(feature = "dev"))
}

/// `var_os`, as text.
pub fn var(name: &str) -> Option<String> {
    var_os(name)?.into_string().ok()
}

/// Whether a test run's sound is let out to the speakers (a test run is silent, see
/// `output::silenced`): only in a build a test drives (`--features e2e`, which no
/// release is built with), and only when the test says so, `NOOBIFY_E2E_AUDIBLE=1`,
/// to measure what comes out of a virtual device. Read once: the speakers ask each time
/// they are fed.
#[cfg(feature = "e2e")]
pub fn audible() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asks_audible(var("NOOBIFY_E2E_AUDIBLE").as_deref()))
}

/// A build no test drives is never told to: whatever the environment holds, there is
/// nothing here that reads it.
#[cfg(not(feature = "e2e"))]
pub const fn audible() -> bool {
    false
}

/// Whether `NOOBIFY_E2E_AUDIBLE`, as set (or not), asks for sound: `1` alone does.
#[cfg(feature = "e2e")]
fn asks_audible(set: Option<&str>) -> bool {
    set == Some("1")
}

/// Whether this test run's Home asks nothing online (`--no-home-fetch`): Home is the
/// page noobify starts on, so every start loads it, and its rows, covers and crates ask
/// YouTube before the page a test asked for (`--page liked`) is opened. A `--net` run
/// with a small `--net-budget` would spend it there, and have none left for the song it
/// is to play. Only in a build a test drives (`--features e2e`), and only in a test run
/// (`--offscreen`). Read once: Home asks each time it is loaded.
#[cfg(feature = "e2e")]
pub fn no_home_fetch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asks_no_home_fetch(&all().collect::<Vec<_>>()))
}

/// A build no test drives always loads its Home: whatever the command line holds, there
/// is nothing here that reads it.
#[cfg(not(feature = "e2e"))]
pub const fn no_home_fetch() -> bool {
    false
}

/// Whether the command line `args` (the program's path first) asks for a Home that asks
/// nothing online: `--no-home-fetch`, in a test run (`--offscreen`).
#[cfg(feature = "e2e")]
fn asks_no_home_fetch(args: &[String]) -> bool {
    let said = |switch: &str| args.iter().skip(1).any(|a| a == switch);
    said("--no-home-fetch") && said("--offscreen")
}

/// What of `args` noobify acts on: all of it in a developer build, else only the
/// public switches and their values.
fn heard(args: Vec<String>, dev: bool) -> Vec<String> {
    if dev {
        return args;
    }
    let mut kept = Vec::new();
    let mut it = args.into_iter();
    kept.extend(it.next());
    while let Some(a) = it.next() {
        if let Some(&(_, values)) = PUBLIC.iter().find(|(name, _)| *name == a) {
            kept.push(a);
            kept.extend(it.by_ref().take(values));
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_public_build_hears_only_links_discord_and_the_updater() {
        let line = v(&["noobify.exe", "--offscreen", "--pretend-limit", "youtube=30", "--open", "noobify://along?d=x", "--find", "song", "--discord", "--apply-update"]);
        assert_eq!(heard(line.clone(), false), v(&["noobify.exe", "--open", "noobify://along?d=x", "--discord", "--apply-update"]));
        assert_eq!(heard(line.clone(), true), line);
    }

    /// A build no test drives can't be made audible in a test run: `audible` is a
    /// constant there, with no environment read behind it.
    #[cfg(not(feature = "e2e"))]
    #[test]
    fn a_build_no_test_drives_is_never_audible() {
        const NEVER: bool = audible();
        assert!(!NEVER);
    }

    /// In a build a test drives, only `NOOBIFY_E2E_AUDIBLE=1` asks for sound: unset, it
    /// is silent as before, and nothing else set there counts.
    #[cfg(feature = "e2e")]
    #[test]
    fn a_test_run_is_audible_only_when_told_so_with_1() {
        assert!(!asks_audible(None));
        for other in ["", "0", "true", "yes", "on", " 1", "1 ", "11"] {
            assert!(!asks_audible(Some(other)), "{other:?}");
        }
        assert!(asks_audible(Some("1")));
    }

    /// A build no test drives can't be told to leave its Home unloaded: `no_home_fetch`
    /// is a constant there, with no command line read behind it.
    #[cfg(not(feature = "e2e"))]
    #[test]
    fn a_build_no_test_drives_always_loads_its_home() {
        const NEVER: bool = no_home_fetch();
        assert!(!NEVER);
    }

    /// In a build a test drives, Home is loaded as ever unless a test run is told
    /// `--no-home-fetch`: the switch left out, misspelt, or said outside a test run
    /// (no `--offscreen`) changes nothing.
    #[cfg(feature = "e2e")]
    #[test]
    fn a_test_run_s_home_asks_nothing_only_when_told_no_home_fetch() {
        for loads in [
            &["noobify.exe"][..],
            &["noobify.exe", "--offscreen"],
            &["noobify.exe", "--offscreen", "--net", "--net-budget", "10", "--page", "liked"],
            &["noobify.exe", "--no-home-fetch"],
            &["noobify.exe", "--offscreen", "--no-home-fetches"],
            &["noobify.exe", "--offscreen", "--home-fetch"],
            &["--no-home-fetch", "--offscreen"],
        ] {
            assert!(!asks_no_home_fetch(&v(loads)), "{loads:?}");
        }
        for quiet in [
            &["noobify.exe", "--offscreen", "--no-home-fetch"][..],
            &["noobify.exe", "--no-home-fetch", "--offscreen"],
            &["noobify.exe", "--offscreen", "--net", "--net-budget", "10", "--page", "liked", "--no-home-fetch"],
        ] {
            assert!(asks_no_home_fetch(&v(quiet)), "{quiet:?}");
        }
    }

    /// A public build never hears the switch at all (see `heard`): it is dropped from
    /// the command line before anything reads it.
    #[test]
    fn a_public_build_never_hears_no_home_fetch() {
        assert_eq!(heard(v(&["noobify.exe", "--offscreen", "--no-home-fetch", "--discord"]), false), v(&["noobify.exe", "--discord"]));
    }
}
