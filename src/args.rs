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

/// The command line, the program's own path first, as `std::env::args` gives it.
pub fn all() -> std::vec::IntoIter<String> {
    static ARGS: OnceLock<Vec<String>> = OnceLock::new();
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
}
