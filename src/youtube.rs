//! YouTube support, through the `yt-dlp` and `ffmpeg` programs installed on this PC.
//! Videos become ordinary `Track`s whose uri is `youtube:<video id>`.

use crate::api::{Card, Track};
use crate::config;
use serde_json::Value;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// YouTube Music's "Songs" read for matching: removable on its own (see its file).
mod ytm_songs;
// The artist's own uploads before the catalogue's.
mod official;
// Where a song's sound is, known before it is played.
pub(crate) mod address;
pub(crate) mod browse;
pub mod health;
// What is got ready while the listener chooses a version.
pub(crate) mod picker;
mod quick;
mod spare;
mod takes;
pub use takes::{Take, choose_take, demo as offer_demo, take_offered, take_playing};
use takes::offer_take;
// The matcher's golden corpus (tests only).
#[cfg(test)]
mod matcher_golden;
// What the matcher chooses today, for docs/song-match-forensic-audit.md (tests only).
#[cfg(test)]
mod match_audit;
// Explicit songs against their cleaned-up copies (tests only).
#[cfg(test)]
mod explicit_golden;
// How soon another version is heard, run by hand (tests only).
#[cfg(test)]
mod switch_bench;
// How long a click waits for its sound, timed by hand (tests only).
#[cfg(test)]
mod play_bench;

/// Why yt-dlp did not start, in terms of the copy of noobify this is.
fn missing() -> String {
    if !cfg!(windows) {
        // (macOS, Linux: no .exe, no winget.)
        if own_tools().is_some() {
            "yt-dlp is missing from the tools that came with noobify. Get noobify again, or install yt-dlp yourself (then restart noobify)."
        } else {
            "YouTube needs yt-dlp. Install it (on a Mac: brew install yt-dlp; on Linux: from your distribution, or pipx install yt-dlp), then restart noobify."
        }
    } else if own_tools().is_some() {
        "yt-dlp.exe is missing from noobify's tools folder. Antivirus software sometimes removes it: restore or allow it there, or unzip noobify again."
    } else if std::env::current_exe().is_ok_and(|exe| exe.with_file_name("LICENSES.txt").exists()) {
        // (A copy made for other people, which that file comes with, had the folder.)
        "The tools folder that came with noobify is missing. It has to stay next to noobify.exe: unzip noobify again and keep the folder together."
    } else {
        "YouTube needs yt-dlp. Install it with: winget install yt-dlp.yt-dlp (then restart noobify)"
    }
    .to_owned()
}

/// The tools that come with noobify (yt-dlp, ffmpeg, Deno): a `tools` folder beside
/// the program, where the installer puts them. Empty when there is none.
fn own_tools() -> Option<std::path::PathBuf> {
    static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| own_tools_of(&std::env::current_exe().ok()?)).clone()
}

/// The `tools` folder that goes with the program at `exe`: beside it, or, in a macOS
/// app (`Noobify.app/Contents/MacOS/noobify`), in the app's `Contents/Resources`.
///
/// Looked for where the program was started from, and then (macOS, Linux) where it
/// really is: started through a link to it (`/usr/local/bin/noobify`, leading into the
/// app or the folder it was unpacked in), macOS says where the link is, and the tools
/// are not beside that.
fn own_tools_of(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let real = if cfg!(unix) { std::fs::canonicalize(exe).ok().filter(|real| real != exe) } else { None };
    std::iter::once(exe).chain(real.as_deref()).find_map(tools_beside)
}

/// The `tools` folder beside the program at `exe` just as that path is written.
fn tools_beside(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    let beside = exe.parent()?;
    let mut places = vec![beside.join("tools")];
    if cfg!(target_os = "macos") && beside.ends_with("Contents/MacOS") {
        places.extend(beside.parent().map(|contents| contents.join("Resources").join("tools")));
    }
    places.into_iter().find(|d| d.is_dir())
}

#[cfg(all(test, unix))]
mod own_tools_tests {
    use super::own_tools_of;

    /// noobify started through a link to it finds the tools it came with: they are
    /// beside the program itself, not beside the link (macOS says where the link is).
    #[test]
    fn the_tools_are_found_through_a_link_to_the_program() {
        let root = crate::store::test_run().join("tools-through-a-link");
        let _ = std::fs::remove_dir_all(&root);
        let (folder, bin) = (root.join("opt").join("noobify"), root.join("bin"));
        std::fs::create_dir_all(folder.join("tools")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(folder.join("noobify"), b"x").unwrap();
        std::os::unix::fs::symlink(folder.join("noobify"), bin.join("noobify")).unwrap();
        let real = std::fs::canonicalize(&folder).unwrap();
        // Started where it is: beside it, as before.
        assert_eq!(own_tools_of(&folder.join("noobify")), Some(folder.join("tools")));
        // Started through the link: where the program really is.
        assert_eq!(own_tools_of(&bin.join("noobify")), Some(real.join("tools")));
        // Tools beside the link itself still come first, as they did.
        std::fs::create_dir_all(bin.join("tools")).unwrap();
        assert_eq!(own_tools_of(&bin.join("noobify")), Some(bin.join("tools")));
        // None anywhere, and a program that isn't there: none.
        std::fs::remove_dir_all(bin.join("tools")).unwrap();
        std::fs::remove_dir_all(folder.join("tools")).unwrap();
        assert_eq!(own_tools_of(&bin.join("noobify")), None);
        assert_eq!(own_tools_of(&root.join("nowhere").join("noobify")), None);
        // A macOS app, started through a link into it: the tools in its Resources.
        #[cfg(target_os = "macos")]
        {
            let contents = root.join("Noobify.app").join("Contents");
            std::fs::create_dir_all(contents.join("MacOS")).unwrap();
            std::fs::create_dir_all(contents.join("Resources").join("tools")).unwrap();
            std::fs::write(contents.join("MacOS").join("noobify"), b"x").unwrap();
            std::os::unix::fs::symlink(contents.join("MacOS").join("noobify"), bin.join("noobify-app")).unwrap();
            assert_eq!(own_tools_of(&bin.join("noobify-app")), Some(std::fs::canonicalize(&contents).unwrap().join("Resources").join("tools")));
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// Whether a tools folder is inside a macOS app, which is signed as a whole.
#[cfg_attr(not(unix), allow(dead_code))]
fn in_app(tools: &std::path::Path) -> bool {
    tools.ends_with("Contents/Resources/tools")
}

/// Whether the tools folder that came with noobify can't be changed where it is (macOS,
/// Linux): inside a macOS app, or where this account may not write (installed for
/// everyone, under `/opt` or `/usr`). Never on Windows, where it is this person's own.
fn fixed(tools: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let writable = std::ffi::CString::new(tools.as_os_str().as_bytes()).is_ok_and(|name| unsafe { libc::access(name.as_ptr(), libc::W_OK) } == 0);
        return (cfg!(target_os = "macos") && in_app(tools)) || !writable;
    }
    #[cfg(not(unix))]
    {
        let _ = tools;
        false
    }
}

/// Where noobify keeps a yt-dlp of its own that it can keep current, when the one it
/// came with can't be changed where it is (`fixed`): `tools` in the settings folder.
/// YouTube changes often, and a yt-dlp a few weeks old stops working; ffmpeg and Deno
/// do not age so, and stay where they came.
fn kept_tools() -> std::path::PathBuf {
    config::dir().join("tools")
}

/// The file beside the yt-dlp kept in `kept_tools` that says it is the newer: which
/// yt-dlp noobify came with when that was found out, and which one is kept (`mark`).
const KEPT_NEWER: &str = "yt-dlp.newer";

/// Which file this is, to tell whether it has been changed since: its size and when it
/// was written. (Compared for being the same, never for which is later: a yt-dlp that
/// came with a newer noobify may well have been written earlier than the one kept.)
fn mark(file: &std::path::Path) -> Option<String> {
    let meta = std::fs::metadata(file).ok()?;
    let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{} {}", meta.len(), at.as_nanos()))
}

/// What `KEPT_NEWER` says while the kept yt-dlp `to` is known to be newer than `came`.
fn newer_note(came: &std::path::Path, to: &std::path::Path) -> Option<String> {
    Some(format!("{}\n{}\n", mark(came)?, mark(to)?))
}

/// Whether the yt-dlp kept in `kept` is the one to use, rather than `came` (the one
/// noobify came with): it can be started, and it was found to be a newer yt-dlp than
/// this very `came` (by what each says its version is, see `settle_kept` and
/// `refreshed`). One kept from before a newer noobify brought another `came` is not,
/// until it is looked at again: it used to be, for good, whenever its file was the
/// later written, which a copy made today always is. With no `came` left at all, the
/// kept one is all there is.
fn kept_is_newer(came: &std::path::Path, kept: &std::path::Path) -> bool {
    let to = kept.join(exe_name("yt-dlp"));
    if !runnable(&to) {
        return false;
    }
    if !came.exists() {
        return true;
    }
    newer_note(came, &to).is_some_and(|note| std::fs::read_to_string(kept.join(KEPT_NEWER)).is_ok_and(|said| said == note))
}

/// What a yt-dlp says its version is ("2026.03.17", a nightly's "2026.03.17.232108"),
/// as numbers to compare.
fn version(said: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = said.trim().split('.').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| parts.len() >= 3)
}

/// Asks the yt-dlp at `exe` its version: it is started, and asks no one.
fn version_of(exe: &std::path::Path) -> Option<Vec<u32>> {
    let out = crate::procs::output_within(dressed(Command::new(exe)).arg("--version"), Duration::from_secs(60)).ok()?;
    out.status.success().then(|| version(&String::from_utf8_lossy(&out.stdout))).flatten()
}

/// Looks at a kept yt-dlp nothing is known of (`kept_is_newer` does not hold: a newer
/// noobify brought another `came`, or it was kept by a noobify from before this):
/// newer than `came` by what both say (`version_of`), it is the one used from here on;
/// otherwise it goes, and `came` is used. Asks no one, so it is done offline too.
fn settle_kept(came: &std::path::Path, kept: &std::path::Path, version_of: &dyn Fn(&std::path::Path) -> Option<Vec<u32>>) {
    let to = kept.join(exe_name("yt-dlp"));
    if !to.exists() || !came.exists() || kept_is_newer(came, kept) {
        return;
    }
    let newer = runnable(&to) && version_of(&to).zip(version_of(came)).is_some_and(|(kept, came)| kept > came);
    crate::trace(&format!("tools: the yt-dlp kept in {} is {} the one noobify came with", kept.display(), if newer { "newer than" } else { "no newer than" }));
    match newer_note(came, &to).filter(|_| newer) {
        Some(note) => drop(crate::config::save(kept.join(KEPT_NEWER), note)),
        None => {
            let _ = std::fs::remove_file(kept.join(KEPT_NEWER));
            let _ = std::fs::remove_file(&to);
        }
    }
}

/// `from`'s bytes as the file `to`, its owner's to run: none of what the system noted
/// about the app it came in comes along.
fn put(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let bytes = std::fs::read(from)?;
    std::fs::write(to, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Brings the yt-dlp noobify keeps for itself up to date, where the one it came with
/// (`came`) can't be changed: a copy of the one in use is made aside (`kept`/new),
/// `update` has that copy update itself, and only once it has, and says it is newer
/// than `came`, does it take the kept one's place. (It was copied into place first,
/// before anything was known to have worked.) Whether `update` managed.
fn refreshed(came: &std::path::Path, kept: &std::path::Path, version_of: &dyn Fn(&std::path::Path) -> Option<Vec<u32>>, update: &dyn Fn(&std::path::Path) -> bool) -> std::io::Result<bool> {
    let to = kept.join(exe_name("yt-dlp"));
    let aside = kept.join("new");
    let _ = std::fs::remove_dir_all(&aside);
    let done = (|| {
        std::fs::create_dir_all(&aside)?;
        let staged = aside.join(exe_name("yt-dlp"));
        put(if kept_is_newer(came, kept) { &to } else { came }, &staged)?;
        if !update(&staged) {
            return Ok(false);
        }
        if runnable(&staged) && version_of(&staged).zip(version_of(came)).is_some_and(|(new, came)| new > came) {
            // (The note first gone: between the two steps nothing says a file it does
            // not describe is the newer.)
            let _ = std::fs::remove_file(kept.join(KEPT_NEWER));
            std::fs::rename(&staged, &to)?;
            crate::config::save(kept.join(KEPT_NEWER), newer_note(came, &to).unwrap_or_default())?;
        }
        Ok(true)
    })();
    let _ = std::fs::remove_dir_all(&aside);
    done
}

/// The folders noobify's own tools are in, the first looked in first: the yt-dlp it
/// keeps current itself (when that is the newer: `kept_is_newer`), then the folder it
/// came with.
fn own_dirs() -> Vec<std::path::PathBuf> {
    let Some(own) = own_tools() else { return Vec::new() };
    let kept = Some(kept_tools()).filter(|kept| kept_is_newer(&own.join(exe_name("yt-dlp")), kept));
    kept.into_iter().chain([own]).collect()
}

/// Where helpers people installed themselves usually are on macOS and Linux, looked in
/// after `PATH`: an app opened from the Finder or a desktop's menu is given a short
/// `PATH`, without Homebrew's folders or the person's own. None on Windows (see
/// `winget_dirs` for there).
fn usual_dirs() -> Vec<std::path::PathBuf> {
    static DIRS: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIRS.get_or_init(|| {
        if cfg!(windows) {
            return Vec::new();
        }
        let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(std::path::PathBuf::from);
        let mut dirs: Vec<std::path::PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin"].iter().map(std::path::PathBuf::from).collect();
        dirs.extend(home.map(|h| h.join(".local").join("bin")));
        dirs.retain(|d| d.is_dir());
        dirs
    })
    .clone()
}

/// The folders of `PATH`.
fn path_dirs() -> Vec<std::path::PathBuf> {
    std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default()
}

/// Whether the file at `exe` is one to start: a file, and on macOS and Linux one marked
/// as a program for someone. One there but not marked so (0644: unpacked or copied
/// without its marks) was taken for the tool, would not start ("permission denied"),
/// and kept the good one after it from ever being tried. (Windows has no such mark.)
fn runnable(exe: &std::path::Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(exe).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    exe.is_file()
}

/// `name` in the first of `dirs` it can be started from (see `runnable`). `strict` is
/// Windows' way for the folders after noobify's own: a file. Its own there are taken
/// when anything of the name exists, as they always were.
fn found_in<'a>(dirs: impl IntoIterator<Item = &'a std::path::PathBuf>, name: &str, strict: bool) -> Option<std::path::PathBuf> {
    let exe = exe_name(name);
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| if cfg!(unix) || strict { runnable(p) } else { p.exists() })
}

fn exe_name(name: &str) -> String {
    if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() }
}

/// Keeps the yt-dlp that came with noobify current: YouTube changes often, and a copy
/// a few weeks old stops working. Asked at most every three days, in the background.
/// A copy the user installed themselves (winget, PATH) is theirs to update.
/// Called once `net` knows whether noobify works offline (see `net::start`): before,
/// it asked GitHub on a start that was to stay off the internet.
pub fn keep_current() {
    // (Not in a test run: it would start yt-dlp, and ask GitHub; a test asks no one.)
    if crate::net::sealed() || crate::offscreen() {
        return;
    }
    let Some((fixed, came)) = own_tools().zip(came_with()).map(|(d, exe)| (fixed(&d), exe)).filter(|(_, exe)| if cfg!(unix) { runnable(exe) } else { exe.exists() }) else { return };
    let stamp = config::dir().join("tools-checked");
    let recent = std::fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < Duration::from_secs(3 * 86_400));
    // (Where it came can be changed, there is nothing to do but ask; offline, nothing.)
    let kept = kept_tools().join(exe_name("yt-dlp")).exists();
    if !fixed && !kept && (recent || !crate::net::up()) {
        return;
    }
    crate::pool::spawn(move || {
        // (Not where it came when that can't be changed: inside a macOS app, writing
        // breaks the seal the app was signed with. There a copy in the settings folder
        // is the one kept current, and the one used while it is the newer: which is
        // looked at first, offline too, since a newer noobify may have brought a newer
        // one than the one kept.)
        if fixed || kept {
            settle_kept(&came, &kept_tools(), &version_of);
        }
        if recent || !crate::net::up() {
            return;
        }
        // (One kept aside is in use where the one it came with can be changed too, once
        // YouTube's bot check had a newer one looked for: see `health`.)
        let done = if fixed || kept_is_newer(&came, &kept_tools()) {
            made_anew(&came)
        } else {
            updated(tool("yt-dlp"), &came)
        };
        if done {
            let _ = crate::config::save(&stamp, b"");
        }
    });
}

/// The yt-dlp noobify came with.
fn came_with() -> Option<std::path::PathBuf> {
    own_tools().map(|d| d.join(exe_name("yt-dlp")))
}

/// The version of the yt-dlp `tool` starts.
fn in_use() -> Option<Vec<u32>> {
    // (Looked for where `tool` looks, in its order.)
    let dirs: Vec<std::path::PathBuf> = own_dirs().into_iter().chain(winget_dirs()).chain(path_dirs()).chain(usual_dirs()).collect();
    version_of(&found_in(&dirs, "yt-dlp", true)?)
}

/// Has a copy of the yt-dlp at `came` brought up to date and kept (see `refreshed`);
/// whether what is kept is now as new as there is.
fn made_anew(came: &std::path::Path) -> bool {
    refreshed(came, &kept_tools(), &version_of, &|staged| updated(dressed(Command::new(staged)), staged)).unwrap_or_else(|e| {
        crate::trace(&format!("tools: yt-dlp could not be kept in {} ({e})", kept_tools().display()));
        false
    })
}

/// Has the yt-dlp at `exe` (`cmd` starts it) bring itself up to date; whether it managed.
/// Within a limit, generous for a slow connection: an update that hangs (a download that
/// stopped sending) is ended rather than left holding yt-dlp for the session. yt-dlp
/// swaps itself for the new copy only once that is whole.
fn updated(mut cmd: Command, exe: &std::path::Path) -> bool {
    match crate::procs::output_within(cmd.args(["--ignore-config", "--no-plugin-dirs", "-U", "--no-warnings"]), Duration::from_secs(300)) {
        Ok(out) if out.status.success() => {
            crate::trace(&format!("tools: {}", String::from_utf8_lossy(&out.stdout).lines().last().unwrap_or_default()));
            true
        }
        // Left for the next start: no connection, or the file was in use.
        Ok(out) => {
            crate::trace(&format!("tools: yt-dlp could not update itself: {}", String::from_utf8_lossy(&out.stderr).lines().last().unwrap_or_default()));
            false
        }
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            crate::trace(&format!("tools: yt-dlp's update was stopped: it {e}"));
            false
        }
        Err(e) => {
            crate::trace(&format!("tools: {} did not start: {e}", exe.display()));
            false
        }
    }
}

pub fn tool(name: &str) -> Command {
    // First the tools that came with noobify. Then winget's: it adds its programs to
    // PATH, but only for apps started afterwards, so its package folders are looked in
    // too (yt-dlp also wants Deno from there). Last, whatever is on PATH.
    let mut dirs: Vec<std::path::PathBuf> = own_dirs();
    dirs.extend(winget_dirs());
    // (macOS, Linux: then where people usually install them, when `PATH` has none.)
    let later = usual_dirs();
    let elsewhere = || found_in(path_dirs().iter().chain(&later), name, true);
    let found = found_in(&dirs, name, false).or_else(|| if later.is_empty() { None } else { elsewhere() });
    let mut c = match found {
        Some(exe) => Command::new(exe),
        None => Command::new(name),
    };
    if !dirs.is_empty() || !later.is_empty() {
        let mut path: Vec<std::path::PathBuf> = dirs;
        path.extend(path_dirs());
        path.extend(later);
        if let Ok(joined) = std::env::join_paths(path) {
            c.env("PATH", joined);
        }
    }
    dressed(c)
}

/// Whether a helper program is here to be run (looked for where `tool` looks).
fn have(name: &str) -> bool {
    if cfg!(test) {
        return true;
    }
    let mut dirs: Vec<std::path::PathBuf> = own_dirs();
    dirs.extend(winget_dirs());
    found_in(&dirs, name, false).is_some() || found_in(path_dirs().iter().chain(&usual_dirs()), name, true).is_some()
}

/// A helper as noobify starts them all: nothing to read, no window of its own.
fn dressed(mut c: Command) -> Command {
    c.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // no console window
    }
    // (macOS, Linux: a group of its own, so ending it ends what it started too.)
    crate::procs::grouped(&mut c);
    c
}

/// Whether helper `name` (e.g. `"ffmpeg"`) can be found in noobify's own tools folder,
/// WinGet packages, or `PATH`, without spawning any subprocess.
pub fn has_tool(name: &str) -> bool {
    let mut dirs: Vec<std::path::PathBuf> = own_dirs();
    dirs.extend(winget_dirs());
    dirs.extend(path_dirs());
    dirs.extend(usual_dirs());
    found_in(&dirs, name, true).is_some()
}

fn winget_dirs() -> Vec<std::path::PathBuf> {
    static DIRS: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();
    DIRS.get_or_init(|| {
        let Some(local) = std::env::var_os("LOCALAPPDATA") else { return Vec::new() };
        let packages = std::path::PathBuf::from(local).join("Microsoft").join("WinGet").join("Packages");
        std::fs::read_dir(packages)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| {
                let name = e.file_name().to_string_lossy().to_lowercase();
                name.starts_with("yt-dlp.yt-dlp") || name.starts_with("denoland.deno")
            })
            .map(|e| e.path())
            .collect()
    })
    .clone()
}

/// Whether `text` is a YouTube or SoundCloud link, read as a URL is: `http://` or
/// `https://` (so nothing handed on to yt-dlp from it can read as one of its options),
/// no name or password before the host, and the host YouTube's or SoundCloud's own, not
/// a page elsewhere that only names them (`https://evil.com/?youtube.com/`).
pub fn is_link(text: &str) -> bool {
    let Ok(uri) = text.parse::<::http::Uri>() else { return false };
    if !matches!(uri.scheme_str(), Some("https" | "http")) {
        return false;
    }
    let Some(auth) = uri.authority().filter(|a| !a.as_str().contains('@')) else { return false };
    let host = auth.host().to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    host == "youtu.be" || ["youtube.com", "soundcloud.com"].iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|sub| sub.ends_with('.')))
}

/// Whether a link (see `is_link`) is SoundCloud's rather than YouTube's: a set, a
/// track, a profile, a phone's short link. What its page is said to be from.
pub fn is_sound_link(text: &str) -> bool {
    let host = text.parse::<::http::Uri>().ok().and_then(|uri| uri.host().map(|h| h.trim_end_matches('.').to_ascii_lowercase()));
    is_link(text) && host.is_some_and(|h| h == "soundcloud.com" || h.ends_with(".soundcloud.com"))
}

/// Whether this is a YouTube channel's own id, by what it is made of: it goes into the
/// addresses the channel is asked for at.
pub(crate) fn is_channel_id(id: &str) -> bool {
    id.len() > 2 && id.starts_with("UC") && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

/// The channel or profile a link is the page of, as `channel_page` takes it: a YouTube
/// channel's (`/@handle`, `/channel/UC…`, `/c/name`, `/user/name`, with or without one
/// of its tabs) or a SoundCloud profile's (`soundcloud.com/name`, or its tracks). None
/// for anything else: a video, a playlist or a set, a search, a short link, or one of
/// SoundCloud's own pages, which open as they always did.
pub fn channel_at(text: &str) -> Option<String> {
    if !is_link(text) {
        return None;
    }
    let uri = text.parse::<::http::Uri>().ok()?;
    let host = uri.host()?.to_ascii_lowercase();
    let host = host.trim_end_matches('.');
    let parts: Vec<&str> = uri.path().split('/').filter(|p| !p.is_empty()).collect();
    // (Not music.youtube.com: a channel there is often a Topic channel, with releases
    // and no uploads to list, and opens as it did.)
    if matches!(host, "youtube.com" | "www.youtube.com" | "m.youtube.com") {
        // (A link with a playlist in it is that playlist's, wherever it points.)
        if uri.query().is_some_and(|q| q.split('&').any(|kv| kv.starts_with("list="))) {
            return None;
        }
        const TABS: [&str; 9] = ["videos", "featured", "shorts", "streams", "releases", "playlists", "community", "about", "podcasts"];
        let tab = |rest: &[&str]| rest.is_empty() || (rest.len() == 1 && TABS.contains(&rest[0].to_ascii_lowercase().as_str()));
        return match parts.as_slice() {
            [at, rest @ ..] if at.len() > 1 && at.starts_with('@') && tab(rest) => Some(format!("https://www.youtube.com/{at}")),
            ["channel", id, rest @ ..] if is_channel_id(id) && tab(rest) => Some(format!("https://www.youtube.com/channel/{id}")),
            [kind @ ("c" | "user"), name, rest @ ..] if tab(rest) => Some(format!("https://www.youtube.com/{kind}/{name}")),
            _ => None,
        };
    }
    if matches!(host, "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com") {
        // SoundCloud's own pages, which are nobody's profile.
        const OWN: [&str; 22] = ["discover", "search", "stream", "you", "upload", "charts", "settings", "pages", "terms-of-use", "people", "tags", "popular", "signin", "messages", "notifications", "feed", "jobs", "imprint", "stations", "mobile", "pro", "library"];
        return match parts.as_slice() {
            [name] | [name, "tracks" | "popular-tracks"] if !OWN.contains(&name.to_ascii_lowercase().as_str()) => Some(format!("https://soundcloud.com/{}", name.to_ascii_lowercase())),
            _ => None,
        };
    }
    None
}

/// The page of a channel or profile, read as an address is and written one way: only
/// ever YouTube's or SoundCloud's own (see `channel_at`), whoever said it. Nothing else
/// is asked for a channel's page, kept as one, or handed to yt-dlp as one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelLink(String);

impl ChannelLink {
    pub fn of(text: &str) -> Option<ChannelLink> {
        channel_at(text).map(ChannelLink)
    }

    fn is_sound(&self) -> bool {
        is_sound_link(&self.0)
    }
}

impl std::fmt::Display for ChannelLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether this song plays from the song bank: a YouTube video (`youtube:<id>`) or a
/// SoundCloud track (`soundcloud:<id>`). Both go through everything here the same way;
/// with the `youtube:` taken off, a SoundCloud id still says `soundcloud:` in front, and
/// that is how the two are told apart further down.
pub fn is_track(uri: &str) -> bool {
    is_video(uri) || is_sound(uri) || is_record(uri)
}

/// A song known as a record, not as an upload: from the open catalogue (`deezer:`) or
/// from Discogs (`discogs:`). Who made it and what it is called are known for sure,
/// and its audio is matched by them.
pub fn is_record(uri: &str) -> bool {
    crate::catalog::is_found(uri) || crate::discogs::is_found(uri)
}

/// A YouTube video: only these have chapters, captions, a mix and a picture.
pub fn is_video(uri: &str) -> bool {
    uri.starts_with("youtube:")
}

/// A SoundCloud track.
pub fn is_sound(uri: &str) -> bool {
    uri.starts_with("soundcloud:")
}

fn watch_url(id: &str) -> String {
    match id.strip_prefix("soundcloud:") {
        Some(id) => format!("https://api.soundcloud.com/tracks/{id}"),
        None => format!("https://www.youtube.com/watch?v={id}"),
    }
}

/// The page to open for a saved or listed video.
pub fn link(track: &Track) -> String {
    watch_url(track.uri.trim_start_matches("youtube:"))
}

fn run(cmd: &mut Command) -> Result<Vec<u8>, String> {
    // (Never waited on for good: YouTube now and then holds a request open unanswered.)
    let out = crate::procs::output_within(cmd, Duration::from_secs(30)).map_err(|e| if e.kind() == std::io::ErrorKind::TimedOut { "YouTube took too long to answer".to_owned() } else { missing() })?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("yt-dlp failed").to_owned())
}

/// Metadata only: never downloads media. `kind` is what is asked of YouTube, as
/// `asked` counts it: "page" for one video's own page, "search" for a search or a
/// list (a playlist, a channel, a mix), which are lookups. (Nothing is counted for
/// SoundCloud's.)
///
/// `opts` are yt-dlp's options; `target` (a link or a search) goes after `--`, so
/// whatever it says is never read as an option.
fn dump(kind: &'static str, opts: &[&str], target: &str) -> Result<Value, String> {
    let sound = is_sound_link(target) || target.starts_with("scsearch");
    // (Whatever a listing or a link said, only these two are ever asked.)
    if !sound && !is_link(target) && !target.starts_with("ytsearch") {
        return Err("That link is not YouTube's or SoundCloud's".to_owned());
    }
    // (A search or a list is only read; a video's own page is the player's.)
    let of = if sound { &crate::limits::SOUNDCLOUD } else if kind == "search" { &crate::limits::YOUTUBE_BROWSE } else { &crate::limits::YOUTUBE_MEDIA };
    let pass = of.gate().map_err(|no| no.to_string())?;
    let account = if sound { sound_auth() } else { SoundAuth(None) };
    if !sound {
        asked(kind);
    }
    let out = run(yt_dlp(&pass).args(["-J", "--flat-playlist", "--no-warnings"]).args(account.args()).args(opts).arg("--").arg(target)).inspect_err(|e| {
        // What YouTube says to a page, a search or a list counts as much as what it
        // says to a download: a refusal of this computer closes the gate.
        if let Some(id) = e.split_once("[youtube] ").and_then(|(_, rest)| rest.split_once(':')).map(|(id, _)| id.trim()) {
            saw_error(&pass, id, e);
        } else if e.contains("HTTP Error 429") || e.contains("Too Many Requests") {
            // (A search's or a list's, "[youtube:search]", "[youtube:tab]": no video's
            // id to go by, and as much a refusal of this computer.)
            pass.refused(None);
        }
        crate::limits::flight::came(crate::limits::flight::Outcome::Failed);
    })?;
    crate::limits::flight::came(crate::limits::flight::Outcome::Came);
    serde_json::from_slice(&out).map_err(|e| e.to_string())
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

fn channel(v: &Value) -> String {
    text(v.get("channel").filter(|c| c.is_string()).unwrap_or(&v["uploader"]))
}

/// The page of whoever put an upload up, as yt-dlp names it: a YouTube channel by its
/// id (its handle can change, and often isn't its name), a SoundCloud profile by its
/// link. Empty when the listing doesn't say.
fn channel_link(v: &Value) -> String {
    if let Some(by_id) = v["channel_id"].as_str().filter(|id| id.starts_with("UC")).and_then(|id| ChannelLink::of(&format!("https://www.youtube.com/channel/{id}"))) {
        return by_id.to_string();
    }
    [&v["channel_url"], &v["uploader_url"]].iter().filter_map(|u| u.as_str()).find_map(ChannelLink::of).map(|c| c.to_string()).unwrap_or_default()
}

fn thumb(id: &str) -> Option<String> {
    Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"))
}

/// A SoundCloud track as yt-dlp describes it. None for one that only offers a preview
/// (the full song is for SoundCloud's subscribers): those are never shown.
fn sound(v: &Value) -> Option<Track> {
    let id = v["id"].as_str().filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))?;
    // A list says nothing about formats, but a subscribers' song is listed as the 30
    // seconds anyone may hear.
    if v["duration"].as_f64().is_some_and(|secs| (29.5..=30.5).contains(&secs)) {
        return None;
    }
    if let Some(page) = [&v["webpage_url"], &v["url"]].iter().filter_map(|u| u.as_str()).find(|u| is_sound_link(u)) {
        sound_pages(|pages| pages.insert(id.to_owned(), page.to_owned()));
    }
    if let Some(formats) = v["formats"].as_array().filter(|f| !f.is_empty()) {
        if formats.iter().all(|f| f["format_id"].as_str().is_some_and(|id| id.contains("preview"))) {
            return None;
        }
    }
    // Covers come in several sizes; the row wants a small one and the player a large one.
    let sizes = v["thumbnails"].as_array();
    let cover = |name: &str| sizes.and_then(|all| all.iter().find(|t| t["id"].as_str() == Some(name))).and_then(|t| t["url"].as_str()).map(str::to_owned);
    let any = v["thumbnail"].as_str().map(str::to_owned).or_else(|| sizes.and_then(|all| all.last()).and_then(|t| t["url"].as_str()).map(str::to_owned));
    Some(Track {
        uri: format!("soundcloud:{id}"),
        name: text(&v["title"]),
        artists: text(&v["uploader"]),
        channel: channel_link(v),
        album: "SoundCloud".into(),
        art: cover("t300x300").or_else(|| any.clone()),
        art_big: cover("t500x500").or(any),
        duration_ms: (v["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u32,
        ..Default::default()
    })
}

/// Each SoundCloud track's own page, by id: where it opens in a browser, and where its
/// related tracks are found. Kept on disk.
static SOUND_PAGES: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);

fn sound_pages<R>(f: impl FnOnce(&mut std::collections::HashMap<String, String>) -> R) -> R {
    let mut pages = SOUND_PAGES.lock().unwrap();
    f(pages.get_or_insert_with(|| std::fs::read(config::dir().join("soundcloud.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

fn save_sound_pages() {
    if let Ok(json) = sound_pages(|pages| serde_json::to_vec(pages)) {
        let _ = crate::config::save(config::dir().join("soundcloud.json"), json);
    }
}

/// The SoundCloud page of this track, when it is known.
pub fn sound_link(uri: &str) -> Option<String> {
    sound_pages(|pages| pages.get(uri.strip_prefix("soundcloud:")?).cloned())
}

/// Clears out kept answers no longer wanted: a month old, past any keeping time used.
pub fn prune_kept() {
    let month = std::time::Duration::from_secs(30 * 86_400);
    for entry in std::fs::read_dir(config::dir().join("pages")).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age > month);
        if old && entry.file_name().to_string_lossy().starts_with("sc-") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// An answer that took a while to get, kept on disk for `hours`. Empty answers are not
/// kept, so a failed lookup is tried again. Offline (see `net`), an older one is
/// given rather than none, and asked for anew once back online.
/// The same question asked twice at once (a crate's cover and its songs both start
/// from its playlists) is asked once: the second waits for the first's answer.
pub(crate) fn kept<T: serde::Serialize + serde::de::DeserializeOwned>(name: &str, hours: u64, empty: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> T {
    let known = || -> Option<T> {
        let (when, known) = std::fs::read(kept_file(name)).ok().and_then(|b| serde_json::from_slice::<(u64, T)>(&b).ok())?;
        (crate::now_secs() < when + hours * 3600 || !crate::net::up()).then_some(known)
    };
    if let Some(known) = known() {
        return known;
    }
    let _one = Asking::one(kept_file(name));
    if let Some(known) = known() {
        return known;
    }
    kept_anew(name, empty, make)
}

/// What `kept` has for `name`, however old, without asking anyone.
fn kept_only<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    std::fs::read(kept_file(name)).ok().and_then(|b| serde_json::from_slice::<(u64, T)>(&b).ok()).map(|(_, known)| known)
}

/// The kept answers being asked for now, by file (see `kept`).
static ASKING: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
static ASKED_NOW: std::sync::Condvar = std::sync::Condvar::new();

struct Asking(std::path::PathBuf);

impl Asking {
    /// Waits while another thread asks for `file`'s answer, then holds it until dropped.
    /// (Twenty seconds at most: a slow answer, or one kept answer asked inside the making
    /// of another, never holds anything up for good; it is then asked twice, as before.)
    fn one(file: std::path::PathBuf) -> Asking {
        let until = std::time::Instant::now() + Duration::from_secs(20);
        let mut asking = ASKING.lock().unwrap_or_else(|e| e.into_inner());
        while asking.contains(&file) {
            let Some(left) = until.checked_duration_since(std::time::Instant::now()) else { break };
            asking = ASKED_NOW.wait_timeout(asking, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        asking.push(file.clone());
        Asking(file)
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        let mut asking = ASKING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = asking.iter().position(|f| *f == self.0) {
            asking.remove(at);
        }
        drop(asking);
        ASKED_NOW.notify_all();
    }
}

fn kept_file(name: &str) -> std::path::PathBuf {
    // (A test's own run keeps its answers apart from every other's.)
    #[cfg(test)]
    let name = &match crate::limits::tag().run {
        0 => name.to_owned(),
        run => format!("{run}|{name}"),
    };
    let hash = crate::hash::fnv1a64(name.bytes());
    config::dir().join("pages").join(format!("sc-{hash:016x}.json"))
}

/// `kept`, made again now whatever is kept (asked for anew, as For You's different
/// batch is), and kept in its place.
pub(crate) fn kept_anew<T: serde::Serialize + serde::de::DeserializeOwned>(name: &str, empty: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> T {
    let file = kept_file(name);
    let made = make();
    if !empty(&made) {
        let _ = std::fs::create_dir_all(config::dir().join("pages"));
        if let Ok(json) = serde_json::to_vec(&(crate::now_secs(), &made)) {
            let _ = crate::config::save(file, json);
        }
    }
    made
}

/// What yt-dlp is told so it reads SoundCloud as the listener's own account, when
/// its token is saved: private likes and playlists then show too. The token goes in a
/// file of its own, named to yt-dlp, and never on a command line; the file is there
/// only while yt-dlp runs (it goes with this), the token being kept sealed otherwise
/// (see `secrets`).
struct SoundAuth(Option<std::path::PathBuf>);

impl SoundAuth {
    fn args(&self) -> Vec<String> {
        self.0.as_ref().map_or(Vec::new(), |file| vec!["--netrc".into(), "--netrc-location".into(), file.display().to_string()])
    }
}

impl Drop for SoundAuth {
    fn drop(&mut self) {
        if let Some(file) = &self.0 {
            let _ = std::fs::remove_file(file);
        }
    }
}

fn sound_auth() -> SoundAuth {
    let token = config::load().soundcloud_token.trim().to_owned();
    if token.is_empty() {
        return SoundAuth(None);
    }
    // One for each run, as several run at once.
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let file = config::dir().join(format!("soundcloud-{}-{}.netrc", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let wanted = format!("machine soundcloud login oauth password {token}\n");
    // (Written as secrets.bin is: on macOS and Linux, never readable by another account.)
    SoundAuth(crate::secrets::write(&file, wanted.as_bytes()).is_ok().then_some(file))
}

/// The name of a SoundCloud profile as its links have it, from that name or a link.
pub fn sound_profile(text: &str) -> Option<String> {
    let text = text.trim().trim_start_matches('@');
    let link = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let name = match link.parse::<::http::Uri>() {
        Ok(uri) if is_sound_link(&link) => uri.path().split('/').find(|p| !p.is_empty()).unwrap_or_default().to_owned(),
        _ => text.split(['/', '?', '#']).next().unwrap_or_default().to_owned(),
    };
    (!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| name.to_lowercase())
}

/// The saved SoundCloud profile as rows for the library: its likes, its own uploads
/// and each of its playlists. Every row's id is the page it opens.
pub fn sound_account() -> Vec<Card> {
    let Some(name) = sound_profile(&config::load().soundcloud_user) else { return Vec::new() };
    let page = format!("https://soundcloud.com/{name}");
    let row = |id: String, title: &str, sub: &str| Card { id, name: title.to_owned(), sub: sub.to_owned(), ..Default::default() };
    let mut cards = vec![row(format!("{page}/likes"), "SoundCloud likes", &format!("Liked by {name}"))];
    let sets: Vec<(String, String)> = kept(&format!("sets {name}"), 3, Vec::is_empty, || {
        let Ok(v) = dump("search", &[], &format!("{page}/sets")) else { return Vec::new() };
        let named = |e: &Value| {
            let url = e["url"].as_str()?.to_owned();
            // A list of sets may come without their titles: the link's last part stands in.
            let title = e["title"].as_str().map(str::to_owned).unwrap_or_else(|| url.trim_end_matches('/').rsplit('/').next().unwrap_or_default().replace('-', " "));
            Some((url, title))
        };
        entries(&v).filter_map(named).collect()
    });
    cards.extend(sets.into_iter().map(|(url, title)| row(url, &title, "SoundCloud playlist")));
    cards
}

/// SoundCloud's answers to a search, each with how often it was played. Songs that
/// are for subscribers only are not among them.
///
/// Asked of SoundCloud's own web API, as its site does: about half a second, and each
/// answer says whether it can be played, so `sound_playable` has nothing left to ask.
/// yt-dlp (5 to 8 seconds, then about 4 more to check each song) only when that fails.
pub fn sound_search(query: &str, count: usize) -> Vec<(Track, u64)> {
    kept(&format!("search {count} {query}"), 6, Vec::is_empty, || {
        if let Some(found) = sound_api_search(query, count) {
            return found;
        }
        let Ok(v) = dump("search", &[], &format!("scsearch{count}:{query}")) else { return Vec::new() };
        let found: Vec<(Track, u64)> = entries(&v).filter_map(|e| Some((sound(e)?, e["view_count"].as_u64().unwrap_or(0)))).collect();
        save_sound_pages();
        found
    })
}

/// `sound_search`'s answer as it was kept on disk, however old, or nothing: never
/// asks SoundCloud (or anyone). For blending what was already found (see `blend`).
pub(crate) fn sound_search_kept(query: &str, count: usize) -> Vec<(Track, u64)> {
    std::fs::read(kept_file(&format!("search {count} {query}"))).ok().and_then(|b| serde_json::from_slice::<(u64, Vec<(Track, u64)>)>(&b).ok()).map(|(_, found)| found).unwrap_or_default()
}

/// The key SoundCloud's own site uses for its API, read from its scripts: kept in
/// memory and on disk, and read again when SoundCloud stops taking it.
static SOUND_KEY: Mutex<Option<String>> = Mutex::new(None);

fn sound_key(fresh: bool) -> Option<String> {
    let file = config::dir().join("soundcloud-key.txt");
    let mut key = SOUND_KEY.lock().unwrap();
    if !fresh {
        if let Some(k) = key.clone().or_else(|| std::fs::read_to_string(&file).ok().map(|s| s.trim().to_owned()).filter(|s| s.len() == 32)) {
            *key = Some(k.clone());
            return Some(k);
        }
    }
    // (Asked only while SoundCloud isn't limiting noobify, or by its probe.)
    if cfg!(test) {
        return None;
    }
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))));
    let page = agent.get("https://soundcloud.com/").header("User-Agent", BROWSER).call().ok()?.body_mut().read_to_string().ok()?;
    // The key is in one of the site's own scripts, usually the last.
    let scripts: Vec<&str> = page.split("src=\"").skip(1).filter_map(|s| s.split('"').next()).filter(|u| u.starts_with("https://a-v2.sndcdn.com/assets/") && u.ends_with(".js")).collect();
    let found = scripts.iter().rev().find_map(|url| {
        let js = agent.get(*url).call().ok()?.body_mut().with_config().limit(16 << 20).read_to_string().ok()?;
        let at = js.find("client_id:\"")? + "client_id:\"".len();
        let k: String = js[at..].chars().take_while(char::is_ascii_alphanumeric).collect();
        (k.len() == 32).then_some(k)
    })?;
    let _ = crate::config::save(&file, found.as_bytes());
    *key = Some(found.clone());
    Some(found)
}

/// A browser's name, for pages that answer browsers differently.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0 Safari/537.36";

/// `sound_search` through SoundCloud's API; None when it can't be reached, so yt-dlp
/// is asked instead.
fn sound_api_search(query: &str, count: usize) -> Option<Vec<(Track, u64)>> {
    let v = sound_api(&format!("search/tracks?q={}&limit={count}", crate::api::encode(query))).ok()?;
    let (found, answers) = sound_api_tracks(&v);
    note_sound(&answers);
    save_sound_pages();
    Some(found)
}

/// An answer of SoundCloud's own web API (`path`, with its query), asked as its site
/// asks, with its key. Err says why not: SoundCloud limiting noobify (in the words said
/// for that everywhere), what it answered ("SoundCloud answered 404"), or that it
/// couldn't be reached.
fn sound_api(path: &str) -> Result<Value, String> {
    let pass = crate::limits::SOUNDCLOUD.gate().map_err(|no| no.to_string())?;
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).http_status_as_error(false));
    let sep = if path.contains('?') { '&' } else { '?' };
    let url = |key: &str| format!("https://api-v2.soundcloud.com/{path}{sep}client_id={key}");
    let offline = |raw: &dyn std::fmt::Display| crate::said::with_details("Couldn't reach SoundCloud. Check that you're connected to the internet, then try again.", raw);
    let unreachable = |e: ureq::Error| offline(&e);
    let key = sound_key(false).ok_or_else(|| offline(&"its key couldn't be read"))?;
    let mut answer = agent.get(&url(&key)).header("User-Agent", BROWSER).call().map_err(unreachable)?;
    // A key SoundCloud has since changed: read the new one, once.
    if matches!(answer.status().as_u16(), 401 | 403) {
        let key = sound_key(true).ok_or_else(|| offline(&"its key couldn't be read"))?;
        answer = agent.get(&url(&key)).header("User-Agent", BROWSER).call().map_err(unreachable)?;
    }
    if answer.status().as_u16() == 429 {
        pass.refused(retry_after(&answer));
        return Err(crate::limits::SOUNDCLOUD.gate().err().map_or_else(|| "SoundCloud answered 429".to_owned(), |no| no.to_string()));
    }
    if !answer.status().is_success() {
        return Err(format!("SoundCloud answered {}", answer.status().as_u16()));
    }
    answer.body_mut().read_json().map_err(|e| format!("SoundCloud's answer couldn't be read: {e}"))
}

/// The tracks in an API answer, with whether each can be played: a stream that is
/// neither locked (encrypted) nor only the 30 seconds anyone may hear. Those that
/// can't are left out of the tracks but still noted, so they are never asked about.
fn sound_api_tracks(v: &Value) -> (Vec<(Track, u64)>, Vec<(String, bool)>) {
    let mut found = Vec::new();
    let mut answers = Vec::new();
    for t in v["collection"].as_array().into_iter().flatten() {
        let Some(id) = t["id"].as_u64().map(|n| n.to_string()) else { continue };
        if let (Some(at), Some(face)) = (t["user"]["permalink_url"].as_str().and_then(ChannelLink::of), t["user"]["avatar_url"].as_str().filter(|u| u.contains("-large."))) {
            FACES.lock().unwrap().insert(at.to_string(), face.replace("-large.", "-t500x500."));
        }
        let open = t["policy"].as_str() != Some("BLOCK")
            && t["media"]["transcodings"].as_array().into_iter().flatten().any(|c| !c["snipped"].as_bool().unwrap_or(false) && matches!(c["format"]["protocol"].as_str(), Some("hls" | "progressive")));
        answers.push((id.clone(), open));
        if let Some(page) = t["permalink_url"].as_str().filter(|u| is_sound_link(u)) {
            sound_pages(|pages| pages.insert(id.clone(), page.to_owned()));
        }
        if !open {
            continue;
        }
        found.push((sound_api_track(t, &id), t["playback_count"].as_u64().unwrap_or(0)));
    }
    (found, answers)
}

/// One track of an API answer, as a song.
fn sound_api_track(t: &Value, id: &str) -> Track {
    // Covers come as "-large" (100 px); the same address names other sizes.
    let art = t["artwork_url"].as_str().or(t["user"]["avatar_url"].as_str()).filter(|u| u.contains("-large."));
    let sized = |size: &str| art.map(|u| u.replace("-large.", &format!("-{size}.")));
    Track {
        uri: format!("soundcloud:{id}"),
        name: text(&t["title"]),
        artists: text(&t["user"]["username"]),
        channel: t["user"]["permalink_url"].as_str().and_then(ChannelLink::of).map(|c| c.to_string()).unwrap_or_default(),
        album: "SoundCloud".into(),
        art: sized("t300x300"),
        art_big: sized("t500x500"),
        duration_ms: t["duration"].as_u64().unwrap_or(0) as u32,
        ..Default::default()
    }
}

/// A SoundCloud track found for a song another service has (see `standin::sound_ranked`),
/// with what its answer says of who put it up and what it is: the most telling of
/// whether it is the record itself, its artist's or label's own, or a fan's copy, a
/// cover or a remix. Kept with the search for a few hours, never on the song.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct SoundCandidate {
    pub track: Track,
    pub plays: u64,
    /// The uploader is verified by SoundCloud (an artist's or label's own account).
    pub verified: bool,
    pub followers: u64,
    /// The uploader's name in its links ("theweeknd").
    pub permalink: String,
    /// The label, as it says (`label_name`, and the publisher's line).
    pub label: String,
    /// The publisher's own artist and release title, when it says.
    pub pub_artist: String,
    pub pub_title: String,
    /// Said explicit (`Some(true)`) or not (`Some(false)`), when the publisher says.
    pub explicit: Option<bool>,
    /// The publisher gave the recording's ISRC: a release, not an upload.
    pub has_isrc: bool,
    /// Its tags and its genre, lower case.
    pub tags: String,
    /// The start of its description, lower case ("original by ...").
    pub about: String,
    /// Only SoundCloud Go+'s preview (30 seconds) can be played, or it is locked.
    pub preview: bool,
}

/// What an API answer's track says of itself (see `SoundCandidate`).
fn sound_candidate(t: &Value) -> Option<SoundCandidate> {
    let id = t["id"].as_u64()?.to_string();
    let duration = t["duration"].as_u64().unwrap_or(0);
    let codes: Vec<&Value> = t["media"]["transcodings"].as_array().into_iter().flatten().collect();
    let whole_stream = codes.iter().any(|c| !c["snipped"].as_bool().unwrap_or(false) && matches!(c["format"]["protocol"].as_str(), Some("hls" | "progressive")));
    let policy = t["policy"].as_str().unwrap_or_default();
    // Go+ (a subscriber's) track: its stream is the 30 s preview, however it is said.
    let preview = matches!(policy, "BLOCK" | "SNIP")
        || !whole_stream
        || t["full_duration"].as_u64().is_some_and(|full| full > duration + 5_000)
        || t["monetization_model"].as_str() == Some("SUB_HIGH_TIER") && !whole_stream;
    let user = &t["user"];
    let p = &t["publisher_metadata"];
    let label = [text(&t["label_name"]), text(&p["p_line"]), text(&p["c_line"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let about: String = text(&t["description"]).chars().take(240).collect::<String>().to_lowercase();
    let tags = format!("{} {}", text(&t["tag_list"]), text(&t["genre"])).to_lowercase();
    Some(SoundCandidate {
        track: sound_api_track(t, &id),
        plays: t["playback_count"].as_u64().unwrap_or(0),
        verified: user["verified"].as_bool().unwrap_or(false) || user["badges"]["verified"].as_bool().unwrap_or(false),
        followers: user["followers_count"].as_u64().unwrap_or(0),
        permalink: text(&user["permalink"]),
        label,
        pub_artist: text(&p["artist"]),
        pub_title: text(&p["release_title"]),
        explicit: p["explicit"].as_bool(),
        has_isrc: p["isrc"].as_str().is_some_and(|s| !s.trim().is_empty()),
        tags,
        about,
        preview,
    })
}

/// SoundCloud's tracks for a search, as `SoundCandidate`s (previews among them, marked):
/// what a stand-in is chosen from. Its API alone says who put a track up; when it can't
/// be reached, yt-dlp's search stands in, with nothing but the title, uploader and length.
/// Kept a few hours, as searches are.
pub(crate) fn sound_candidates(query: &str, count: usize) -> Vec<SoundCandidate> {
    // (The e2e rate-limit stress test's own SoundCloud, sent from a file.)
    #[cfg(feature = "e2e")]
    if let Some(pool) = crate::ratelimit_e2e::sound_pool(query) {
        let found: Vec<SoundCandidate> = pool.iter().filter_map(sound_candidate).collect();
        note_sound(&found.iter().map(|c| (c.track.uri.trim_start_matches("soundcloud:").to_owned(), !c.preview)).collect::<Vec<_>>());
        return found;
    }
    kept(&format!("candidates {count} {query}"), 6, Vec::is_empty, || {
        match sound_api(&format!("search/tracks?q={}&limit={count}", crate::api::encode(query))) {
            Ok(v) => {
                let (_, mut answers) = sound_api_tracks(&v);
                let found: Vec<SoundCandidate> = v["collection"].as_array().into_iter().flatten().filter_map(sound_candidate).collect();
                // (A preview by any of its signs is noted as one, so it is never asked about.)
                for (id, open) in &mut answers {
                    if found.iter().any(|c| c.preview && c.track.uri.strip_prefix("soundcloud:") == Some(id.as_str())) {
                        *open = false;
                    }
                }
                note_sound(&answers);
                save_sound_pages();
                found
            }
            Err(_) => sound_search(query, count).into_iter().map(|(track, plays)| SoundCandidate { track, plays, ..Default::default() }).collect(),
        }
    })
}

/// Full details of these SoundCloud pages, a few yt-dlp at a time (it takes about a
/// second for each track). In the order given; those that cannot be played are left out.
fn sound_details(pages: &[String]) -> Vec<Track> {
    let Ok(pass) = crate::limits::SOUNDCLOUD.gate() else { return Vec::new() };
    let share = pages.len().div_ceil(6).max(1);
    let found: Vec<Track> = crate::pool::scope(|s| {
        let jobs: Vec<_> = pages
            .chunks(share)
            .map(|some| {
                s.spawn(move || {
                    let account = sound_auth();
                    let out = crate::procs::output_within(yt_dlp(&pass).args(["--dump-json", "--ignore-errors", "--no-warnings", "--no-playlist"]).args(account.args()).arg("--").args(some), Duration::from_secs(60));
                    let out = out.map(|o| o.stdout).unwrap_or_default();
                    String::from_utf8_lossy(&out).lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| sound(&v)).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    save_sound_pages();
    found
}

/// Which SoundCloud tracks can really be played, by id. A list does not say that a
/// track is locked (label releases often are), so each one is asked about: once for
/// one that plays, again every `SOUND_LOCKED_FOR` for one that doesn't.
static SOUND_OK: Mutex<Option<std::collections::HashMap<String, SoundSaid>>> = Mutex::new(None);

/// What is kept of one SoundCloud track in `soundcloud-ok.json`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum SoundSaid {
    /// Whether it plays: all that was kept before a locked track's answer had an age.
    /// (`false`, from then: of no known age, so asked about again. It was also written
    /// for every track that got no answer while another did.)
    Plays(bool),
    /// Found locked (or only a preview, or gone) at this time, in unix seconds.
    LockedAt(u64),
}

/// How long a SoundCloud track found locked is taken as locked before it is asked
/// about again: uploads are unlocked, and "locked" was once written for good on no
/// more than a request that timed out.
const SOUND_LOCKED_FOR: u64 = 7 * 24 * 3600;

impl SoundSaid {
    /// Whether the track is shown and played: unless it was found locked.
    fn plays(self) -> bool {
        self == SoundSaid::Plays(true)
    }

    /// Whether it is asked about (again) at `now`: one found locked long enough ago,
    /// or at no known time.
    fn due(self, now: u64) -> bool {
        match self {
            SoundSaid::Plays(plays) => !plays,
            SoundSaid::LockedAt(at) => now.saturating_sub(at) >= SOUND_LOCKED_FOR,
        }
    }
}

fn sound_ok<R>(f: impl FnOnce(&mut std::collections::HashMap<String, SoundSaid>) -> R) -> R {
    let mut known = SOUND_OK.lock().unwrap();
    f(known.get_or_insert_with(|| std::fs::read(config::dir().join("soundcloud-ok.json")).ok().and_then(|b| sound_ok_read(&b)).unwrap_or_default()))
}

/// What `soundcloud-ok.json` holds: as written now, or as it was before (each track
/// `true` or `false`).
fn sound_ok_read(json: &[u8]) -> Option<std::collections::HashMap<String, SoundSaid>> {
    serde_json::from_slice(json).ok()
}

/// Notes what was said for sure of these SoundCloud tracks: that one plays, or that it
/// doesn't (as found now).
fn note_sound(answers: &[(String, bool)]) {
    let now = crate::now_secs();
    let json = sound_ok(|known| {
        known.extend(answers.iter().map(|(id, plays)| (id.clone(), if *plays { SoundSaid::Plays(true) } else { SoundSaid::LockedAt(now) })));
        serde_json::to_vec(known)
    });
    if let Ok(json) = json {
        let _ = crate::config::save(config::dir().join("soundcloud-ok.json"), json);
    }
}

/// What yt-dlp's answer says for sure of each track asked about (`ask`, their ids):
/// that it plays (its id is among those `printed`), or that it doesn't (an error of
/// its own in `errors` that says so of the track: see `sound_locked`). A track with
/// neither is left out: nothing is known of it (the request was cut short or timed
/// out, SoundCloud was busy or refusing, or the error is one not known to be about
/// the track), and nothing is noted.
fn sound_verdicts(ask: &[String], printed: &str, errors: &str) -> Vec<(String, bool)> {
    let fine: Vec<&str> = printed.lines().map(str::trim).collect();
    ask.iter()
        .filter_map(|id| {
            if fine.contains(&id.as_str()) {
                return Some((id.clone(), true));
            }
            // (Its own error names it, after the extractor's name: "ERROR: [soundcloud]
            // 123: Requested format...", "ERROR: [soundcloud:track:id] 123: ...". A number
            // further into what was said isn't the track's id.)
            let said = errors.lines().find(|l| l.contains("ERROR") && l.contains(&format!("] {id}:")))?;
            sound_locked(said).then(|| (id.clone(), false))
        })
        .collect()
}

/// Whether what yt-dlp said of a SoundCloud track says for sure that the track itself
/// doesn't play: locked or a preview only (no format to have), gone, private, or not
/// for this country. Only what is known to say so (as `gone_for_good` for a video):
/// anything else, a sign-in or key refused (401, 403), a request cut short, a page
/// yt-dlp couldn't read, an error never seen before, says nothing of the track, which
/// stays shown and is asked about again.
fn sound_locked(error: &str) -> bool {
    let s = error.to_lowercase();
    !sound_passing(error) && ["requested format is not available", "drm", "http error 404", "not found", "unavailable", "not available", "removed", "private", "geo", "blocked"].iter().any(|w| s.contains(w))
}

/// Whether what yt-dlp said of a SoundCloud track is of the moment, not of the track:
/// SoundCloud refusing or busy, or the connection.
fn sound_passing(error: &str) -> bool {
    let s = error.to_lowercase();
    refusal_of(error).is_some() || offline_error(error) || ["http error 5", "timed out", "timeout", "temporar", "try again", "connection", "unable to connect", "network", "ssl"].iter().any(|w| s.contains(w))
}

/// These SoundCloud tracks without the ones that are locked or only a preview. Tracks
/// from anywhere else pass straight through.
pub fn sound_playable(tracks: Vec<Track>) -> Vec<Track> {
    let now = crate::now_secs();
    let ask: Vec<String> = sound_ok(|known| tracks.iter().filter_map(|t| t.uri.strip_prefix("soundcloud:")).filter(|id| known.get(*id).is_none_or(|said| said.due(now))).map(str::to_owned).collect());
    // (While SoundCloud limits noobify, what isn't known yet is taken as it is.)
    if let (false, Ok(pass)) = (ask.is_empty(), crate::limits::SOUNDCLOUD.gate()) {
        let share = ask.len().div_ceil(6).max(1);
        let said: Vec<(String, bool)> = crate::pool::scope(|s| {
            let jobs: Vec<_> = ask
                .chunks(share)
                .map(|some| {
                    s.spawn(move || {
                        let pages: Vec<String> = some.iter().map(|id| watch_url(&format!("soundcloud:{id}"))).collect();
                        // (One that takes too long has said nothing: nothing is known.)
                        let Ok(out) = crate::procs::output_within(yt_dlp(&pass).args(["--simulate", "--print", "%(id)s", "-f", "bestaudio[format_id!*=preview]", "--ignore-errors", "--no-warnings", "--no-playlist"]).arg("--").args(&pages), Duration::from_secs(60)) else { return Vec::new() };
                        let errors = String::from_utf8_lossy(&out.stderr);
                        // (SoundCloud's own refusal is held against it, as everywhere.)
                        if errors.lines().any(|l| matches!(refusal_of(l), Some(crate::limits::Why::TooMany))) {
                            pass.refused(None);
                        }
                        sound_verdicts(some, &String::from_utf8_lossy(&out.stdout), &errors)
                    })
                })
                .collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
        });
        // Only what was said for sure is noted: a track that got no answer (while
        // others did, or none did) stays unknown, shown, and is asked about again.
        if !said.is_empty() {
            note_sound(&said);
        }
    }
    sound_ok(|known| tracks.into_iter().filter(|t| t.uri.strip_prefix("soundcloud:").is_none_or(|id| known.get(id).is_none_or(|said| said.plays()))).collect())
}

/// What SoundCloud plays after this track: its own "related tracks".
pub fn sound_related(t: &Track) -> Vec<Track> {
    kept(&format!("related {}", t.uri), 24, Vec::is_empty, || {
        let page = sound_link(&t.uri).or_else(|| {
            let v = dump("page", &[], &watch_url(&t.uri)).ok()?;
            v["webpage_url"].as_str().map(str::to_owned)
        });
        let Some(page) = page else { return Vec::new() };
        // The list names its tracks only; their details are looked up after.
        let Ok(v) = dump("search", &["--playlist-end", "12"], &format!("{}/recommended", page.trim_end_matches('/'))) else { return Vec::new() };
        let pages: Vec<String> = entries(&v).filter_map(|e| e["url"].as_str().filter(|u| is_sound_link(u)).map(str::to_owned)).collect();
        sound_details(&pages)
    })
}

/// Whether these are one song, as far as can be told: the same title by the same
/// artist, of about the same length.
pub fn same_song(a: &Track, b: &Track) -> bool {
    let of = |t: &Track| {
        let (artist, title, _) = crate::lyrics::wanted(t);
        (crate::lyrics::norm(artist.split([',', '&']).next().unwrap_or_default()), crate::lyrics::norm(&title))
    };
    let ((by_a, name_a), (by_b, name_b)) = (of(a), of(b));
    !name_a.is_empty() && name_a == name_b && by_a == by_b && (a.duration_ms == 0 || b.duration_ms == 0 || a.duration_ms.abs_diff(b.duration_ms) < 5_000)
}

/// `main` with one of `extra` after every two of its own: how SoundCloud's songs are
/// mixed in with YouTube's. A song that is in both is shown once, from `main`.
pub fn blend<T>(main: Vec<T>, extra: Vec<T>, same: impl Fn(&T, &T) -> bool) -> Vec<T> {
    let mut extra: std::collections::VecDeque<T> = extra.into_iter().filter(|e| !main.iter().any(|m| same(m, e))).collect();
    let mut out = Vec::with_capacity(main.len() + extra.len());
    for (i, item) in main.into_iter().enumerate() {
        out.push(item);
        if i % 2 == 1 {
            out.extend(extra.pop_front());
        }
    }
    // (When there is little of the main kind, what is left still follows.)
    out.extend(extra.into_iter().take(out.len().max(4) / 2));
    out
}

fn track(v: &Value) -> Option<Track> {
    if v["extractor_key"].as_str().or(v["ie_key"].as_str()).is_some_and(|k| k.starts_with("Soundcloud")) {
        return sound(v);
    }
    let id = v["id"].as_str().filter(|id| id.len() == 11)?;
    Some(Track {
        uri: format!("youtube:{id}"),
        name: text(&v["title"]),
        artists: channel(v),
        channel: channel_link(v),
        album: "YouTube".into(),
        art: thumb(id),
        art_big: thumb(id),
        duration_ms: (v["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u32,
        ..Default::default()
    })
}

/// Asks YouTube's own web service directly. Several times faster than starting
/// yt-dlp for it (about half a second for a search instead of two); every caller
/// falls back to yt-dlp when this comes back empty.
fn direct(endpoint: &str, mut body: Value) -> Option<Value> {
    let pass = crate::limits::YOUTUBE_BROWSE.gate().ok()?;
    asked("api");
    body["context"] = web_client();
    ask_youtube(&pass, &api_address(endpoint), Some(&body), 8)
}

/// Where YouTube's web service is asked `endpoint`.
fn api_address(endpoint: &str) -> String {
    format!("https://www.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false")
}

/// Who asks, as its own pages say it.
fn web_client() -> Value {
    serde_json::json!({ "client": { "clientName": "WEB", "clientVersion": "2.20250101.00.00", "hl": "en", "gl": "US" } })
}

/// A channel's feed (see `browse::channel`), as it is sent.
fn direct_feed(id: &str) -> Option<String> {
    let pass = crate::limits::YOUTUBE_BROWSE.gate().ok()?;
    asked("api");
    ask_youtube(&pass, &format!("https://www.youtube.com/feeds/videos.xml?channel_id={id}"), None, 8)?.as_str().map(str::to_owned)
}

/// Every value stored under `key`, anywhere inside `v`.
fn find<'a>(v: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match v {
        Value::Object(map) => {
            for (k, inner) in map {
                if k == key { out.push(inner) } else { find(inner, key, out) }
            }
        }
        Value::Array(list) => list.iter().for_each(|inner| find(inner, key, out)),
        _ => {}
    }
}

/// "4:13" or "1:02:03" in milliseconds.
fn clock_ms(v: &Value) -> u32 {
    v["simpleText"].as_str().map_or(0, |s| s.split(':').fold(0u32, |total, part| total.saturating_mul(60).saturating_add(part.trim().parse::<u32>().unwrap_or(0))).saturating_mul(1000))
}

/// One video from YouTube's own listings (`title` is its heading, `by` the uploader).
fn listed(v: &Value, by: &str) -> Option<Track> {
    let id = v["videoId"].as_str().filter(|id| id.len() == 11)?;
    let name = v["title"]["simpleText"].as_str().or_else(|| v["title"]["runs"][0]["text"].as_str())?;
    Some(Track {
        uri: format!("youtube:{id}"),
        name: name.to_owned(),
        artists: v[by]["runs"][0]["text"].as_str().unwrap_or_default().trim_end_matches(" - Topic").to_owned(),
        channel: v[by]["runs"][0]["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().filter(|id| is_channel_id(id)).map(|id| format!("https://www.youtube.com/channel/{id}")).unwrap_or_default(),
        album: "YouTube".into(),
        art: thumb(id),
        art_big: thumb(id),
        duration_ms: clock_ms(&v["lengthText"]),
        ..Default::default()
    })
}

/// Videos matching `query`, straight from YouTube. Live streams (no length) are left out.
fn direct_search(query: &str) -> Vec<Track> {
    // `EgIQAQ==` is YouTube's "videos only" filter.
    let Some(v) = direct("search", serde_json::json!({ "query": query, "params": "EgIQAQ%3D%3D" })) else { return Vec::new() };
    let found = search_page(&v);
    let key = query.trim().to_lowercase();
    let mut next = NEXT.lock().unwrap();
    next.retain(|(k, _)| *k != key);
    next.push((key, (next_token(&v), found.iter().map(|t| t.uri.clone()).collect())));
    // (The last few searches are enough to go on scrolling.)
    if next.len() > 8 {
        next.remove(0);
    }
    drop(next);
    found
}

/// Where a search is up to: the token for YouTube's next page of results (None once
/// there are no more), and the videos listed so far, so a page that repeats one
/// doesn't list it twice. By the search's words, lowercase.
static NEXT: Mutex<Vec<(String, (Option<String>, std::collections::HashSet<String>))>> = Mutex::new(Vec::new());

fn search_page(v: &Value) -> Vec<Track> {
    let mut found = Vec::new();
    find(v, "videoRenderer", &mut found);
    found.into_iter().filter_map(|v| listed(v, "ownerText")).filter(|t| t.duration_ms > 0).collect()
}

/// The token a search's listing ends with, for the page after it.
fn next_token(v: &Value) -> Option<String> {
    let mut more = Vec::new();
    find(v, "continuationItemRenderer", &mut more);
    more.last()?["continuationEndpoint"]["continuationCommand"]["token"].as_str().map(str::to_owned)
}

/// Whether YouTube has more results for `query` than are listed (see `search_more`).
pub fn has_more(query: &str) -> bool {
    let key = query.trim().to_lowercase();
    NEXT.lock().unwrap().iter().any(|(k, (next, _))| *k == key && next.is_some())
}

/// The next page of YouTube's results for `query` (about 20), without any listed
/// already. Empty when there are no more, or YouTube couldn't be reached.
pub fn search_more(query: &str) -> Vec<Track> {
    let key = query.trim().to_lowercase();
    let token = NEXT.lock().unwrap().iter().find(|(k, _)| *k == key).and_then(|(_, (next, _))| next.clone());
    let Some(token) = token else { return Vec::new() };
    let Some(v) = direct("search", serde_json::json!({ "continuation": token })) else { return Vec::new() };
    let found = search_page(&v);
    let mut next = NEXT.lock().unwrap();
    let Some((_, (later, seen))) = next.iter_mut().find(|(k, _)| *k == key) else { return Vec::new() };
    // (A page with nothing new on it ends the search, rather than asking forever.)
    let fresh: Vec<Track> = found.into_iter().filter(|t| seen.insert(t.uri.clone())).collect();
    *later = if fresh.is_empty() { None } else { next_token(&v) };
    fresh
}

fn entries(v: &Value) -> impl Iterator<Item = &Value> {
    v["entries"].as_array().into_iter().flatten()
}

/// A playlist's placeholder for a video that is gone: YouTube keeps a deleted or
/// private video's place in a playlist ("[Deleted video]", "[Private video]", with no
/// uploader or length), and yt-dlp lists it. Asking again never brings it back.
fn gone(v: &Value) -> bool {
    let title = v["title"].as_str().unwrap_or_default();
    let placeholder = title.is_empty() || (title.starts_with('[') && title.ends_with(']') && ["deleted", "private", "unavailable"].iter().any(|w| title.to_lowercase().contains(w)));
    let nobody = v["channel"].as_str().or(v["uploader"].as_str()).is_none_or(str::is_empty) && v["duration"].is_null();
    placeholder || (nobody && v["availability"].as_str().is_some_and(|a| a != "public" && a != "unlisted"))
}

/// What a pasted link turned out to be.
pub struct Lookup {
    pub title: String,
    pub sub: String,
    pub art: Option<String>,
    pub tracks: Vec<Track>,
    /// A single video, as opposed to a playlist.
    pub single: bool,
}

/// What opening a link asks of YouTube (see `dump`): a list (a playlist, a video in
/// one, a channel) is a lookup, as a search is; anything else is one video's page.
fn link_kind(url: &str) -> &'static str {
    let list = ["list=", "/playlist", "/@", "/channel/", "/c/", "/user/"].iter().any(|w| url.contains(w));
    if list { "search" } else { "page" }
}

pub fn open(url: &str) -> Result<Lookup, String> {
    // A phone's short share link (on.soundcloud.com/…) is followed to the page itself.
    let long;
    let short = url.parse::<::http::Uri>().ok().and_then(|uri| uri.host().map(str::to_ascii_lowercase)).is_some_and(|h| h == "on.soundcloud.com");
    let url = if short && is_link(url) {
        crate::limits::SOUNDCLOUD.gate().map_err(|no| no.to_string())?;
        let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))));
        use ureq::ResponseExt;
        long = agent.get(url).call().map_err(|_| "That SoundCloud link couldn't be opened".to_owned())?.get_uri().to_string();
        // (Only where it leads on SoundCloud itself.)
        Some(long.split('?').next().unwrap_or(&long)).filter(|l| is_sound_link(l)).ok_or("That SoundCloud link couldn't be opened")?
    } else {
        url
    };
    let sounds = is_sound_link(url);
    if let Some(list) = browse::playlist(url) {
        return list;
    }
    let v = dump(link_kind(url), &[], url)?;
    if v["_type"].as_str() == Some("playlist") {
        let tracks: Vec<Track> = if sounds {
            // A set or a profile lists its tracks by page only: up to 60 are looked up.
            let pages: Vec<String> = entries(&v).filter(|e| e["ie_key"].as_str() == Some("Soundcloud")).filter_map(|e| e["url"].as_str().filter(|u| is_sound_link(u)).map(str::to_owned)).take(60).collect();
            let free = sound_details(&pages);
            if free.is_empty() {
                return Err("Nothing here is free to play: these are for SoundCloud's subscribers".into());
            }
            free
        } else {
            entries(&v).filter(|e| !gone(e)).filter_map(track).collect()
        };
        // Says how many were left out, so a shorter list than on YouTube isn't a mystery.
        let left_out = if sounds { 0 } else { entries(&v).filter(|e| gone(e)).count() };
        let sub = left_out_said(channel(&v), left_out);
        if tracks.is_empty() {
            return Err(if left_out > 0 { "Every video in this playlist was deleted or made private".into() } else { "This playlist is empty, or private".into() });
        }
        let art = tracks.first().and_then(|t| t.art.clone());
        return Ok(Lookup { title: text(&v["title"]), sub, art, tracks, single: false });
    }
    let t = track(&v).ok_or(if sounds { "That SoundCloud track is not there, or only a preview of it is free to play" } else { "That link is not a YouTube video or playlist" })?;
    Ok(Lookup { title: t.name.clone(), sub: t.artists.clone(), art: t.art.clone(), tracks: vec![t], single: true })
}

/// Whose a playlist is (`by`), and how many of its videos are left out, when any are.
fn left_out_said(by: String, left_out: usize) -> String {
    if left_out == 0 {
        return by;
    }
    let note = format!("{left_out} deleted or private {} left out", if left_out == 1 { "video" } else { "videos" });
    if by.is_empty() { note } else { format!("{by} · {note}") }
}

/// Where the page of an upload's artist is, when that artist is whoever put it up (a
/// YouTube channel, a SoundCloud profile) rather than a record's: their page's link,
/// or, for an upload listed before links were kept, the upload itself, to find it by
/// (see `channel_page`). None for a record, and for an upload whose record is known: its
/// artists are the record's then, with pages of their own.
pub fn channel_of(t: &Track) -> Option<String> {
    let upload = is_video(&t.uri) || is_sound(&t.uri);
    let credited = !t.artist_id.is_empty() || t.credits.iter().any(|(_, id)| !id.is_empty());
    (upload && t.uploader.is_empty() && !credited && !t.artists.is_empty()).then(|| if t.channel.is_empty() { t.uri.clone() } else { t.channel.clone() })
}

/// A YouTube channel or SoundCloud profile as its page shows it: its name, picture,
/// banner, how many follow it, and its latest uploads, newest first.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Channel {
    pub name: String,
    pub link: String,
    pub art: Option<String>,
    pub banner: Option<String>,
    pub followers: Option<u64>,
    pub tracks: Vec<Track>,
}

/// How many of a channel's uploads its page lists: what YouTube sends on the first
/// page of its Videos tab, so the listing is one request.
const CHANNEL_SONGS: usize = 30;

/// Said when a channel or profile is gone: deleted, closed or never there. Asking
/// again doesn't bring it back, so its page offers no "Try again".
pub const CHANNEL_GONE: &str = "This channel isn't there any more. It may have been deleted or closed by whoever ran it.";
/// Said when a channel is there but has no uploads to list.
pub const CHANNEL_EMPTY: &str = "This channel has no uploads to play yet.";

/// The page of a channel or profile: `at` is its link, or an upload of theirs (see
/// `channel_of`). One listing of YouTube's (counted as a lookup, as a pasted channel
/// link is) or two answers of SoundCloud's API, kept six hours; finding the channel of
/// an older upload asks once more, once ever. Err says why it couldn't be listed:
/// `CHANNEL_GONE`, `CHANNEL_EMPTY`, YouTube or SoundCloud limiting noobify (in the
/// words said for that everywhere), or what went wrong.
pub fn channel_page(at: &str) -> Result<Channel, String> {
    // (A link that is no channel's page is refused here: it may have come from anyone.)
    let page = if at.contains("://") { ChannelLink::of(at) } else { ChannelLink::of(&channel_from_upload(at)?) }.ok_or(CHANNEL_GONE)?;
    let link = page.to_string();
    let mut failed = None;
    // (Its feed alone, with no length for any, isn't kept: the next look asks for the page.)
    let found = kept(&format!("channel {link}"), 6, |c: &Channel| c.tracks.iter().all(|t| t.duration_ms == 0), || {
        let listed = if page.is_sound() { sound_channel(&link) } else { browse::channel(&link) };
        listed.unwrap_or_else(|e| {
            failed = Some(channel_failure(&e));
            Channel::default()
        })
    });
    match failed {
        Some(why) => Err(why),
        None if found.tracks.is_empty() => Err(CHANNEL_EMPTY.to_owned()),
        None => Ok(found),
    }
}

/// Pictures of the SoundCloud profiles its answers named this run, by profile link.
static FACES: Mutex<std::collections::BTreeMap<String, String>> = Mutex::new(std::collections::BTreeMap::new());

/// The picture of the channel or profile at `link` when it is known already: from a
/// SoundCloud answer this run, or its page as kept (see `channel_page`). Never asks.
pub fn channel_face(link: &str) -> Option<String> {
    let link = ChannelLink::of(link)?.to_string();
    if let Some(face) = FACES.lock().unwrap().get(&link) {
        return Some(face.clone());
    }
    let (_, page): (u64, Channel) = serde_json::from_slice(&std::fs::read(kept_file(&format!("channel {link}"))).ok()?).ok()?;
    page.art
}

/// A channel's or profile's page as kept from when it was last listed (see
/// `channel_page`), however long ago: what an artist's page shows of an account of
/// theirs without asking YouTube or SoundCloud anything. None when it never was.
pub fn channel_kept(link: &str) -> Option<Channel> {
    let link = ChannelLink::of(link)?;
    let (_, page): (u64, Channel) = serde_json::from_slice(&std::fs::read(kept_file(&format!("channel {link}"))).ok()?).ok()?;
    (!page.tracks.is_empty()).then_some(page)
}

/// What a failed listing of a channel says, for the page: `CHANNEL_GONE` for one that
/// isn't there, else what went wrong as it was said.
fn channel_failure(raw: &str) -> String {
    let low = raw.to_lowercase();
    let gone = ["does not exist", "has been terminated", "this account has been", "not available", "answered 404", "http error 404"].iter().any(|w| low.contains(w));
    if gone { CHANNEL_GONE.to_owned() } else { raw.to_owned() }
}

/// A channel as yt-dlp lists its Videos tab (`-J --flat-playlist`): its uploads, less
/// those gone and those not out yet (a premiere has no length), each one knowing the
/// channel, as the listing doesn't say it for each.
fn channel_listing(v: &Value, link: &str) -> Channel {
    // The channel by its id, when the listing says it: a page opened by a handle
    // (a pasted "youtube.com/@name") is the same channel as its uploads lead to, is
    // followed by the address that doesn't change, and is one MusicBrainz can be asked
    // about (see `kinship::resource`).
    let by_id = channel_link(v);
    let link = if by_id.starts_with("https://www.youtube.com/channel/UC") { by_id.as_str() } else { link };
    let name = [&v["channel"], &v["uploader"]].iter().filter_map(|n| n.as_str()).find(|n| !n.is_empty()).map(str::to_owned).unwrap_or_else(|| text(&v["title"]).trim_end_matches(" - Videos").to_owned());
    let pictures: Vec<&Value> = v["thumbnails"].as_array().into_iter().flatten().collect();
    let size = |t: &Value| (t["width"].as_u64().unwrap_or(0), t["height"].as_u64().unwrap_or(0));
    // The picture is square; the banner is the wide strip, at the smallest size that
    // is still sharp across a page (about 1000 pixels).
    let art = pictures.iter().filter(|t| matches!(size(t), (w, h) if w > 0 && w == h)).max_by_key(|t| size(t).0).or_else(|| pictures.iter().find(|t| t["id"].as_str() == Some("avatar_uncropped")));
    let banner = pictures.iter().filter(|t| matches!(size(t), (w, h) if h > 0 && w >= 1000 && w > 4 * h)).min_by_key(|t| size(t).0);
    let url = |t: Option<&&Value>| t.and_then(|t| t["url"].as_str()).map(str::to_owned);
    let tracks = entries(v)
        .filter(|e| !gone(e) && e["duration"].as_f64().is_some_and(|d| d > 0.0))
        .filter_map(track)
        .map(|t| Track { artists: if t.artists.is_empty() { name.clone() } else { t.artists }, channel: link.to_owned(), ..t })
        .collect();
    Channel { name, link: link.to_owned(), art: url(art), banner: url(banner), followers: v["channel_follower_count"].as_u64(), tracks }
}

/// A SoundCloud profile and its latest tracks, from SoundCloud's API: who it is (by
/// its link), then their tracks.
fn sound_channel(link: &str) -> Result<Channel, String> {
    let user = sound_api(&format!("resolve?url={}", crate::api::encode(link)))?;
    let id = user["id"].as_u64().ok_or(CHANNEL_GONE)?;
    let tracks = sound_api(&format!("users/{id}/tracks?limit={CHANNEL_SONGS}"))?;
    let (found, answers) = sound_api_tracks(&tracks);
    note_sound(&answers);
    save_sound_pages();
    Ok(sound_profile_listing(&user, found.into_iter().map(|(t, _)| t).collect(), link))
}

/// A SoundCloud profile (`user`, as the API describes one) with its tracks that can be
/// played (see `sound_api_tracks`), each one knowing whose they are.
fn sound_profile_listing(user: &Value, tracks: Vec<Track>, link: &str) -> Channel {
    // Pictures come as "-large" (100 px); the same address names larger ones.
    let art = user["avatar_url"].as_str().map(|u| u.replace("-large.", "-t500x500."));
    let banner = user["visuals"]["visuals"][0]["visual_url"].as_str().map(str::to_owned);
    let tracks = tracks.into_iter().map(|t| Track { channel: link.to_owned(), ..t }).collect();
    Channel { name: text(&user["username"]), link: link.to_owned(), art, banner, followers: user["followers_count"].as_u64(), tracks }
}

/// The channels of uploads listed before their links were kept, found once each and
/// remembered on disk, by the upload's uri.
static CHANNELS: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);

fn channels_file() -> std::path::PathBuf {
    config::dir().join("channels.json")
}

fn channels<R>(f: impl FnOnce(&mut std::collections::HashMap<String, String>) -> R) -> R {
    let mut all = CHANNELS.lock().unwrap();
    f(all.get_or_insert_with(|| std::fs::read(channels_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()))
}

/// The channel of an upload (its uri), asked of YouTube's web service (one request,
/// counted as one of its lookups) or SoundCloud's API, once ever.
fn channel_from_upload(uri: &str) -> Result<String, String> {
    if let Some(link) = channels(|all| all.get(uri).cloned()) {
        return Ok(link);
    }
    // (An id that isn't one never goes into an address asked for.)
    let link = if let Some(crate::link::SongId::SoundCloud(id)) = crate::link::SongId::of(uri) {
        let t = sound_api(&format!("tracks/{id}")).map_err(|e| channel_failure(&e))?;
        t["user"]["permalink_url"].as_str().and_then(ChannelLink::of).map(|c| c.to_string())
    } else {
        let Some(crate::link::SongId::YouTube(id)) = crate::link::SongId::of(uri) else { return Err(CHANNEL_GONE.to_owned()) };
        // (The gate's own words when YouTube is limiting noobify.)
        crate::limits::YOUTUBE_BROWSE.gate().map_err(|no| no.to_string())?;
        let v = direct("next", serde_json::json!({ "videoId": id })).ok_or_else(|| crate::said::with_details("Couldn't reach YouTube. Check that you're connected to the internet, then try again.", "no answer from its web service"))?;
        let mut owners = Vec::new();
        find(&v, "videoOwnerRenderer", &mut owners);
        owners.first().and_then(|o| o["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str()).filter(|id| is_channel_id(id)).map(|id| format!("https://www.youtube.com/channel/{id}"))
    };
    let link = link.ok_or(CHANNEL_GONE)?;
    channels(|all| {
        all.insert(uri.to_owned(), link.clone());
        if let Ok(json) = serde_json::to_vec(&*all) {
            let _ = crate::config::save(channels_file(), json);
        }
    });
    Ok(link)
}

/// The uploader's chapter markers for a video, as (start in ms, title). Long mixes
/// usually mark each song this way. Remembered on disk, since they never change.
/// SoundCloud has no chapters, but a mix's description usually lists its songs with
/// the time each starts: those become its chapters.
pub fn chapters(id: &str) -> Vec<(u32, String)> {
    let page = if is_sound(id) {
        match sound_link(id) {
            Some(page) => Some(page),
            None => return Vec::new(), // not known yet: asked again next time
        }
    } else {
        None
    };
    let file = bank().join(format!("{}.chapters", upload_key(id)));
    if let Some(known) = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        return known;
    }
    if refused() && page.is_none() {
        return Vec::new(); // asked again once YouTube answers
    }
    let Ok(v) = dump("page", &[], page.as_deref().unwrap_or(&watch_url(&clean(id)))) else { return Vec::new() };
    let list: Vec<(u32, String)> = match page {
        Some(_) => chapters_in(&text(&v["description"]), (v["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u32),
        None => v["chapters"].as_array().into_iter().flatten().filter_map(|c| Some(((c["start_time"].as_f64()? * 1000.0) as u32, text(&c["title"])))).collect(),
    };
    // A single chapter is just the whole video.
    let list = if list.len() < 2 { Vec::new() } else { list };
    make_bank();
    let _ = crate::config::save(file, serde_json::to_string(&list).unwrap_or_default());
    list
}

/// The chapters `chapters` found for a video (or a SoundCloud mix) before, read from
/// where it keeps them and never asked for: `None` while none were looked for here.
/// Nothing is asked of YouTube or SoundCloud, and no check is spent.
pub fn chapters_kept(id: &str) -> Option<Vec<(u32, String)>> {
    std::fs::read_to_string(bank().join(format!("{}.chapters", upload_key(id)))).ok().and_then(|s| serde_json::from_str(&s).ok())
}

/// Keeps chapters for a video as `chapters` would have, for a test.
#[cfg(test)]
pub fn keep_chapters(id: &str, list: &[(u32, String)]) {
    std::fs::create_dir_all(bank()).unwrap();
    std::fs::write(bank().join(format!("{}.chapters", upload_key(id))), serde_json::to_string(list).unwrap()).unwrap();
}

/// A tracklist in a description: lines with a time in them ("00:00 Artist - Song",
/// "[1:02:03] Song", "3. Song 12:40"), as (start in ms, the rest of the line). Only
/// when there are at least three, in order, within the mix's length (`length_ms`, 0
/// when not known): a lone time in a description is something else.
fn chapters_in(description: &str, length_ms: u32) -> Vec<(u32, String)> {
    const EDGES: &[char] = &['[', ']', '(', ')', '-', '–', '—', '|', ':', '.', ',', ' ', '\t', '~', '@'];
    let time = |w: &str| -> Option<u32> {
        let parts: Vec<&str> = w.trim_matches(EDGES).split(':').collect();
        if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        let n: Vec<u32> = parts.iter().map(|p| p.parse().unwrap_or(0)).collect();
        // Minutes and seconds after the first part are two digits, under 60.
        if parts[1..].iter().any(|p| p.len() != 2) || n[1..].iter().any(|v| *v >= 60) {
            return None;
        }
        Some(n.iter().fold(0, |t, v| t * 60 + v) * 1000)
    };
    let mut list: Vec<(u32, String)> = Vec::new();
    for line in description.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        // The time leads the line (perhaps after a number: "3. 12:40 Song"), or ends it.
        let spot = [0, 1].into_iter().filter(|i| *i < words.len()).find(|&i| time(words[i]).is_some() && (i == 0 || words[0].trim_end_matches(['.', ')']).bytes().all(|b| b.is_ascii_digit()))).or_else(|| words.len().checked_sub(1).filter(|&i| i > 0 && time(words[i]).is_some()));
        let Some(spot) = spot else { continue };
        let at = time(words[spot]).unwrap_or(0);
        let rest: Vec<&str> = words.iter().enumerate().filter(|(i, _)| *i != spot && !(spot == 1 && *i == 0)).map(|(_, w)| *w).collect();
        let mut title = rest.join(" ");
        // A track number left in front ("03." or "3)") goes too.
        if let Some((num, after)) = title.split_once(' ')
            && num.trim_end_matches(['.', ')']).bytes().all(|b| b.is_ascii_digit())
            && num.ends_with(['.', ')'])
        {
            title = after.to_owned();
        }
        let title = title.trim_matches(EDGES).to_owned();
        if !title.is_empty() {
            list.push((at, title));
        }
    }
    let ordered = list.windows(2).all(|w| w[0].0 < w[1].0);
    let within = length_ms == 0 || list.iter().all(|(at, _)| *at < length_ms);
    if list.len() >= 3 && ordered && within { list } else { Vec::new() }
}

/// Videos matching a search, best first.
pub fn search(query: &str) -> Vec<Track> {
    // YouTube's first page, about 20; more come as the list is scrolled (`search_more`).
    let quick = direct_search(query);
    if !quick.is_empty() {
        return quick;
    }
    let found: Vec<Track> = dump("search", &[], &format!("ytsearch12:{query}")).map(|v| entries(&v).filter_map(track).filter(|t| t.duration_ms > 0).collect()).unwrap_or_default();
    if !found.is_empty() {
        return found;
    }
    // YouTube puts some phrases behind a "confirm your age" wall for anyone not signed
    // in and lists nothing. Its music search has no such wall and finds the same
    // videos, but leaves out their lengths, which are then looked up.
    let url = format!("https://music.youtube.com/search?q={}", encode(query));
    let mut found: Vec<Track> = dump("search", &["--playlist-end", "12"], &url).map(|v| entries(&v).filter_map(track).filter(|t| !t.name.is_empty()).collect()).unwrap_or_default();
    fill_lengths(&mut found);
    found.retain(|t| t.duration_ms > 0);
    found
}

/// Looks up the length of every track that has none, a few videos at a time.
fn fill_lengths(tracks: &mut [Track]) {
    let Ok(pass) = crate::limits::YOUTUBE_MEDIA.gate() else { return };
    let ids: Vec<String> = tracks.iter().filter(|t| t.duration_ms == 0).filter_map(|t| t.uri.strip_prefix("youtube:").map(str::to_owned)).collect();
    let jobs: Vec<_> = ids
        .chunks(2)
        .map(|chunk| {
            asked("lengths");
            let urls: Vec<String> = chunk.iter().map(|id| watch_url(id)).collect();
            let chunk = chunk.to_vec();
            crate::pool::spawn(move || {
                let Ok(out) = crate::procs::output_within(yt_dlp(&pass).args(["--no-warnings", "--ignore-errors", "--skip-download", "--print", "%(id)s %(duration)s"]).arg("--").args(urls), Duration::from_secs(60)) else { return String::new() };
                // (A refusal of the computer here closes the gate, as anywhere: each
                // video's error is said of it, see `saw_error`.)
                let errors = String::from_utf8_lossy(&out.stderr);
                for error in errors.lines().filter(|l| l.contains("ERROR")) {
                    let id = chunk.iter().find(|id| error.contains(id.as_str())).map_or("", String::as_str);
                    saw_error(&pass, id, error);
                }
                String::from_utf8_lossy(&out.stdout).into_owned()
            })
        })
        .collect();
    for job in jobs {
        for line in job.join().unwrap_or_default().lines() {
            let Some((id, secs)) = line.split_once(' ') else { continue };
            if let (Some(t), Ok(secs)) = (tracks.iter_mut().find(|t| t.uri.strip_prefix("youtube:") == Some(id)), secs.parse::<f64>()) {
                t.duration_ms = (secs * 1000.0) as u32;
            }
        }
    }
}

/// YouTube's own endless "mix" for a video: similar songs.
pub fn mix(id: &str) -> Vec<Track> {
    if id.starts_with("soundcloud:") || refused() {
        return Vec::new(); // YouTube has no mix for a SoundCloud track; none asked while refused
    }
    // Kept a day: For You and the queue's own picks both ask for the same song's.
    kept(&format!("mix {id}"), 24, Vec::is_empty, || mix_now(id))
}

fn mix_now(id: &str) -> Vec<Track> {
    if let Some(v) = direct("next", serde_json::json!({ "videoId": id, "playlistId": format!("RD{id}") })) {
        let mut found = Vec::new();
        find(&v, "playlistPanelVideoRenderer", &mut found);
        let tracks: Vec<Track> = found.into_iter().filter_map(|v| listed(v, "longBylineText")).collect();
        if tracks.len() >= 5 {
            return tracks;
        }
    }
    let url = format!("{}&list=RD{id}", watch_url(id));
    dump("search", &["--playlist-end", "50"], &url).map(|v| entries(&v).filter_map(track).collect()).unwrap_or_default()
}

/// The part of a video title worth searching for: no "(Official Video)" and the like.
// ---- Music only: nothing that is not music is ever suggested.

/// What YouTube files each video under, as far as it has been asked: music or not.
static MUSIC: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);

fn music_file() -> std::path::PathBuf {
    config::dir().join("music.json")
}

/// Whether YouTube itself files this video under Music (lectures, gameplay, vlogs and
/// the like are filed elsewhere). `None` when no check could be had to ask it (the
/// allowance spent by others meanwhile, or YouTube holding noobify back): unasked.
fn filed_as_music(id: &str) -> Option<Option<bool>> {
    let pass = player_check(CHECKS_KEPT_FOR_SONGS)?;
    Some(filed_with(&pass, id))
}

/// `filed_as_music`, with a check in hand.
fn filed_with(pass: &crate::limits::Pass, id: &str) -> Option<bool> {
    asked("music");
    let body = serde_json::json!({ "videoId": id, "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en" } } });
    let v = ask_youtube(pass, &format!("{CHECKS_URL}?prettyPrint=false"), Some(&body), 8)?;
    // The same answer says what kind of upload it is, which `video::kind` would
    // otherwise ask again for a song played from it. (Without the video's details it
    // is a refusal, which says nothing.)
    if let Some(details) = v["videoDetails"].as_object() {
        let kind = details.get("musicVideoType").and_then(Value::as_str).map_or(crate::video::Kind::Other, crate::video::Kind::named);
        crate::video::note_kinds([(id.to_owned(), kind)]);
    }
    filed_said(&v)
}

/// What an answer of YouTube Music's player says of a video: music when it files it
/// as any kind of music video (`musicVideoType`), else whether its uploader put it in
/// Music. `None` when it says neither (a refusal). The music check's own verdict,
/// whoever asked the player.
fn filed_said(v: &Value) -> Option<bool> {
    if v["videoDetails"]["musicVideoType"].is_string() {
        return Some(true);
    }
    Some(v["microformat"]["microformatDataRenderer"]["category"].as_str()? == "Music")
}

/// An answer of YouTube Music's player about `id` that was asked for something else
/// (what kind of upload a played song is: `video::kind`) says what the music check
/// would: its verdict is kept, so the check is never asked of that video.
pub(crate) fn player_answered(id: &str, v: &Value) {
    let Some(is) = filed_said(v) else { return };
    let mut all = MUSIC.lock().unwrap();
    let all = all.get_or_insert_with(|| std::fs::read(music_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    if all.insert(id.to_owned(), is) != Some(is) && !cfg!(test) {
        if let Ok(json) = serde_json::to_vec(&*all) {
            let _ = crate::config::save(music_file(), json);
        }
    }
}

/// Which of these videos are music. Each video is asked about once, ever.
fn music_among(ids: &[String]) -> std::collections::HashSet<String> {
    let left = if crate::limits::tag().unchecked { 0 } else { checks_left(CHECKS_KEPT_FOR_SONGS) };
    music_among_with(ids, left, filed_as_music)
}

/// `music_among`, with `left` checks to spend and `ask` to spend them.
fn music_among_with(ids: &[String], left: usize, ask_one: impl Fn(&str) -> Option<Option<bool>> + Sync) -> std::collections::HashSet<String> {
    let (mut yes, mut ask) = (std::collections::HashSet::new(), Vec::new());
    {
        let mut all = MUSIC.lock().unwrap();
        let all = all.get_or_insert_with(|| std::fs::read(music_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
        for id in ids {
            // (Everything on SoundCloud is sound; there is nothing to ask.)
            if id.starts_with("soundcloud:") {
                yes.insert(id.clone());
                continue;
            }
            match all.get(id) {
                Some(true) => drop(yes.insert(id.clone())),
                Some(false) => {}
                None if !ask.contains(id) => ask.push(id.clone()),
                None => {}
            }
        }
    }
    if ask.is_empty() {
        return yes;
    }
    // These checks go to YouTube one video each, so they are kept few: four at a time,
    // within the checks' own allowance less what is kept for the songs played (see
    // `player_check`), the rest asked another hour.
    // What the allowance leaves unasked is shown, as everything is when none is left:
    // only a video YouTube said isn't music is ever left out for want of a check.
    let allowed = left.min(ask.len());
    yes.extend(ask[allowed..].iter().cloned());
    let mut answers: Vec<(String, Option<bool>)> = Vec::new();
    for some in ask[..allowed].chunks(4) {
        let said = crate::pool::scope(|s| {
            let ask_one = &ask_one;
            let jobs: Vec<_> = some.iter().map(|id| s.spawn(move || (id.clone(), ask_one(id)))).collect();
            jobs.into_iter().filter_map(|j| j.join().ok()).collect::<Vec<_>>()
        });
        // One no check could be had for (spent by another list meanwhile, or YouTube
        // holding back) went unasked: shown, as those past the allowance.
        for (id, answer) in said {
            match answer {
                Some(answer) => answers.push((id, answer)),
                None => drop(yes.insert(id)),
            }
        }
    }
    // A video asked about that cannot be checked is left out, unless none of them could
    // be (no connection to the service that says): then nothing is thrown away.
    let down = answers.iter().all(|(_, a)| a.is_none());
    let mut all = MUSIC.lock().unwrap();
    let all = all.get_or_insert_with(Default::default);
    for (id, answer) in answers {
        if let Some(is) = answer {
            all.insert(id.clone(), is);
        }
        if answer.unwrap_or(down) {
            yes.insert(id);
        }
    }
    if let Ok(json) = serde_json::to_vec(&*all) {
        let _ = crate::config::save(music_file(), json);
    }
    yes
}

fn video_id(t: &Track) -> String {
    t.uri.trim_start_matches("youtube:").to_owned()
}

/// What YouTube already said of this video, as kept in `music.json`: never asks, so
/// never spends a player check, and never writes. None for a video not asked about.
/// (Everything on SoundCloud is sound.) For blending uploads (see `blend`), which
/// leave out only what YouTube said isn't music, as the music filter does.
pub fn filed_known(id: &str) -> Option<bool> {
    if id.starts_with("soundcloud:") {
        return Some(true);
    }
    let mut all = MUSIC.lock().unwrap();
    all.get_or_insert_with(|| std::fs::read(music_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).get(id).copied()
}

/// These videos without the ones that are not music.
pub fn music_only(tracks: Vec<Track>) -> Vec<Track> {
    let music = music_among(&tracks.iter().map(video_id).collect::<Vec<_>>());
    tracks.into_iter().filter(|t| music.contains(&video_id(t))).collect()
}

/// These playlists without the ones that are not music. A playlist is judged by the
/// video on its cover; one with a cover of its own, by its first video.
fn music_lists(lists: Vec<Card>) -> Vec<Card> {
    let firsts: Vec<Option<String>> = crate::pool::scope(|s| {
        let jobs: Vec<_> = lists
            .iter()
            .map(|l| {
                s.spawn(move || {
                    let cover = l.art.as_deref().and_then(|a| a.split("/vi/").nth(1)).and_then(|a| a.split('/').next()).filter(|id| id.len() == 11).map(str::to_owned);
                    cover.or_else(|| crate::limits::part("browse", || playlist_kept(&l.id)).first().map(|(t, _)| video_id(t)))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().ok().flatten()).collect()
    });
    let music = music_among(&firsts.iter().flatten().cloned().collect::<Vec<_>>());
    // (A list whose first video couldn't be found, its own cover and its browse failing,
    // is unchecked: shown, as the music filter shows anything it couldn't check.)
    lists.into_iter().zip(firsts).filter(|(_, first)| first.as_ref().is_none_or(|f| music.contains(f))).map(|(l, _)| l).collect()
}

pub(crate) fn long_card(t: &Track) -> Card {
    let (id, secs) = (video_id(t), t.duration_ms / 1000);
    let length = if secs >= 3600 { format!("{} h {} min", secs / 3600, secs % 3600 / 60) } else { format!("{} min", secs / 60) };
    Card { id: watch_url(&id), name: t.name.clone(), sub: format!("{length} · {}", t.artists), art: thumb(&id), date: String::new(), by: Vec::new(), added: 0, explicit: false }
}

/// What is being played a lot right now, around what the listener plays.
#[derive(Default, Clone)]
pub struct Trending {
    /// Songs put up this month that are getting the most plays.
    pub songs: Vec<Card>,
    /// Mashups, edits, remixes and flips.
    pub flips: Vec<Card>,
}

/// Whether `text` credits the artist `name` (both lower case): the name as whole
/// words, not as letters inside another word. A short name is also a common word
/// somewhere ("Ye" is "this" in Hindi, and matched every Hindi title with it), so one
/// of up to four letters has to stand where a credit does: alone, or set off by a
/// dash, "x", "&", a comma, "ft", brackets or the word "remix" and its like.
pub fn credits(text: &str, name: &str) -> bool {
    const BEFORE: [&str; 13] = [" x", "&", ",", "ft.", "ft", "feat.", "feat", "(", "[", "-", "–", "|", "by"];
    const AFTER: [&str; 15] = ["x ", "&", ",", "-", "–", "|", ")", "]", "(", "ft", "feat", "type beat", "remix", "mashup", "edit"];
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    !name.is_empty()
        && text.match_indices(name).any(|(at, _)| {
            let (before, after) = (&text[..at], &text[at + name.len()..]);
            if !edge(before.chars().next_back()) || !edge(after.chars().next()) {
                return false;
            }
            if name.chars().count() > 4 || name.contains(' ') {
                return true;
            }
            let (before, after) = (before.trim_end(), after.trim_start());
            (before.is_empty() || BEFORE.iter().any(|s| before.ends_with(s))) && (after.is_empty() || AFTER.iter().any(|s| after.starts_with(s)))
        })
}

/// `subjects` are the artists (or kinds of music) played lately, `terms` the kinds of
/// music the listener leans to; `heard` is left out of the answer.
/// Words that mark an upload as made for another scene than most listeners here: the
/// regional film and pop labels and languages whose uploads flood YouTube's mixes and
/// trending lists, and their non-stop mashups.
pub const ELSEWHERE: [&str; 24] = ["filmi", "shemaroo", "punjabi", "hindi", "bollywood", "bhojpuri", "haryanvi", "tamil", "telugu", "desi", "marathi", "bengali", "gujarati", "kannada", "malayalam", "urdu", "nepali", "lyrical", "t-series", "zee music", "speed records", "saregama", "tiktok mashup", "nonstop"];

/// Whether `text` (a title with its channel, lower case) is from that other scene: it
/// names one of those, as a word of its own, or is written in an Indian script.
pub fn elsewhere(text: &str) -> bool {
    let word = |w: &str| text.match_indices(w).any(|(at, _)| !text[..at].chars().next_back().is_some_and(char::is_alphanumeric) && !text[at + w.len()..].chars().next().is_some_and(char::is_alphanumeric));
    text.chars().any(|c| ('\u{0900}'..='\u{0DFF}').contains(&c)) || ELSEWHERE.iter().any(|w| word(w))
}

pub fn trending(subjects: &[String], terms: &[&str], heard: &[Track]) -> Trending {
    // YouTube's search filters: put up this month or this year, videos only; `PLAYS`
    // in the name means most played first.
    const MONTH_PLAYS: &str = "CAMSBAgEEAE%3D";
    const YEAR_PLAYS: &str = "CAMSBAgFEAE%3D";
    const MONTH: &str = "EgQIBBAB";
    const FLIP: [&str; 7] = ["mashup", "remix", "edit", "flip", "bootleg", "blend", " x "];
    // Each question: which shelf it is for, what to ask, with which filter, and, when it
    // is about an artist, their name: the answers have to be about them.
    let mut asks: Vec<(usize, String, &str, Option<String>)> = Vec::new();
    for s in subjects.iter().take(5) {
        asks.push((0, s.clone(), MONTH_PLAYS, Some(s.to_lowercase())));
    }
    for t in terms.iter().take(3) {
        asks.push((0, (*t).to_owned(), MONTH, None));
    }
    // Mashups and remixes are asked for by artist only. Asked for by kind of music
    // ("house mashup"), what comes back is whatever was uploaded this month, which
    // is mostly throwaway edits nobody chose.
    for s in subjects.iter().take(6) {
        asks.push((1, format!("{s} mashup"), YEAR_PLAYS, Some(s.to_lowercase())));
        asks.push((1, format!("{s} remix"), YEAR_PLAYS, Some(s.to_lowercase())));
    }
    // (Mixes and sets are Home's own shelf, from the artists played: see `long_mixes`.)
    let regional = crate::dig::regional_ok();
    let answers: Vec<Vec<Track>> = crate::pool::scope(|s| {
        let jobs: Vec<_> = asks
            .iter()
            .map(|(shelf, query, filter, about)| {
                s.spawn(move || {
                    let mut found: Vec<(Track, u64)> = search_badged(&if about.is_none() && *shelf == 0 { format!("new {query} songs") } else { query.clone() }, filter)
                        .into_iter()
                        // A popular song has to come from somewhere that stands for it:
                        // the artist's own channel, one YouTube has verified, a label's
                        // own upload, or a video named official. Anyone can put a kind of
                        // music or an artist's name (which is a word in some language)
                        // in a title.
                        .filter(|(t, _, verified, topic)| {
                            *shelf != 0 || *verified || *topic || t.name.to_lowercase().contains("official") || about.as_ref().is_some_and(|a| credits(&t.artists.to_lowercase(), a))
                        })
                        .map(|(t, plays, ..)| (t, plays))
                        .filter(|(t, _)| {
                            let (title, by) = (t.name.to_lowercase(), t.artists.to_lowercase());
                            let fits = match shelf {
                                0 => (60_000..=600_000).contains(&t.duration_ms),
                                // ("Type beats" are instrumentals for sale, not edits of a song.)
                                1 => (60_000..=600_000).contains(&t.duration_ms) && FLIP.iter().any(|w| title.contains(w)) && !title.contains("type beat"),
                                _ => t.duration_ms >= 1_200_000,
                            };
                            // Asked for by kind of music, the most played uploads anywhere are
                            // mostly from India's far larger audience. What is trending is kept
                            // to the English-speaking world: Latin script, none of the usual
                            // signs of that scene, and enough plays to count as popular;
                            // unless that scene is the listener's own (see `dig::regional_ok`).
                            // (An artist the listener plays is never held to this.)
                            let local = || !(title.clone() + &by).chars().any(|c| c.is_alphabetic() && c as u32 > 0x24F) && !ELSEWHERE.iter().any(|w| title.contains(w) || by.contains(w));
                            // Songs made by a machine are nobody's find.
                            let made_up = credits(&title, "ai") || credits(&by, "ai") || title.contains("ai cover") || title.contains("ai remix") || title.contains("ai hit");
                            fits && !made_up
                                && match about {
                                    Some(a) => credits(&title, a) || credits(&by, a),
                                    None => regional || local(),
                                }
                        })
                        .collect();
                    // YouTube's own order (asked as a viewer in the USA) is kept; sorting
                    // by plays was tried and puts the biggest audience first again. An
                    // edit of an artist's song needs fewer plays to be worth showing
                    // than a song that is meant to be popular.
                    found.retain(|(_, plays)| *plays >= if about.is_none() { 20_000 } else { 5_000 });
                    found.into_iter().take(6).map(|(t, _)| t).collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_default()).collect()
    });
    // The answers take turns, so no one artist or kind of music fills a shelf.
    let shelf = |which: usize| -> Vec<Track> {
        let mine: Vec<&Vec<Track>> = asks.iter().zip(&answers).filter(|(a, _)| a.0 == which).map(|(_, found)| found).collect();
        let mut out: Vec<Track> = Vec::new();
        for i in 0..6 {
            for t in mine.iter().filter_map(|found| found.get(i)) {
                if !heard.iter().chain(&out).any(|k| k.uri == t.uri) && out.iter().filter(|k| k.artists == t.artists).count() < 2 {
                    out.push(t.clone());
                }
            }
        }
        music_only(out).into_iter().take(24).collect()
    };
    crate::pool::scope(|s| {
        let (songs, flips) = (s.spawn(|| shelf(0)), s.spawn(|| shelf(1)));
        let songs = songs.join().unwrap_or_default();
        let flips: Vec<Track> = flips.join().unwrap_or_default().into_iter().filter(|t| !songs.iter().any(|k| k.uri == t.uri)).collect();
        Trending { songs: songs.iter().map(video_card).collect(), flips: flips.iter().map(video_card).collect() }
    })
}

pub fn topic(title: &str) -> String {
    title.split(['(', '[', '|']).next().unwrap_or(title).trim().to_owned()
}

use crate::http::encode;

/// Long uploads (20 minutes or more) about `topic` (an artist, or a kind of music):
/// DJ sets and mixes of their songs. Each has to be YouTube's Music, name the topic,
/// read as a mix or a set, and have been played: a search for "<artist> mix" also
/// answers with long videos about anything (a boat refit, a rollercoaster), AI-made
/// mixes and endless regional mashups. When YouTube cannot say which are music, none
/// are shown rather than all.
pub fn long_mixes(topic: &str) -> Vec<Card> {
    music_only(long_sets_found(topic)).iter().map(long_card).collect()
}

/// What `long_mixes` finds for `topic` before any of it is checked for being music: for
/// a crate opened, which asks about them within its own few checks (`dig::crate_rows`)
/// and shows only those YouTube is known to file as music.
pub fn long_sets_found(topic: &str) -> Vec<Track> {
    // YouTube's search filter: videos only, over 20 minutes.
    const LONG: &str = "EgQQARgC";
    let about = topic.to_lowercase();
    let regional = crate::dig::regional_ok();
    search_with(&format!("{topic} mix"), LONG)
        .into_iter()
        .filter(|(t, plays)| {
            let (title, by) = (t.name.to_lowercase(), t.artists.to_lowercase());
            *plays >= 10_000
                && t.duration_ms >= 1_200_000
                && is_mix_title(&title)
                && (credits(&title, &about) || credits(&by, &about))
                && (regional || !elsewhere(&format!(" {title} {by} ")))
        })
        .map(|(t, _)| t)
        .collect()
}

/// Whether a long video's title (lower case) says it is a mix or a set of songs, and
/// nothing that marks it as something else (an episode, a podcast, a review) or as
/// made by a machine.
pub fn is_mix_title(title: &str) -> bool {
    const MIX: [&str; 12] = ["mix", "set", "dj ", "live at", "boiler room", "b2b", "best of", "greatest hits", "playlist", "full album", "megamix", "medley"];
    const NOT: [&str; 22] = [" ai ", "ai mix", "ai music", "ai generated", "suno", "nonstop", "non stop", "non-stop", "jukebox", "episode", " ep ", "ep.", "podcast", "interview", "reaction", "vlog", "transformation", "explained", "documentary", "gameplay", "review", "tutorial"];
    let padded = format!(" {title} ");
    let word = |w: &str| padded.match_indices(w).any(|(at, _)| !padded[..at].chars().next_back().is_some_and(char::is_alphanumeric) && !padded[at + w.len()..].chars().next().is_some_and(|c| c.is_alphanumeric() && c != 'e' && c != 's'));
    MIX.iter().any(|w| word(w.trim()) || padded.contains(w)) && !NOT.iter().any(|w| padded.contains(w))
}

pub fn video_card(t: &Track) -> Card {
    if is_record(&t.uri) {
        return crate::catalog::song_card(t);
    }
    let id = t.uri.trim_start_matches("youtube:");
    if is_sound(&t.uri) {
        // Marked, so it is plain where a cover leads.
        return Card { id: watch_url(id), name: t.name.clone(), sub: format!("SoundCloud · {}", t.artists), art: t.art_big.clone().or(t.art.clone()), date: String::new(), by: Vec::new(), added: 0, explicit: false };
    }
    Card { id: watch_url(id), name: t.name.clone(), sub: t.artists.clone(), art: thumb(id), date: String::new(), by: Vec::new(), added: 0, explicit: false }
}

/// What YouTube adds to Home.
#[derive(Default, Clone)]
pub struct HomeShelves {
    /// Songs around what was played lately, by artists the listener was not just playing.
    pub finds: Vec<Card>,
    /// DJ sets and long mixes around the artist played last.
    pub long: Vec<Card>,
    pub playlists: Vec<Card>,
    /// More like the video saved last: its title, and the songs.
    pub saved: Option<(String, Vec<Card>)>,
}

/// Builds Home's YouTube shelves from the songs played lately (`seeds`, newest first,
/// from either service) and the videos saved here. Everything is asked for at once.
pub fn home_shelves(seeds: &[Track]) -> HomeShelves {
    crate::limits::labelled("shelves", || home_shelves_now(seeds))
}

fn home_shelves_now(seeds: &[Track]) -> HomeShelves {
    let saved = saved();
    let lead = |t: &Track| t.artists.split([',', '&']).next().unwrap_or_default().trim().to_lowercase();
    let heard: std::collections::HashSet<String> = seeds.iter().chain(&saved).map(lead).collect();
    let is_saved = |t: &Track| saved.iter().any(|s| s.uri == t.uri);
    // Uploads of the very songs just played (often on someone else's channel, with the
    // artist only in the title) are not finds either.
    let titles: Vec<String> = seeds.iter().map(|t| t.name.to_lowercase()).collect();
    let known = |t: &Track| {
        let title = t.name.to_lowercase();
        heard.contains(&lead(t)) || titles.iter().any(|n| title.contains(n.as_str())) || heard.iter().any(|a| a.len() > 2 && title.contains(a.as_str()))
    };
    // A recently played song as a YouTube video to start a mix from.
    let video_of = |t: &Track| -> Option<String> {
        if is_video(&t.uri) {
            return Some(t.uri.trim_start_matches("youtube:").to_owned());
        }
        // (Kept three days, as searches are: the same songs are played again and again.)
        let words = format!("{} {}", t.artists, t.name);
        let id = kept(&format!("video of {}", words.trim().to_lowercase()), 72, String::is_empty, || direct_search(&words).first().map(|t| t.uri.trim_start_matches("youtube:").to_owned()).unwrap_or_default());
        Some(id).filter(|id| !id.is_empty())
    };
    // For a video the uploader is often not the artist; the title says who is.
    // (A mix channel's name is no subject at all; `subject` says what such a video is.)
    // The shelves are about everything played lately, not the last song alone: the
    // artists (or kinds of music) of the last dozen take turns.
    let mut subjects: Vec<String> = Vec::new();
    for s in seeds.iter().filter_map(crate::dig::subject) {
        if subjects.len() < 6 && !subjects.iter().any(|k| k.eq_ignore_ascii_case(&s)) {
            subjects.push(s);
        }
    }
    // A few from each subject in turn, without the same cover twice (the same album
    // is often put up as several playlists).
    let in_turn = |found: Vec<Vec<Card>>, each: usize| -> Vec<Card> {
        let mut out: Vec<Card> = Vec::new();
        for i in 0..each {
            for c in found.iter().filter_map(|f| f.get(i)) {
                if !out.iter().any(|k| k.id == c.id || (c.art.is_some() && k.art == c.art) || k.name.eq_ignore_ascii_case(&c.name)) {
                    out.push(c.clone());
                }
            }
        }
        out
    };
    let cap = crate::blend::home_cap();
    let allowed_mods: Vec<&'static str> = seeds.iter().flat_map(crate::dig::track_modifiers).collect();
    let regional = crate::dig::regional_ok();
    let heard_songs: Vec<Track> = seeds.iter().chain(&saved).cloned().collect();
    crate::pool::scope(|s| {
        let mixes: Vec<_> = seeds.iter().take(5).map(|seed| s.spawn(|| music_only(video_of(seed).map(|id| mix(&id)).unwrap_or_default()))).collect();
        let long: Vec<_> = subjects.iter().take(5).map(|about| s.spawn(move || long_mixes(about))).collect();
        let lists: Vec<_> = subjects.iter().map(|about| s.spawn(move || playlists(about))).collect();
        let more = s.spawn(|| more_like(&saved).map(|last| (last.name.clone(), music_only(mix(last.uri.trim_start_matches("youtube:"))))));
        // What blending may add (see `blend`): SoundCloud's finds around the artist
        // played last (one search, no YouTube at all), and live takes, unreleased cuts
        // and remixes of artists just played that YouTube already said are music.
        let sound = s.spawn(|| match (cap, seeds.first()) {
            (1.., Some(seed)) => crate::blend::home_sound(seed, &heard_songs, &allowed_mods, regional),
            _ => Vec::new(),
        });
        let mixes: Vec<Vec<Track>> = mixes.into_iter().map(|j| j.join().unwrap_or_default()).collect();
        // The mixes take turns; one song per artist, and none by artists just played
        // but the few versions blending lets in.
        let mut artists = std::collections::HashSet::new();
        let mut finds = Vec::new();
        let mut blended = 0;
        for i in 0..mixes.iter().map(Vec::len).max().unwrap_or(0) {
            for t in mixes.iter().filter_map(|m| m.get(i)) {
                if is_saved(t) || finds.len() >= 24 {
                    continue;
                }
                let relaxed = known(t) && blended < cap && crate::blend::home_relaxed(t, seeds, &allowed_mods, regional);
                if (!known(t) || relaxed) && artists.insert(lead(t)) {
                    blended += usize::from(relaxed);
                    finds.push(video_card(t));
                }
            }
        }
        // SoundCloud's finds, spread through the shelf, within what is left of the cap.
        for (k, t) in sound.join().unwrap_or_default().into_iter().take(cap.saturating_sub(blended)).enumerate() {
            let card = video_card(&t);
            if !finds.iter().any(|f: &Card| f.id == card.id) {
                finds.insert((2 + k * 6).min(finds.len()), card);
            }
        }
        finds.truncate(24);
        let saved_shelf = more.join().ok().flatten().map(|(name, songs)| {
            let cards: Vec<Card> = songs.iter().filter(|t| !is_saved(t) && !finds.iter().any(|f| f.id == video_card(t).id)).take(20).map(video_card).collect();
            (topic_of(&name), cards)
        });
        let long = in_turn(long.into_iter().map(|j| j.join().unwrap_or_default()).collect(), 4);
        let playlists = in_turn(lists.into_iter().map(|j| j.join().unwrap_or_default()).collect(), 4);
        HomeShelves { finds, long, playlists, saved: saved_shelf.filter(|(_, c)| !c.is_empty()) }
    })
}

/// Videos matching `query` with how many times each has been played, in YouTube's order.
pub fn search_counted(query: &str) -> Vec<(Track, u64)> {
    search_with(query, VIDEOS)
}

/// YouTube's Videos filter (see `search_with`).
const VIDEOS: &str = "EgIQAQ%3D%3D";

/// The same, put up within the last year.
pub fn search_recent(query: &str) -> Vec<(Track, u64)> {
    search_with(query, "EgQIBRAB")
}

/// A search through one of YouTube's filters (`params`, as its own pages send them).
fn search_with(query: &str, params: &str) -> Vec<(Track, u64)> {
    search_badged(query, params).into_iter().map(|(t, plays, ..)| (t, plays)).collect()
}

/// The same, each with whether the channel it is on is one YouTube has verified as
/// an artist's own (the note beside the name; the plain tick only says "well known").
/// And whether the channel is a catalogue one ("Artist - Topic"), which the name shown
/// leaves out and matching has to know (a song's own channel counts for more).
fn search_badged(query: &str, params: &str) -> Vec<(Track, u64, bool, bool)> {
    // Kept three days (behind matching songs, official videos, playlists and trending,
    // which ask the same words again and again).
    kept(&format!("search {params} {}", query.trim().to_lowercase()), 72, Vec::is_empty, || search_badged_now(query, params))
}

fn search_badged_now(query: &str, params: &str) -> Vec<(Track, u64, bool, bool)> {
    let Some(v) = direct("search", serde_json::json!({ "query": query, "params": params })) else { return Vec::new() };
    let mut found = Vec::new();
    find(&v, "videoRenderer", &mut found);
    found
        .into_iter()
        .filter_map(|v| {
            let views: String = v["viewCountText"]["simpleText"].as_str()?.chars().filter(char::is_ascii_digit).collect();
            let verified = v["ownerBadges"].as_array().is_some_and(|b| b.iter().any(|b| b["metadataBadgeRenderer"]["style"].as_str().is_some_and(|s| s.contains("VERIFIED_ARTIST"))));
            let topic = v["ownerText"]["runs"][0]["text"].as_str().is_some_and(|by| by.ends_with(" - Topic"));
            Some((listed(v, "ownerText")?, views.parse().ok()?, verified, topic))
        })
        .collect()
}

fn topic_of(title: &str) -> String {
    topic(title)
}

/// "304K views" as a number.
fn count(text: &str) -> Option<u64> {
    let figure = text.split_whitespace().next()?.replace(',', "");
    let (digits, times) = match figure.chars().last()? {
        'K' => (&figure[..figure.len() - 1], 1e3),
        'M' => (&figure[..figure.len() - 1], 1e6),
        'B' => (&figure[..figure.len() - 1], 1e9),
        _ => (figure.as_str(), 1.0),
    };
    Some((digits.parse::<f64>().ok()? * times) as u64)
}

/// The words of row `row`, part `part`, under one of YouTube's newer list entries.
fn lockup_text(v: &Value, row: usize, part: usize) -> &str {
    v["metadata"]["lockupMetadataViewModel"]["metadata"]["contentMetadataViewModel"]["metadataRows"][row]["metadataParts"][part]["text"]["content"].as_str().unwrap_or_default()
}

/// Playlists matching `topic`, as YouTube lists them: its raw answer, before the
/// music filter, kept a day (Home's crates and scenes, their covers and the shelves
/// of the artists played ask the same few topics over and over). Kept by the words,
/// lower case. Nothing is kept of a request refused or unanswered (see `kept`), and
/// the music filter runs on what is kept exactly as on a fresh answer.
fn direct_playlists(topic: &str) -> Vec<Card> {
    kept(&format!("lists-{}", topic.trim().to_lowercase()), 24, Vec::is_empty, || direct_playlists_now(topic))
}

fn direct_playlists_now(topic: &str) -> Vec<Card> {
    // `EgIQAw==` is YouTube's "playlists only" filter.
    let Some(v) = direct("search", serde_json::json!({ "query": topic, "params": "EgIQAw%3D%3D" })) else { return Vec::new() };
    let mut found = Vec::new();
    find(&v, "lockupViewModel", &mut found);
    found
        .into_iter()
        .filter_map(|l| {
            let id = l["contentId"].as_str().filter(|id| id.starts_with("PL"))?;
            let name = l["metadata"]["lockupMetadataViewModel"]["title"]["content"].as_str()?;
            let art = l["contentImage"]["collectionThumbnailViewModel"]["primaryThumbnail"]["thumbnailViewModel"]["image"]["sources"][0]["url"].as_str().map(str::to_owned);
            let by = lockup_text(l, 0, 0);
            Some(Card { id: format!("https://www.youtube.com/playlist?list={id}"), name: name.to_owned(), sub: if by.is_empty() { "Playlist".into() } else { by.to_owned() }, art, date: String::new(), by: Vec::new(), added: 0, explicit: false })
        })
        .take(14)
        .collect()
}

/// `playlist_counted`, kept a day: for the playlists Home, the crates and the music
/// filter look into, never for a playlist the listener opens (that is always asked
/// anew, see `playlist_counted`).
pub fn playlist_kept(url: &str) -> Vec<(Track, u64)> {
    kept(&format!("list-{url}"), 24, Vec::is_empty, || playlist_counted(url))
}

/// The songs in a playlist (the first hundred) with how many times each has been played,
/// asked now.
pub fn playlist_counted(url: &str) -> Vec<(Track, u64)> {
    let Some(id) = url.split("list=").nth(1) else { return Vec::new() };
    let Some(v) = direct("browse", serde_json::json!({ "browseId": format!("VL{id}") })) else { return Vec::new() };
    let mut found = Vec::new();
    find(&v, "lockupViewModel", &mut found);
    found.into_iter().filter_map(|l| Some((browse::lockup(l).filter(|t| t.duration_ms > 0)?, count(lockup_text(l, 1, 0))?))).collect()
}

/// Playlists matching `topic`, as YouTube lists them, none checked for being music:
/// for a picture of a kind of music (a crate's cover), which a check of each list
/// would cost more of the hour's checks than it is worth (see `CHECKS_KEPT_FOR_SONGS`).
pub fn playlists_listed(topic: &str) -> Vec<Card> {
    direct_playlists(topic)
}

/// Playlists matching `topic`.
pub fn playlists(topic: &str) -> Vec<Card> {
    playlists_from(direct_playlists(topic), || {
        // (Counted by `dump`, once it is really asked: not here as well, nor when it isn't.)
        // `sp=EgIQAw==` is YouTube's "playlists only" search filter.
        let url = format!("https://www.youtube.com/results?search_query={}&sp=EgIQAw%253D%253D", encode(topic));
        let Ok(v) = dump("search", &["--playlist-end", "12"], &url) else { return Vec::new() };
        entries(&v)
            .filter_map(|e| {
                let url = e["url"].as_str().filter(|u| u.contains("list="))?;
                let art = e["thumbnails"].as_array().and_then(|t| t.last()).and_then(|t| t["url"].as_str()).map(str::to_owned);
                let by = channel(e);
                Some(Card { id: url.to_owned(), name: text(&e["title"]), sub: if by.is_empty() { "Playlist".into() } else { by }, art, date: String::new(), by: Vec::new(), added: 0, explicit: false })
            })
            .collect()
    })
}

/// The playlists a search `found`, or, when it found none, those yt-dlp lists for it
/// (`fallback`, asked only then): either way only the ones that are music
/// (`music_lists`).
fn playlists_from(found: Vec<Card>, fallback: impl FnOnce() -> Vec<Card>) -> Vec<Card> {
    let found = if found.is_empty() { fallback() } else { found };
    if found.is_empty() {
        return found;
    }
    music_lists(found)
}

// ---- Saved videos: kept next to the rest of Noobify's settings.

fn store() -> std::path::PathBuf {
    config::dir().join("youtube.json")
}

static SAVED: crate::store::Store<Vec<Track>> = crate::store::Store::library(store, "your liked songs");

fn times_file() -> std::path::PathBuf {
    config::dir().join("liked-times.json")
}

static TIMES: crate::store::Store<std::collections::HashMap<String, u64>> = crate::store::Store::new(times_file, "when your songs were liked");

/// The song Home's "More like" shelf starts from: the newest liked here (`saved` is
/// newest first) that is a YouTube video. Only a video starts a mix (see `mix`): a
/// SoundCloud song, a record (`deezer:`, `discogs:`) or a song on this PC left the shelf
/// empty.
fn more_like(saved: &[Track]) -> Option<&Track> {
    saved.iter().find(|t| is_video(&t.uri))
}

pub fn saved() -> Vec<Track> {
    SAVED.read(Vec::clone)
}

/// Whether any song liked here could start a radio (see `radio::usable`).
pub fn saved_usable() -> bool {
    SAVED.read(|s| s.iter().any(crate::radio::usable))
}

/// When each song in `saved` (newest first) was liked here, in unix seconds, so the
/// Liked Songs page can put them among Spotify's liked songs by date. Kept beside the
/// list since this, in `liked-times.json`. A song liked before has no time of its own:
/// its audio came into the song bank when it was liked, so that's when; and the times
/// never go against the list's own order (each no later than the one liked after it).
/// The times worked out are kept, so they don't change.
pub fn saved_times(saved: &[Track]) -> Vec<u64> {
    let worked_out = TIMES.edit_if(|known| {
        let before = known.len();
        let mut out = Vec::with_capacity(saved.len());
        let mut newer = crate::now_secs();
        for t in saved {
            let at = known.get(&t.uri).copied().or_else(|| {
                let file = banked_file(t)?;
                file.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_secs())
            });
            let at = at.unwrap_or(newer).min(newer);
            known.insert(t.uri.clone(), at);
            out.push(at);
            newer = at;
        }
        let changed = known.len() != before;
        if changed {
            known.retain(|uri, _| saved.iter().any(|t| t.uri == *uri));
        }
        (out, changed)
    });
    // (The file can't be read just now: each in the list's order, as liked now.)
    worked_out.unwrap_or_else(|| vec![crate::now_secs(); saved.len()])
}

/// Likes `track` here (at the top of the list, noting when: see `saved_times`), or
/// unlikes it. Gives the list as it is now.
pub fn set_saved(track: &Track, on: bool) -> Vec<Track> {
    if on {
        TIMES.edit(|known| known.insert(track.uri.clone(), crate::now_secs()));
    }
    SAVED.edit(|saved| {
        saved.retain(|t| t.uri != track.uri);
        if on {
            saved.insert(0, track.clone());
        }
    });
    crate::taste::invalidate_library();
    saved()
}

/// The liked song `t` as it is now (a file of this PC's whose details or cover were
/// changed: see `local::spread`), where it was in the list. Kept only when it changed;
/// false when it isn't liked, or was the same already.
pub fn refresh_saved(t: &Track) -> bool {
    SAVED
        .edit_if(|saved| {
            let mut changed = false;
            for x in saved.iter_mut().filter(|x| x.uri == t.uri) {
                let was = serde_json::to_string(&*x).unwrap_or_default();
                *x = t.clone();
                changed |= serde_json::to_string(&*x).unwrap_or_default() != was;
            }
            (changed, changed)
        })
        .unwrap_or(false)
}

// ---- YouTube songs in playlists. Spotify's playlists can only hold Spotify songs, so
// the YouTube songs added to one are kept here, by playlist, and shown with it.

fn extras_store() -> std::path::PathBuf {
    config::dir().join("playlist-extras.json")
}

static EXTRAS: crate::store::Store<std::collections::HashMap<String, Vec<Track>>> = crate::store::Store::library(extras_store, "the songs added to your playlists");

/// Changes every song added to any playlist here (kept only when one changed).
pub fn edit_every_extra(mut change: impl FnMut(&mut Track)) {
    EXTRAS.edit_if(|all| {
        let mut changed = false;
        for t in all.values_mut().flatten() {
            let was = serde_json::to_string(&*t).unwrap_or_default();
            change(t);
            changed |= serde_json::to_string(&*t).unwrap_or_default() != was;
        }
        ((), changed)
    });
}

/// The YouTube songs added to the playlist `id`, oldest first.
pub fn extras(id: &str) -> Vec<Track> {
    EXTRAS.read(|all| all.get(id).cloned().unwrap_or_default())
}

/// Every song added to any playlist here (local playlists and playlist extras).
pub fn all_extras() -> Vec<Track> {
    EXTRAS.read(|all| all.values().flatten().cloned().collect())
}

/// Whether any song added to the playlist `id` here could start a radio (see
/// `radio::usable`).
pub fn extras_usable(id: &str) -> bool {
    EXTRAS.read(|all| all.get(id).is_some_and(|list| list.iter().any(crate::radio::usable)))
}

/// The playlists `uri` was added to here, by id.
pub fn added_to(uri: &str) -> std::collections::HashSet<String> {
    EXTRAS.read(|all| all.iter().filter(|(_, list)| list.iter().any(|t| t.uri == uri)).map(|(id, _)| id.clone()).collect())
}

/// How many songs were added here to each playlist, by id.
pub fn added_counts() -> std::collections::HashMap<String, usize> {
    EXTRAS.read(|all| all.iter().map(|(id, list)| (id.clone(), list.len())).collect())
}

/// The cover of the first song added to each playlist that has one, by playlist id.
pub fn first_covers() -> std::collections::HashMap<String, String> {
    EXTRAS.read(|all| all.iter().filter_map(|(id, list)| Some((id.clone(), list.iter().find_map(|t| t.art.clone())?))).collect())
}

/// Changes one playlist's YouTube songs and saves the result.
pub fn edit_extras(id: &str, change: impl FnOnce(&mut Vec<Track>)) {
    EXTRAS.edit(|all| {
        let list = all.entry(id.to_owned()).or_default();
        change(list);
        if list.is_empty() {
            all.remove(id);
        }
    });
    crate::taste::invalidate_library();
}

// ---- Playback: yt-dlp finds the audio stream, ffmpeg decodes it, and the samples
// go to the same kind of audio output Spotify playback uses.

pub enum Event {
    Playing(u32),
    Paused(u32),
    Ended,
    Failed(String),
    /// Whose doing the failure about to be said (`Failed`) was, for the player to go
    /// on by (see `resilience`): said just before it, by a song being played only.
    Fault(crate::resilience::Failure),
    /// What came of the song before this PC went offline has played; the rest waits
    /// for the internet. The music moves on (no song's failure, nor its end).
    Cut,
    /// How long the song's audio really is (ms), read from its whole file once all of
    /// it is here (at its start for one banked or on this PC, else as its download
    /// ends): said once. The catalogue's length can be seconds off.
    Length(u32),
}

/// How long the music stays quiet after what came of a song cut off by going offline,
/// before moving on.
#[cfg(not(test))]
const OFFLINE_QUIET: Duration = Duration::from_secs(10);
#[cfg(test)]
const OFFLINE_QUIET: Duration = Duration::from_millis(100);

#[derive(Default)]
struct Ctl {
    stop: AtomicBool,
    paused: AtomicBool,
    seek: Mutex<Option<u32>>,
    /// The running decoder, so a seek or stop can interrupt it at once.
    decoder: Mutex<Option<Child>>,
    /// Staged to take over from the sound playing (see `play_staged`).
    staged: AtomicBool,
    /// How it takes over the speakers once let go (see `Playback::crossfade_in`):
    /// fading in over the song playing, or (`None`) at once.
    fade: Mutex<Option<crate::output::TransitionSpec>>,
    /// The song's audio, while it plays (not held by this, so a song skipped past is
    /// still let go of: see `let_go`).
    cache: Mutex<std::sync::Weak<Cache>>,
    /// How long the song's whole file is (ms, read from it: see `Playback::probe`), 0
    /// until known.
    length_ms: AtomicU32,
    probing: AtomicBool,
    /// The song's file was read and its length couldn't be: it isn't read again.
    unprobable: AtomicBool,
    /// A staged sound let go (see `Playback::crossfade_in`): it takes the speakers over,
    /// playing or paused as `paused` says (released while paused, it stays paused).
    released: AtomicBool,
    /// The blend it is coming in over is to end now (see `Playback::hurry`).
    hurry: AtomicBool,
    /// The speakers it plays through (a seam's preview has its own: see `play_preview`).
    lane: crate::output::Lane,
}

impl Ctl {
    fn interrupt(&self) {
        if let Some(child) = self.decoder.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }

    /// What reading the length of the song's file found (see `Playback::probe`): none,
    /// and it is never read again.
    fn found_length(&self, ms: Option<u32>) {
        match ms {
            Some(ms) => self.length_ms.store(ms, Ordering::Relaxed),
            None => self.unprobable.store(true, Ordering::Relaxed),
        }
    }
}

/// See `Playback::probe`.
fn probe_whole(ctl: &Arc<Ctl>) {
    let Some(cache) = ctl.cache.lock().unwrap().upgrade().filter(|c| c.done.load(Ordering::Relaxed) && c.whole.load(Ordering::Relaxed)) else { return };
    if ctl.probing.swap(true, Ordering::Relaxed) {
        return;
    }
    let (ctl, path) = (ctl.clone(), cache.path.clone());
    drop(cache);
    crate::pool::spawn(move || ctl.found_length(file_length(&path)));
}

/// Whether the length of the song's whole file is to be said now (see `Event::Length`):
/// once read, and not said already. Not read yet, it is asked for once all is here.
fn length_to_say(ctl: &Arc<Ctl>, said: &mut bool) -> Option<u32> {
    if *said {
        return None;
    }
    let ms = ctl.length_ms.load(Ordering::Relaxed);
    if ms == 0 {
        if !ctl.unprobable.load(Ordering::Relaxed) {
            probe_whole(ctl);
        }
        return None;
    }
    *said = true;
    Some(ms)
}

/// One playing video. Dropping it stops the sound.
pub struct Playback(Arc<Ctl>);

impl Playback {
    /// A playback of nothing, for tests of what holds one.
    #[cfg(test)]
    pub(crate) fn idle_for_tests() -> Self {
        Playback(Arc::new(Ctl::default()))
    }

    /// A playback of a song all here, `length_ms` long as read from its file, for tests
    /// of what looks ahead in one (with its audio, which it is whole only while held).
    #[cfg(test)]
    pub(crate) fn whole_for_tests(length_ms: u32) -> (Self, Arc<Cache>) {
        let cache = Arc::new(Cache { done: AtomicBool::new(true), whole: AtomicBool::new(true), ..Default::default() });
        let ctl = Ctl { cache: Mutex::new(Arc::downgrade(&cache)), length_ms: AtomicU32::new(length_ms), ..Default::default() };
        (Playback(Arc::new(ctl)), cache)
    }

    pub fn pause(&self, paused: bool) {
        self.0.paused.store(paused, Ordering::Relaxed);
    }

    /// Ends the blend this is coming in over, within a tenth of a second and without a
    /// step (crossfade turned off as it plays: see `output::Deck::hurry`).
    pub fn hurry(&self) {
        self.0.hurry.store(true, Ordering::Relaxed);
    }

    #[cfg(test)]
    pub(crate) fn hurried(&self) -> bool {
        self.0.hurry.load(Ordering::Relaxed)
    }

    pub fn seek(&self, ms: u32) {
        *self.0.seek.lock().unwrap() = Some(ms);
        self.0.interrupt();
    }

    /// Lets a sound got ready by `play_crossfade` (or `play_staged`) go: it takes over
    /// the speakers, rising over the song playing as that fades out (`fade`), or at once.
    /// `paused` (the listener paused meanwhile), it takes them over paused: both songs
    /// are held where they are until played on.
    pub fn crossfade_in(&self, fade: Option<crate::output::TransitionSpec>, paused: bool) {
        *self.0.fade.lock().unwrap() = fade;
        self.0.paused.store(paused, Ordering::SeqCst);
        self.0.released.store(true, Ordering::SeqCst);
    }

    /// Whether it was paused (or is held before its start).
    pub fn paused(&self) -> bool {
        self.0.paused.load(Ordering::Relaxed)
    }

    /// Whether its file's length was read and couldn't be (see `probe`).
    pub fn unprobable(&self) -> bool {
        self.0.unprobable.load(Ordering::Relaxed)
    }

    /// The song's audio, while it plays and all of it is here (see `play_crossfade`).
    pub(crate) fn whole_cache(&self) -> Option<Arc<Cache>> {
        self.0.cache.lock().unwrap().upgrade().filter(|c| c.done.load(Ordering::Relaxed) && c.whole.load(Ordering::Relaxed))
    }

    /// Whether all of the song's audio is here (so its real length can be read).
    pub fn whole(&self) -> bool {
        self.whole_cache().is_some()
    }

    /// The length of the song's whole file (ms), once `probe` has read it; else 0.
    pub fn length_ms(&self) -> u32 {
        self.0.length_ms.load(Ordering::Relaxed)
    }

    /// Reads the length of the song's file (see `file_length`), once all of it is here,
    /// beside the caller: `length_ms` says it once read. Once a playback.
    pub fn probe(&self) {
        probe_whole(&self.0);
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        // (Seen by its thread as it claims the speakers: see `output::Deck::claim`.)
        self.0.stop.store(true, Ordering::SeqCst);
        self.0.interrupt();
    }
}

/// Whether a song is the record as it was made or the cleaned-up one, as its catalogue
/// says: of a record there both ways, which of the two is its match (see `ytm_songs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    Explicit,
    /// Said not to be explicit, by Spotify (`Track::clean`).
    Clean,
    /// Not said: the record as it was made is wanted.
    #[default]
    Unknown,
}

impl Mark {
    fn of(track: &Track) -> Mark {
        match (track.explicit, track.clean) {
            (true, _) => Mark::Explicit,
            (false, true) => Mark::Clean,
            (false, false) => Mark::Unknown,
        }
    }
}

/// What to play: a known video, or the best match for a song from elsewhere.
#[derive(Clone, Debug)]
pub enum Source {
    /// An upload's id, and the song it is ("artist - title" and its length in seconds)
    /// when that is known, so another upload of it can stand in when this one won't play.
    Video(String, Option<(String, u32)>),
    /// Search words ("artist - title"), the song's length in seconds (0 if unknown),
    /// a name to file the audio under, and whether it is the explicit record.
    Match(String, u32, String, Mark),
    /// A file on this computer (a local song): played where it is, never fetched.
    File(std::path::PathBuf),
}

fn debug_output() -> Stdio {
    if crate::args::var_os("NOOBIFY_DEBUG").is_some() { Stdio::inherit() } else { Stdio::null() }
}

/// The audio yt-dlp is asked for: the best, never a preview (a SoundCloud song whose
/// full length is for subscribers is not played).
const AUDIO_FORMAT: &str = "bestaudio[format_id!*=preview]/best[format_id!*=preview]";

/// What yt-dlp is told, to send the audio of `what` (the pages to fetch) to its output.
fn download_args(quick: bool, what: &[String]) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if quick {
        // Without its JavaScript step yt-dlp gets the same best audio for nearly every
        // video in about 2.5 s instead of 8.5 s. `fill` falls back to the full way.
        args.push("--no-js-runtimes".into());
    }
    // SoundCloud's audio comes in pieces (HLS). Left to itself yt-dlp asks again and
    // again for a piece that won't come, skips it, and goes on to the next, to the end
    // of the song, to say only then "The downloaded file is empty". It stops at the
    // first piece that won't come instead.
    if what.iter().any(|page| is_sound_link(page)) {
        args.extend(SOUND_PIECES.map(str::to_owned));
    }
    args.extend(["-f", AUDIO_FORMAT, "-o", "-", "--no-playlist", "--no-warnings", "--quiet", "--"].map(str::to_owned));
    args.extend(what.iter().cloned());
    args
}

/// How yt-dlp fetches the pieces of a SoundCloud song (see `download_args`).
const SOUND_PIECES: [&str; 3] = ["--abort-on-unavailable-fragments", "--fragment-retries", "3"];

/// Whether a song's audio is asked of SoundCloud: its own track, or its upload chosen
/// by hand for a song from elsewhere (see `service_of`).
fn from_sound(source: &Source) -> bool {
    std::ptr::eq(service_of(source), &crate::limits::SOUNDCLOUD)
}

/// What's said of a SoundCloud track that sent no audio at all.
const SOUND_EMPTY: &str = "SoundCloud sent nothing for this track";

/// Why `download` asked nothing.
enum NotAsked {
    /// The upload that fits the song is SoundCloud's, and it was asked for already (it
    /// has one way only, see `ensure_for`) or SoundCloud is limiting noobify: the next
    /// best fit's turn.
    Passed,
    /// Why not, in words.
    Why(String),
}

/// In tests, each download that got as far as being sent: the song's key, and the
/// service whose pass it was sent with.
#[cfg(test)]
pub(crate) static SENT: Mutex<Vec<(String, &'static str)>> = Mutex::new(Vec::new());

/// In tests, each upload so sent for and whether the quick way (see `quick`).
#[cfg(test)]
pub(crate) static WAYS: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());

/// Runs yt-dlp (it knows how to talk to YouTube) and returns its audio output, with
/// the pass it was asked with and the service that is (through its gate: nothing is
/// asked of a service while it limits noobify).
///
/// The pass is the service's that is actually asked. A song matched by search is
/// YouTube's to look for (its gate first, as ever), but the upload that fits it best
/// may be SoundCloud's (see `searched`): that one goes through SoundCloud's gate as
/// well, and is asked with SoundCloud's pass, so what SoundCloud then says (a refusal)
/// is held against SoundCloud and never against YouTube, and SoundCloud is left alone
/// while it limits noobify. `sounds`: the SoundCloud uploads asked for this song
/// already, each asked once. `besides`: the fit asked the first time round, not asked
/// again the second. With the upload asked for, when it is one (not a search).
/// `given_up`: the song was let go of, looked at once the search (which can't be cut
/// short) is over: nothing is noted then, nor any yt-dlp started.
fn download(source: &Source, strict: bool, quick: bool, id_note: Option<&std::path::Path>, sounds: &mut Vec<String>, besides: Option<&str>, given_up: &dyn Fn() -> bool) -> Result<(Child, crate::limits::Pass, &'static crate::limits::Limiter, Option<String>), NotAsked> {
    let mut of = service_of(source);
    let mut pass = of.gate().map_err(|no| NotAsked::Why(no.to_string()))?;
    let base = bank().join(key_of(source));
    // (Which upload it settled on is noted beside the song, or, for the copy that will
    // take a stand-in's place, beside that copy: see `swap_in`.)
    let id_note = id_note.map_or_else(|| base.with_extension("id"), std::path::Path::to_path_buf);
    let chosen = std::fs::read_to_string(base.with_extension("pick")).ok().and_then(|s| s.lines().last().map(|l| l.trim().to_owned())).filter(|id| !id.is_empty());
    // Note which video an automatic match settled on, so "try another" can skip it.
    let note = |mut args: Vec<String>| {
        args.extend(["--no-simulate".into(), "--print-to-file".into(), "%(id)s".into(), id_note.to_string_lossy().into_owned()]);
        args
    };
    let (what, upload): (Vec<String>, Option<String>) = match source {
        // (An upload the listener has swapped for another of the same song plays that.)
        Source::Video(_, Some(_)) | Source::Match(..) if chosen.is_some() => {
            let id = chosen.unwrap_or_default();
            (vec![watch_url(&id)], Some(id))
        }
        Source::Video(id, _) => (vec![watch_url(id)], Some(id.clone())),
        Source::File(_) => return Err(NotAsked::Why("A local file isn't downloaded".into())),
        // The video that fits the song best; if that one would not download, the
        // second time round takes the next best. A fit YouTube said is gone for this
        // computer (see `gone_for_good`) is passed over for the next, and once there
        // are fits nothing else is asked: YouTube's top result for the words may be a
        // cover, a remix or another length, which no fit is.
        Source::Match(query, secs, key, mark) => {
            let fits = ranked(query, *secs, *mark, key, !strict);
            if given_up() {
                return Err(NotAsked::Passed);
            }
            let best = fits.first().cloned();
            let mut open = fits.into_iter().filter(|id| !gone_now(id));
            let next = if strict { open.next() } else { open.find(|id| Some(id) != best.as_ref() && Some(id.as_str()) != besides) };
            match next {
                Some(id) => {
                    // SoundCloud's upload: asked of SoundCloud, through its own gate, once.
                    if is_sound(&id) {
                        if sounds.contains(&id) {
                            return Err(NotAsked::Passed);
                        }
                        if crate::resilience::down(crate::resilience::Provider::SoundCloud) {
                            return Err(NotAsked::Passed);
                        }
                        of = &crate::limits::SOUNDCLOUD;
                        pass = of.gate().map_err(|_| NotAsked::Passed)?;
                        sounds.push(id.clone());
                    }
                    let _ = crate::config::save(&id_note, &id);
                    (vec![watch_url(&id)], Some(id))
                }
                None if best.is_some() => return Err(NotAsked::Passed),
                None => (note(vec![format!("ytsearch1:{query}")]), None),
            }
        }
    };
    // Counted towards YouTube's pace (see `pace`) once it is YouTube that is asked:
    // not SoundCloud's own track, nor its upload fitting or picked for the song, which
    // would make noobify look busy with YouTube when it asked it for nothing.
    if !std::ptr::eq(of, &crate::limits::SOUNDCLOUD) {
        asked("audio");
        crate::limits::flight::quick(quick);
    }
    #[cfg(test)]
    SENT.lock().unwrap().push((key_of(source), pass.service()));
    #[cfg(test)]
    WAYS.lock().unwrap().push((upload.clone().unwrap_or_default(), quick));
    // (One started ahead for the version picked, waiting for its page: see `spare`.)
    if let Some(child) = upload.as_ref().filter(|id| !is_sound(id)).and_then(|id| spare::take(&key_of(source), id, quick)) {
        return Ok((child, pass, of, upload));
    }
    // (A test's own answer for this page: see `FAKE_PAGES`.)
    #[cfg(test)]
    if let Some((page, fake)) = FAKE_PAGES.lock().unwrap().iter().find(|(page, _)| what.iter().any(|w| w.contains(page.as_str()))).cloned() {
        FAKE_ASKED.lock().unwrap().push(page);
        return crate::procs::quiet_cmd(&fake).env("NOOBIFY_WAY", if quick { "quick" } else { "thorough" }).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map(|c| (c, pass, of, upload)).map_err(|e| NotAsked::Why(e.to_string()));
    }
    #[cfg(test)]
    if let Some(fake) = FAKE_DOWNLOAD.lock().unwrap().clone() {
        return crate::procs::quiet_cmd(&fake).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map(|c| (c, pass, of, upload)).map_err(|e| NotAsked::Why(e.to_string()));
    }
    let mut cmd = yt_dlp(&pass);
    cmd.args(download_args(quick, &what))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map(|c| (c, pass, of, upload))
        .map_err(|_| NotAsked::Why(missing()))
}

/// One song's audio in the song bank: a file on disk that is complete, or still
/// arriving. Once a song is in the bank it starts at once and seeks instantly.
#[derive(Default)]
pub struct Cache {
    path: std::path::PathBuf,
    bytes: std::sync::atomic::AtomicU64,
    done: AtomicBool,
    /// What yt-dlp said when nothing arrived.
    why: Mutex<String>,
    /// Nobody wants this song any more (skipped past before it had all come): the
    /// download stops, and what came is thrown away (see `let_go`).
    cancel: AtomicBool,
    /// The yt-dlp sending it, so that letting go of it, or it stalling, stops it at
    /// once: it may sit silent for minutes, and a read of it would wait all that while.
    proc: Mutex<Option<Child>>,
    /// The audio came to its end, as against stopping partway (the download stalled
    /// or failed): only a whole song is kept in the bank.
    whole: AtomicBool,
    /// Nothing came because this PC couldn't reach the internet: "couldn't tell", never
    /// the song's failure (see `net`).
    offline: AtomicBool,
    /// The song being played waits for it (begun for it, or joined by it since: see
    /// `promote`): it never waits behind background work, skips the pause between
    /// tries, and is tried only while there is time left (`deadline`).
    playing: AtomicBool,
    /// The listener started that song themselves (clicked, skipped to).
    listener: AtomicBool,
    /// The uploads asked for this song so far, each by its id: not asked again by
    /// `stand_in`.
    asked: Mutex<Vec<String>>,
    /// Whose doing it was that nothing came, as `why` says it in words (see
    /// `resilience::Failure`): judged where what the service said is read (`fill_by`),
    /// once, and of the song's own upload before any standing in for it.
    fault: Mutex<Option<crate::resilience::Failure>>,
    /// The pieces of SoundCloud's audio wouldn't come and none of it did (see
    /// `pieces_failed`): `fill_by` asks once more, with a fresh playlist.
    again: AtomicBool,
    /// Fetched as a breaker's trial (see `bank_as_trial`): asked for though its
    /// service's breaker is open, and asked once: one yt-dlp, no other way tried, no
    /// second go, nothing standing in. No longer once a song being played waits for it
    /// (`promote`): it is that song's download from then on.
    trial: AtomicBool,
    /// The service that sent what came (see `fill_by`): a trial is answered only by
    /// the service it tries.
    sent: Mutex<Option<&'static crate::limits::Limiter>>,
    /// What came couldn't be written into the bank (its drive full, or gone): this
    /// PC's doing, never the service's.
    disk: AtomicBool,
    /// The song's prepared quick address was turned away with 403: this song skips
    /// quick yt-dlp and goes straight to the thorough way without spending a second strike.
    quick_refused: AtomicBool,
    /// When the player gives up on the song waiting for it (see `player::LIMIT`): no
    /// try is begun that couldn't end before then, so a song that can't be had says why
    /// rather than being cut off by the player's timeout.
    deadline: Mutex<Option<std::time::Instant>>,
}

impl Cache {
    /// How much of the audio has arrived, and whether it has all come (or given up).
    #[cfg(test)]
    pub fn arrived(&self) -> (u64, bool) {
        (self.bytes.load(Ordering::Relaxed), self.done.load(Ordering::Relaxed))
    }
}

/// Whether YouTube is limiting noobify: it now and then answers every download with
/// "Too Many Requests" or "confirm you're not a bot" for a while, and asking again and
/// again only keeps that going. Nothing at all is asked of it then (see `limits`).
pub fn refused() -> bool {
    crate::limits::YOUTUBE_MEDIA.limited()
}

/// Which service a song's audio is asked of: SoundCloud for its own tracks (and its
/// uploads standing in for YouTube's), YouTube for the rest.
fn service_of(source: &Source) -> &'static crate::limits::Limiter {
    match source {
        Source::Video(id, _) if id.starts_with("soundcloud:") => &crate::limits::SOUNDCLOUD,
        // (A song whose upload was chosen by hand plays that one: see `download`.)
        Source::Video(_, Some(_)) | Source::Match(..) if chosen(&key_of(source)).is_some_and(|id| is_sound(&id)) => &crate::limits::SOUNDCLOUD,
        _ => &crate::limits::YOUTUBE_MEDIA,
    }
}

/// The service as the breakers know it (see `resilience`).
fn provider(of: &'static crate::limits::Limiter) -> crate::resilience::Provider {
    if std::ptr::eq(of, &crate::limits::SOUNDCLOUD) { crate::resilience::Provider::SoundCloud } else { crate::resilience::Provider::YouTube }
}

/// The service a song's audio would be asked of; none for a file of this PC's.
pub(crate) fn provider_of(source: &Source) -> Option<crate::resilience::Provider> {
    (!matches!(source, Source::File(_))).then(|| provider(service_of(source)))
}

/// The service the song `source` would be asked of now: none for a file of this PC's
/// or a song whose audio (its own, or a stand-in's) is here already.
pub(crate) fn asked_of(source: &Source) -> Option<crate::resilience::Provider> {
    provider_of(source).filter(|_| !here_now(&key_of(source)))
}

/// Whose doing a failure was, from what yt-dlp said (`error`) when asked of
/// SoundCloud (`sound`) or YouTube. The one judge of it: gone is `gone_for_good` (for
/// SoundCloud's, `sound_locked`), a limit is `refusal_of`, offline is what `net` says
/// now (never guessed from the words alone: a service that can't be reached while
/// this PC is online is the service's), and the rest is the service's for now.
pub(crate) fn fault_of(error: &str, sound: bool) -> crate::resilience::Fault {
    use crate::resilience::Fault;
    if !crate::net::up() {
        Fault::Offline
    } else if refusal_of(error).is_some() {
        Fault::Refused
    } else if offline_error(error) {
        Fault::Passing
    } else if if sound { sound_locked(error) } else { gone_for_good(error) } {
        Fault::Gone
    } else {
        Fault::Passing
    }
}

/// How many of yt-dlp's error lines are kept of one download, the last ones, and how
/// much of each: the last alone often says only that it gave up ("fragment 1 not
/// found"), and the one before holds why (the status the service answered with).
const ERROR_LINES: usize = 8;
const ERROR_LINE: usize = 300;

/// yt-dlp's error lines in what it said, the last `ERROR_LINES`, in order.
fn error_lines(said: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = said.lines().rev().filter(|l| l.contains("ERROR")).take(ERROR_LINES).map(str::trim).collect();
    lines.reverse();
    lines
}

/// Whether yt-dlp gave up because a piece of the audio wouldn't come (SoundCloud's
/// comes in pieces, the first of them asked right after the playlist): its last line
/// says so, never why.
fn pieces_failed(lines: &[&str]) -> bool {
    lines.last().is_some_and(|last| {
        let s = last.to_lowercase();
        s.contains("fragment") && (s.contains("not found") || s.contains("unable to continue"))
    })
}

/// The limit a service said in any of the `lines`: "Too Many Requests" on a piece is
/// said the line before yt-dlp gives up, not in its last.
fn refused_in(lines: &[&str]) -> Option<crate::limits::Why> {
    lines.iter().rev().find_map(|l| refusal_of(l))
}

/// Whose doing a download's failure was, from all of yt-dlp's error `lines` (see
/// `fault_of`), and the line that says it. A limit said anywhere in them is the
/// service's limit. Pieces that wouldn't come for any other reason (403, 404) are the
/// service's for now, never the track gone for good on that word alone: a track whose
/// pieces never come is kept out by failing again while SoundCloud plays others (see
/// `resilience`).
fn judged<'a>(lines: &[&'a str], sound: bool) -> Option<(crate::resilience::Fault, &'a str)> {
    use crate::resilience::Fault;
    let last = *lines.last()?;
    if !crate::net::up() {
        return Some((Fault::Offline, last));
    }
    if let Some(line) = lines.iter().rev().find(|l| refusal_of(l).is_some()).filter(|_| sound || refusal_of(last).is_some()) {
        return Some((Fault::Refused, line));
    }
    if sound && pieces_failed(lines) {
        return Some((Fault::Passing, last));
    }
    Some((fault_of(last, sound), last))
}

/// yt-dlp's words as they are kept on this PC (the trace, `last-failure.txt`): no
/// address beyond its site (a signed address is a key to the audio), nothing of where
/// this PC keeps things, and no longer than `ERROR_LINE` a line.
pub(crate) fn plain(error: &str) -> String {
    // The home folder as this system names it (`config::home_dir`), and `HOME` as well
    // where that says another: a shell on Windows sets both, and either may be written.
    let homes: Vec<String> = [crate::config::home_dir().map(std::path::PathBuf::into_os_string), std::env::var_os("HOME")].into_iter().flatten().map(|h| h.to_string_lossy().into_owned()).collect();
    plain_of(error, &homes, cfg!(windows))
}

/// `plain_with`, each of the folders in `homes` taken out, the longest first (one may
/// be inside another).
fn plain_of(error: &str, homes: &[String], any_case: bool) -> String {
    let mut homes: Vec<&str> = homes.iter().map(String::as_str).collect();
    homes.sort_by_key(|home| std::cmp::Reverse(home.len()));
    let text = homes.iter().fold(error.to_owned(), |text, home| without_home(&text, home, any_case));
    plain_with(&text, None, any_case)
}

/// `plain`, the home folder (`home`) and whether its letters' case counts for nothing
/// (`any_case`: Windows) given.
fn plain_with(error: &str, home: Option<&str>, any_case: bool) -> String {
    // The home folder goes first, from the whole text: its name may have spaces in
    // it, and what names it may write it with either slash (see `without_home`).
    let text = match home {
        Some(home) => without_home(error, home, any_case),
        None => error.to_owned(),
    };
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| {
            let at = word.find("https://").or_else(|| word.find("http://"));
            match at {
                Some(at) => {
                    let site_from = at + word[at..].find("//").map_or(0, |i| i + 2);
                    let site_to = word[site_from..].find(['/', '?', '#']).map_or(word.len(), |i| site_from + i);
                    format!("{}{}", &word[..site_to], if site_to < word.len() { "/\u{2026}" } else { "" })
                }
                None => word.to_owned(),
            }
        })
        .collect();
    let mut line = words.join(" ");
    if line.len() > ERROR_LINE {
        let cut = (0..=ERROR_LINE).rev().find(|i| line.is_char_boundary(*i)).unwrap_or(0);
        line.truncate(cut);
        line.push('\u{2026}');
    }
    line
}

/// `text` with the home folder `home` written as `~` wherever it is named: with the
/// slashes it has, with the other kind, and with each backslash doubled (as a path is
/// written inside quotes); whatever the case of its letters when `any_case`. One too
/// short to be a folder of someone's (`/`, `C:\`) is left: it names nobody.
fn without_home(text: &str, home: &str, any_case: bool) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.chars().count() <= 3 {
        return text.to_owned();
    }
    let mut forms = vec![home.replace('/', "\\").replace('\\', "\\\\"), home.to_owned(), home.replace('\\', "/"), home.replace('/', "\\")];
    forms.sort_by_key(|form| std::cmp::Reverse(form.len()));
    forms.dedup();
    let same = |a: char, b: char| a == b || (any_case && a.to_lowercase().eq(b.to_lowercase()));
    let mut out = text.to_owned();
    for form in forms {
        let form: Vec<char> = form.chars().collect();
        let chars: Vec<char> = out.chars().collect();
        let (mut kept, mut i) = (String::with_capacity(out.len()), 0);
        while i < chars.len() {
            if i + form.len() <= chars.len() && form.iter().zip(&chars[i..]).all(|(f, c)| same(*f, *c)) {
                kept.push('~');
                i += form.len();
            } else {
                kept.push(chars[i]);
                i += 1;
            }
        }
        out = kept;
    }
    out
}

/// What's said of a SoundCloud track whose pieces wouldn't come.
const SOUND_PIECES_FAILED: &str = "SoundCloud wouldn't send this track's audio just now";

/// How long before a SoundCloud download whose pieces wouldn't come is asked once
/// more, with a fresh playlist: a moment, a little longer or shorter each time.
fn again_pause() -> Duration {
    if cfg!(test) {
        return Duration::ZERO;
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    Duration::from_millis(600 + u64::from(nanos % 800))
}

/// Notes whose doing it was that nothing came for `cache`, unless said already.
fn note_fault(cache: &Cache, of: &'static crate::limits::Limiter, fault: crate::resilience::Fault) {
    cache.fault.lock().unwrap().get_or_insert(crate::resilience::Failure::of(provider(of), fault));
}

/// yt-dlp, to ask YouTube or SoundCloud (whichever `pass` is for) one thing. The only
/// way it is ever started for either (its own update asks GitHub, not them), so nothing
/// reaches them while they limit noobify. The tests never start it.
pub(crate) fn yt_dlp(pass: &crate::limits::Pass) -> Command {
    if cfg!(test) {
        #[cfg(test)]
        gate_tests::reached(pass.service());
        return Command::new("noobify-tests-start-no-yt-dlp");
    }
    let mut c = tool("yt-dlp");
    c.args(YT_DLP_ONLY).args(over(pass.of_youtube(), health::ipv4_only()));
    c
}

/// What says which way yt-dlp asks: over IPv4 alone when YouTube answers only so (see
/// `health`), and as it likes of anyone else.
fn over(youtube: bool, ipv4_only: bool) -> Option<&'static str> {
    (youtube && ipv4_only).then_some(IPV4_ONLY)
}

/// yt-dlp's way of asking over IPv4 only (see `health`).
const IPV4_ONLY: &str = "--force-ipv4";

/// What every question put to yt-dlp starts with: what noobify asks and nothing more.
/// No settings file or plugin of this PC's is read (either can have it run a program),
/// and only its readers of YouTube and SoundCloud are there at all, so an address of
/// anywhere else that ever got this far is "no suitable extractor", never fetched.
pub(crate) const YT_DLP_ONLY: [&str; 4] = ["--ignore-config", "--no-plugin-dirs", "--ies", r"youtube.*,youtu\.be,soundcloud.*"];

/// What a test's own run (see `limits::Tag::run`) is answered by, in place of YouTube:
/// the address and what was sent, to the answer. Every other test still gets none.
#[cfg(test)]
pub(crate) static ANSWERS: Mutex<Option<fn(&str, Option<&Value>) -> Option<Value>>> = Mutex::new(None);

/// Asks YouTube's own web service: `url` with `body` sent, or fetched when there is
/// none. The only way noobify asks YouTube anything over the web itself (covers from
/// its picture servers aside, which are not what it limits). A refusal closes the
/// gate: "Too Many Requests", or a player's "confirm you're not a bot" (which, for one
/// video alone, is that video's: see `note_refusal`). None when it couldn't be asked.
pub(crate) fn ask_youtube(pass: &crate::limits::Pass, url: &str, body: Option<&Value>, secs: u64) -> Option<Value> {
    if cfg!(test) {
        #[cfg(test)]
        {
            gate_tests::reached(pass.service());
            // A test's own run may be answered from its fixtures (see `ANSWERS`).
            if crate::limits::tag().run != 0 {
                if let Some(answer) = *ANSWERS.lock().unwrap() {
                    return answer(url, body);
                }
            }
        }
        return None;
    }
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false));
    let mut answer = match body {
        Some(body) => agent.post(url).send_json(body),
        None => agent.get(url).call(),
    }
    .ok()?;
    if answer.status().as_u16() == 429 {
        pass.refused(retry_after(&answer));
        return None;
    }
    use crate::limits::flight::{Outcome, came};
    came(if answer.status().is_success() { Outcome::Came } else { Outcome::Failed });
    // (A handle that is nobody's is answered so: that is an answer.)
    if answer.status().as_u16() == 404 && url.contains("/navigation/resolve_url") {
        return Some(serde_json::json!({ "error": { "code": 404 } }));
    }
    if !answer.status().is_success() {
        return None;
    }
    if url.contains("/feeds/") {
        return answer.body_mut().read_to_string().ok().map(Value::String);
    }
    let v: Value = answer.body_mut().read_json().ok()?;
    let why = v["playabilityStatus"]["reason"].as_str().unwrap_or_default();
    if why.contains("not a bot") {
        if url.starts_with(CHECKS_URL) {
            // YouTube Music's player refuses its checks for hours at a time while the
            // songs themselves still come: only the checks wait (see `player_check`).
            checks_refused();
        } else {
            saw_error(pass, body.and_then(|b| b["videoId"].as_str()).unwrap_or_default(), why);
        }
    }
    Some(v)
}

/// Where the checks of what a video is (music or not, a music video or a still) are
/// asked: YouTube Music's player, one video a question.
pub(crate) const CHECKS_URL: &str = "https://music.youtube.com/youtubei/v1/player";

/// How many checks an hour, everything together (Home's, a search's, a music video's).
/// Each is a question of the player about one video, which YouTube weighs as it does a
/// song being played: they were up to 200 an hour from Home alone, plus every search's
/// and music video's, beside the songs themselves, and none of them counted by `pace`.
const CHECKS_AN_HOUR: usize = 60;

/// How many of the hour's checks only the song playing may have (see `Spend`): what
/// its own upload is, which decides whether Now Playing shows its music video, and
/// what the candidates for its video are. What is suggested (Home's shelves, the
/// crates, a search's rows) checks the rest. Home built once from a fresh start wanted
/// more than the whole hour's, and every song played after it, a party's among them,
/// then went without its video.
pub(crate) const CHECKS_KEPT_FOR_SONGS: usize = 20;

/// How many checks one song playing may take an hour, retries included, from the
/// first forty or the last `CHECKS_KEPT_FOR_SONGS`: no one song drains either. Most
/// songs need one: what their own upload is. A song whose upload is the label's audio
/// (and every Spotify or catalogue song, by the upload its audio came from) needs that
/// one and its video's candidates, of which `video::find_picture` tries the likeliest
/// three: four. Past it the song asks nothing more that hour: its video is "not known
/// yet", looked for again once it may ask (never settled as none for it). So the
/// twenty kept serve five songs an hour at the very worst, and twenty needing one.
pub(crate) const CHECKS_A_SONG: usize = 4;

/// Whose share of the hour's checks a question about a video takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spend<'a> {
    /// For anything but the song playing (a shelf's or a search's rows, a song to
    /// come): never the last `CHECKS_KEPT_FOR_SONGS` of the hour's.
    Listed,
    /// For the song playing now (its uri): its own upload and its video's candidates,
    /// which may take the last ones, `CHECKS_A_SONG` an hour at most.
    Playing(&'a str),
}

/// Leave to ask YouTube Music's player what one video is, from `spend`'s share (see
/// `Spend`, and `player_check`). What each song playing took is kept with the hour's
/// checks (`limits::Hour::songs`), in the same file: a restart gives no song a fresh
/// `CHECKS_A_SONG`.
pub(crate) fn player_check_for(spend: Spend) -> Option<crate::limits::Pass> {
    let Spend::Playing(uri) = spend else { return player_check(CHECKS_KEPT_FOR_SONGS) };
    let pass = crate::limits::checking(|| crate::limits::YOUTUBE_MEDIA.gate()).ok()?;
    CHECKS.with(|checks, now| take_song_check(checks, now, uri)).then_some(pass)
}

/// Takes one check at `now` for the song playing `uri`, from any of the hour's, unless
/// it took its `CHECKS_A_SONG` already.
fn take_song_check(checks: &mut crate::limits::Hour, now: u64, uri: &str) -> bool {
    if checks.count_for(uri) >= CHECKS_A_SONG || checks_left_at(checks, now) == 0 {
        return false;
    }
    checks.add_for(uri, now);
    true
}

/// How many checks `spend` may still take now.
pub(crate) fn checks_left_for(spend: Spend) -> usize {
    match spend {
        Spend::Playing(_) if refused() => 0,
        Spend::Playing(uri) => CHECKS.with(|checks, now| checks_left_at(checks, now).min(CHECKS_A_SONG.saturating_sub(checks.count_for(uri)))),
        Spend::Listed => checks_left(CHECKS_KEPT_FOR_SONGS),
    }
}

/// The checks asked in the last 60 minutes (when each), and until when YouTube Music's
/// player is left alone after refusing them (unix seconds). Kept in the profile, so
/// closing and opening noobify gives no fresh hour's worth (see `limits::Hourly`).
static CHECKS: crate::limits::Hourly = crate::limits::Hourly::new("youtube-checks.json", CHECKS_AN_HOUR);

/// How many of the last hour's checks are left at `now`.
fn checks_left_at(checks: &crate::limits::Hour, now: u64) -> usize {
    if now < checks.hold { 0 } else { CHECKS_AN_HOUR.saturating_sub(checks.count()) }
}

/// Takes one check at `now`, unless no more than `kept` are left.
fn take_check(checks: &mut crate::limits::Hour, now: u64, kept: usize) -> bool {
    if checks_left_at(checks, now) <= kept {
        return false;
    }
    checks.add(now);
    true
}

/// How many checks may still be asked now, past the `kept` last of the hour's.
fn checks_left(kept: usize) -> usize {
    if refused() { 0 } else { CHECKS.with(|checks, now| checks_left_at(checks, now)).saturating_sub(kept) }
}

/// Leave to ask YouTube Music's player what one video is: through the gate, within
/// the hour's allowance, and not for an hour after it refused one ("confirm you're not
/// a bot"). That refusal is the player's alone: it doesn't close YouTube's gate, which
/// it did, and the probe, asking a player too, then kept it closed (the hold went to
/// 40 minutes while the songs themselves would have come as usual). Not when no more
/// than `kept` of the hour's are left (see `CHECKS_KEPT_FOR_SONGS`).
pub(crate) fn player_check(kept: usize) -> Option<crate::limits::Pass> {
    let pass = crate::limits::checking(|| crate::limits::YOUTUBE_MEDIA.gate()).ok()?;
    CHECKS.with(|checks, now| take_check(checks, now, kept)).then_some(pass)
}

/// Runs `f` with the hour's player checks all there, then puts back the hour as it was.
#[cfg(test)]
pub(crate) fn with_fresh_checks<R>(f: impl FnOnce() -> R) -> R {
    let kept = CHECKS.with(|checks, _| std::mem::take(checks));
    let got = f();
    CHECKS.with(|checks, _| *checks = kept);
    got
}

/// How many of the hour's checks are taken now (a test's view of the hour).
#[cfg(test)]
pub(crate) fn checks_used() -> usize {
    CHECKS.with(|checks, _| checks.count())
}

/// The hour's checks as an e2e test sees them (`status`, in `yt`): how many are taken,
/// and how many may still be asked for what is only listed, past the ones kept for the
/// songs played. Read only: nothing is taken, and nothing of the allowance is changed.
#[cfg(feature = "e2e")]
pub fn e2e_checks() -> (usize, usize) {
    (CHECKS.with(|checks, _| checks.count()), checks_left(CHECKS_KEPT_FOR_SONGS))
}

fn checks_refused() {
    CHECKS.with(|checks, now| {
        if checks.hold <= now {
            crate::trace(&format!("checks: YouTube Music's player refused one; none asked for an hour ({})", asks_said()));
        }
        checks.hold_until(now + 3600);
    });
}

/// How long an answer says to wait before asking again, in seconds, if it says.
pub(crate) fn retry_after<B>(answer: &ureq::http::Response<B>) -> Option<u64> {
    answer.headers().get("retry-after").and_then(|v| v.to_str().ok()?.trim().parse().ok())
}

/// The video the probe asks about: the first ever put on YouTube, there for good.
const PROBE_VIDEO: &str = "jNQXAC9IVRw";

/// Whether YouTube answers again: yt-dlp asked for one video's audio, as a song being
/// played asks, without fetching any of it. (It was a bare question of YouTube's web
/// player, which YouTube told to prove it wasn't a bot while yt-dlp, asking as it
/// does, played as usual: holds went on for good with nothing refusing the songs.)
/// Sent only by the limiter, once a hold is over, or by the listener's "Try now".
pub(crate) fn probe(pass: &crate::limits::Pass) -> crate::limits::Probe {
    if cfg!(test) || crate::net::sealed() {
        return crate::limits::Probe::NoAnswer;
    }
    health::probe(pass)
}

/// The probe's one question (over IPv4 only, if so told), and what a refusal said.
fn probe_once(pass: &crate::limits::Pass, ipv4: bool) -> (crate::limits::Probe, Option<crate::limits::Why>) {
    use crate::limits::Probe;
    use crate::limits::flight::{Outcome, came};
    asked("probe");
    let mut cmd = yt_dlp(pass);
    if ipv4 && !health::ipv4_only() {
        cmd.arg(IPV4_ONLY);
    }
    cmd.args(["--simulate", "--no-playlist", "--no-warnings", "-f", AUDIO_FORMAT, "--print", "%(id)s %(format_id)s", "--"]).arg(watch_url(PROBE_VIDEO));
    let Ok(out) = crate::procs::output_within(&mut cmd, Duration::from_secs(45)) else { return (Probe::NoAnswer, None) };
    let err = String::from_utf8_lossy(&out.stderr);
    let found = probed(out.status.success(), &String::from_utf8_lossy(&out.stdout), &err);
    let why = err.lines().rev().find(|l| l.contains("ERROR")).and_then(refusal_of).filter(|_| matches!(found, Probe::Refused(_)));
    came(why.map_or(if found == Probe::Back { Outcome::Came } else { Outcome::Failed }, Outcome::from));
    (found, why)
}

/// What yt-dlp said to the probe: the video's audio found (it answers), refused in
/// the ways that are the computer's ("Too Many Requests", the bot check), or anything
/// else (it timed out, the internet is gone, yt-dlp itself is broken): no answer, which
/// changes no wait.
fn probed(ok: bool, out: &str, err: &str) -> crate::limits::Probe {
    use crate::limits::Probe;
    let found = out.lines().filter_map(|l| l.trim().split_once(' ')).any(|(id, format)| id == PROBE_VIDEO && !format.is_empty() && format != "NA");
    if ok && found {
        return Probe::Back;
    }
    let error = err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or_default();
    if refusal_of(error).is_some() { Probe::Refused(None) } else { Probe::NoAnswer }
}

/// Whether SoundCloud answers again: one search for one track through its API.
pub(crate) fn sound_probe(_: &crate::limits::Pass) -> crate::limits::Probe {
    use crate::limits::Probe;
    if cfg!(test) {
        return Probe::NoAnswer;
    }
    let Some(key) = sound_key(false) else { return Probe::NoAnswer };
    let agent: ureq::Agent = crate::http::agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).http_status_as_error(false));
    match agent.get(&format!("https://api-v2.soundcloud.com/search/tracks?q=music&limit=1&client_id={key}")).header("User-Agent", BROWSER).call() {
        Ok(r) if r.status().as_u16() == 429 => Probe::Refused(retry_after(&r)),
        // (A key it has since changed is read again by the next search.)
        Ok(r) if r.status().is_success() || matches!(r.status().as_u16(), 401 | 403) => Probe::Back,
        _ => Probe::NoAnswer,
    }
}

/// YouTube answers again: the stand-ins found while it limited noobify are let go of
/// (not the one playing, which plays on to its end), so each song is YouTube's again
/// the next time it is played or fetched.
pub(crate) fn lifted() {
    crate::standin::lifted();
    STAND_IN_FOR.lock().unwrap().clear();
    // (What wanted a sign-in while it refused this computer is asked again as usual.)
    GATED.lock().unwrap().clear();
    takes::clear();
    tidy_stand_ins();
    crate::downloads::lifted();
}

/// Every request made of YouTube in the last hour, with what it was for. Said in the
/// trace (with the counts when a refusal starts), and the pace sets how readily songs
/// skipped through are fetched (see `pace`).
static ASKS: Mutex<std::collections::VecDeque<(std::time::Instant, &'static str)>> = Mutex::new(std::collections::VecDeque::new());

/// Notes one request of YouTube, by what it was: "page" (a video's own page) and
/// "audio" (its download) when a song is started, which is what `pace` goes by;
/// "search" (a search or a list, by yt-dlp or YouTube Music) and "api" (YouTube's web
/// service), which are lookups (`lookup_pace`); "video" (a music video, which the
/// downloads also wait on); and "captions", "kind", "music", "lengths" and "probe",
/// counted for the trace only.
pub fn asked(kind: &'static str) {
    // (With `--trace`, each by its kind, to count what a run asked.)
    crate::trace(&format!("youtube ask: {kind}"));
    #[cfg(test)]
    ASKED_HERE.with(|here| here.borrow_mut().push(kind));
    crate::limits::flight::asked(kind);
    let mut asks = ASKS.lock().unwrap();
    asks.push_back((std::time::Instant::now(), kind));
    while asks.front().is_some_and(|(at, _)| at.elapsed() > Duration::from_secs(3600)) {
        asks.pop_front();
    }
}

#[cfg(test)]
thread_local! {
    /// What this test's own thread counted as asked of YouTube (see `asked`), by kind.
    pub(crate) static ASKED_HERE: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// How many requests of these kinds in the last `window`.
pub fn asks_of(kinds: &[&str], window: Duration) -> usize {
    ASKS.lock().unwrap().iter().rev().take_while(|(at, _)| at.elapsed() <= window).filter(|(_, k)| kinds.contains(k)).count()
}

/// How many requests of any kind in the last `window`.
pub(crate) fn asks_in(window: Duration) -> usize {
    ASKS.lock().unwrap().iter().rev().take_while(|(at, _)| at.elapsed() <= window).count()
}

/// How fast noobify has been asking YouTube lately.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Pace {
    Calm,
    /// Songs skipped through fast: one not on this PC is asked for only once the
    /// listener has stayed on it a moment.
    Busy,
    /// Near YouTube's limit: that wait is longer, and nothing but the songs themselves
    /// is asked (no music videos, captions or songs fetched ahead).
    Hot,
}

/// The pace of the last ten minutes, against what YouTube lets a guest have: about 300
/// videos an hour (yt-dlp's finding), 50 in ten minutes. Busy from 30, hot from 45.
/// (Listening as usual comes to well under 20.)
/// Only songs being started count (a song's page and its audio): that is what YouTube
/// limits, and what skipping fast does. Searches, Home's checks of which videos are
/// music (up to 200 at once) and the like are counted for the trace but not here: they
/// made noobify "hot" with nothing played, and music videos and captions stopped.
pub fn pace() -> Pace {
    match asks_of(&["page", "audio"], Duration::from_secs(600)) {
        n if n >= 45 => Pace::Hot,
        n if n >= 30 => Pace::Busy,
        _ => Pace::Calm,
    }
}

/// The pace of what noobify looks up on YouTube (searches, and what plays after a
/// song) in the last ten minutes, everything together: radios, For You, the queue's
/// own picks, searches typed. Not what `pace` goes by (it does not stop music videos
/// or captions), but what radios budget their own lookups by (see `radio::allowance`),
/// so finding songs never adds to a pace that is already high.
/// Busy from 120, hot from 200. A radio opening asks 18 at most and a further batch 6,
/// For You about 12 a song: listening, searching and opening a radio now and then
/// comes to well under 60.
pub fn lookup_pace() -> Pace {
    lookup_pace_of(asks_of(&["api", "search"], Duration::from_secs(600)))
}

fn lookup_pace_of(n: usize) -> Pace {
    match n {
        n if n >= 200 => Pace::Hot,
        n if n >= 120 => Pace::Busy,
        _ => Pace::Calm,
    }
}

/// Whether what can wait (music videos, captions, songs fetched ahead) isn't asked of
/// YouTube now: it refuses this computer, or noobify is near its limit.
pub fn holding_extras() -> bool {
    refused() || pace() == Pace::Hot
}

/// The requests of YouTube in words: the last hour by kind, and the last ten minutes.
pub fn asks_said() -> String {
    let asks = ASKS.lock().unwrap();
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for (at, kind) in asks.iter() {
        if at.elapsed() <= Duration::from_secs(3600) {
            match kinds.iter_mut().find(|(k, _)| k == kind) {
                Some((_, n)) => *n += 1,
                None => kinds.push((kind, 1)),
            }
        }
    }
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    let total: usize = kinds.iter().map(|(_, n)| n).sum();
    let recent = asks.iter().rev().take_while(|(at, _)| at.elapsed() <= Duration::from_secs(600)).count();
    format!("youtube asks: {total} last hour ({}), {recent} last 10 min", kinds.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "))
}

/// How many minutes until YouTube is asked again (by the probe), while it refuses.
pub fn refused_minutes() -> u64 {
    crate::limits::YOUTUBE_MEDIA.minutes()
}

/// Notes what YouTube said when asked (through `pass`) about video `id`: a refusal of
/// the whole computer closes the gate. (Said by what was asked before it closed, it
/// changes nothing: see `limits`.)
pub(crate) fn saw_error(pass: &crate::limits::Pass, id: &str, error: &str) {
    if let Some(why) = refusal_of(error) {
        crate::limits::flight::came(why.into());
    }
    let computers = note_refusal(&mut GATED.lock().unwrap(), id, error, crate::now_secs());
    if let Some(why) = computers {
        crate::trace(&format!("audio: YouTube is refusing this computer ({})", asks_said()));
        // (Its closing now, not a refusal of what was asked before it closed.)
        let was = refused();
        pass.refused_for(None, why);
        if !was && refused() && why == crate::limits::Why::Bot {
            health::just_refused();
        }
    }
}

/// How many whole minutes until YouTube is asked again, while it refuses.
fn minutes_left() -> u64 {
    refused_minutes()
}

/// The videos YouTube lately wanted a signed-in viewer for, with when.
static GATED: Mutex<Vec<(String, u64)>> = Mutex::new(Vec::new());

/// Notes what a refusal from YouTube says, and whether it is the whole computer that
/// is refused (and how). "Confirm you're not a bot" for one video is often that video's
/// alone: YouTube asks it of some uploads while others still play. Only "Too Many
/// Requests", or a second video refused within ten minutes, is the computer; anything
/// else (gone, private, an age check, a format yt-dlp couldn't get) is the video's.
fn note_refusal(gated: &mut Vec<(String, u64)>, id: &str, error: &str, now: u64) -> Option<crate::limits::Why> {
    use crate::limits::Why;
    match refusal_of(error)? {
        Why::TooMany => Some(Why::TooMany),
        Why::Bot => {
            gated.retain(|(other, at)| other != id && now.saturating_sub(*at) < 600);
            let others = !gated.is_empty();
            gated.push((id.to_owned(), now));
            others.then_some(Why::Bot)
        }
    }
}

/// What in yt-dlp's error could be a refusal of this computer: "Too Many Requests", or
/// the bot check. (Whether a bot check is the computer's is for `note_refusal`.)
pub(crate) fn refusal_of(error: &str) -> Option<crate::limits::Why> {
    use crate::limits::Why;
    if error.contains("Too Many Requests") || error.contains("HTTP Error 429") {
        Some(Why::TooMany)
    } else if error.contains("not a bot") {
        Some(Why::Bot)
    } else {
        None
    }
}

/// Videos YouTube said are gone: taken down, private, or never there.
static GONE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether YouTube said this video is gone for this computer, this session: for its
/// sound and for its picture alike (see `video::gone`).
pub(crate) fn gone_now(id: &str) -> bool {
    GONE.lock().unwrap().iter().any(|g| g == id)
}

/// Notes that YouTube said the video `id` is gone for this computer (see
/// `gone_for_good`); whether that is news.
pub(crate) fn mark_gone(id: &str) -> bool {
    let mut gone = GONE.lock().unwrap();
    let news = !gone.iter().any(|g| g == id);
    if news {
        gone.push(id.to_owned());
    }
    news
}

/// Whether asking for this video again is no use: YouTube wanted a sign-in for it
/// lately (the last ten minutes, as `note_refusal` counts them), or said it is gone.
fn gated(source: &Source) -> bool {
    // (A song matched by search plays the upload the listener chose, when they did.)
    if let Source::Match(..) = source {
        return chosen(&key_of(source)).is_some_and(|id| gone_now(&id));
    }
    let Source::Video(id, named) = source else { return false };
    let now = crate::now_secs();
    // (Gone or not is said of the upload asked: the one swapped in, where the listener
    // swapped it, see `download`.)
    let asked = named.as_ref().and_then(|_| chosen(&key_of(source))).unwrap_or_else(|| id.clone());
    GATED.lock().unwrap().iter().any(|(g, at)| g == id && now.saturating_sub(*at) < 600) || gone_now(&asked)
}

/// Why a song from YouTube is taking long to start, for the player bar to say while
/// it waits (and, at the player's limit, as why it stopped waiting).
pub fn why_slow(source: &Source) -> String {
    // (A SoundCloud track waits on SoundCloud alone: YouTube has no say in it.)
    if from_sound(source) {
        "SoundCloud is slow to send this song".into()
    } else if refused() {
        format!("{}, so another copy of this song is looked for", crate::limits::words("YouTube", minutes_left()))
    } else if pace() != Pace::Calm {
        "noobify has asked YouTube for a lot lately, so it is going slower to keep from being limited".into()
    } else {
        "YouTube is slow to send this song".into()
    }
}

/// What's said of a song that can't play while YouTube is limiting noobify. (Kept clear
/// of the words `said` rewrites, so it's shown as written.)
fn limited_words() -> String {
    format!(concat!("{}. No other copy of this song was found; songs on ", crate::os::this_pc!(), " and their stand-ins still play"), crate::limits::words("YouTube", minutes_left()))
}

/// Whether this song is playing from another upload on SoundCloud standing in for
/// YouTube's (its `.id` says so), for the player bar to say. Asked every frame, so
/// the answer is kept a moment per song.
pub fn stood_in(track: &Track) -> bool {
    if track.uri.starts_with("soundcloud:") || crate::local::is_local(&track.uri) {
        return false;
    }
    static LAST: Mutex<Option<(String, bool, std::time::Instant)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((uri, was, at)) = last.as_ref()
        && *uri == track.uri
        && at.elapsed() < Duration::from_secs(2)
    {
        return *was;
    }
    let now = source_for(track, true).is_some_and(|s| std::fs::read_to_string(bank().join(key_of(&s)).with_extension("id")).is_ok_and(|id| id.starts_with("soundcloud:")));
    *last = Some((track.uri.clone(), now, std::time::Instant::now()));
    now
}

/// Whether the service this song's audio comes from limits noobify: nothing is asked.
fn held_off(source: &Source) -> bool {
    service_of(source).limited()
}

/// Whether yt-dlp's `error` about a video says it is gone for this computer whenever
/// asked: private, taken down, blocked in this country, behind an age check (noobify
/// never signs in) or for the channel's members. Not a refusal of the computer, nor
/// "unavailable, try again later" or a server's 5xx, which is YouTube being busy, nor
/// a connection cut. The one word on it: what is gone is never asked again this
/// session (see `mark_gone`).
pub(crate) fn gone_for_good(error: &str) -> bool {
    let s = error.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if refusal_of(error).is_some() || offline_error(error) {
        return false;
    }
    if has(&["try again later", "not a bot", "timed out", "temporarily", "service is unavailable", "service unavailable", "internal server error", "bad gateway", "gateway time", "http error 5", "status 5", "error 50"]) {
        return false;
    }
    has(&["private video", "video unavailable", "is unavailable", "has been removed", "removed by the uploader", "account associated with this video has been terminated", "no longer available", "in your country", "confirm your age", "age-restricted", "inappropriate for some users", "members-only", "join this channel"])
}

/// yt-dlp's error in words for the listener.
pub(crate) fn reason(said: &str) -> String {
    let s = said.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| s.contains(w));
    if offline_error(said) {
        concat!(crate::os::this_pc_cap!(), " is offline: the song comes once it is back on the internet").into()
    } else if has(&["requested format is not available", "drm protected"]) {
        "This one is for SoundCloud's subscribers only".into()
    // (The status itself: "429" alone is also in a video's or a track's id.)
    } else if has(&["too many requests", "http error 429"]) || (has(&["not a bot"]) && refused()) {
        limited_words()
    } else if has(&["not a bot"]) {
        "YouTube won't play this video without a sign-in".into()
    } else if has(&["confirm your age", "age-restricted", "inappropriate for some users"]) {
        "YouTube keeps this video behind an age check".into()
    } else if has(&["in your country", "geo"]) {
        "This video is blocked in your country".into()
    } else if has(&["private video"]) {
        "This video is private".into()
    } else if has(&["members-only", "join this channel"]) {
        "This video is for the channel's members only".into()
    } else if has(&["premieres in", "will begin in", "live event"]) {
        "This video has not started yet".into()
    } else if has(&["unavailable", "removed", "terminated", "no longer available"]) {
        "This video was taken down".into()
    } else {
        "Could not play this video".into()
    }
}

/// `reason`, for audio asked of SoundCloud (`sound`): said of SoundCloud and its
/// track, never of YouTube and a video.
fn reason_for(said: &str, sound: bool) -> String {
    let words = reason(said);
    if !sound {
        words
    } else if matches!(refusal_of(said), Some(crate::limits::Why::TooMany)) {
        // (SoundCloud's own limit, said of SoundCloud: YouTube refused nothing.)
        crate::limits::words("SoundCloud", crate::limits::SOUNDCLOUD.minutes())
    } else if said.to_lowercase().contains("downloaded file is empty") {
        SOUND_EMPTY.into()
    } else if words == "Could not play this video" {
        "Could not play this SoundCloud track".into()
    } else {
        words.replace("This video", "This SoundCloud track")
    }
}

fn bank() -> std::path::PathBuf {
    // (The tests' own, never the profile's: they bring songs in.)
    #[cfg(test)]
    let bank = crate::store::test_run().join("bank");
    // (Kept resolved, not read from the settings with every song: see `bank_place`.)
    #[cfg(not(test))]
    let bank = crate::bank_place::current();
    #[cfg(not(test))]
    crate::bank_place::rename_old_once(&bank);
    bank
}

/// Makes the bank's folder, unless it is on a drive that isn't connected (see
/// `bank_place::ready`): never made afresh somewhere else meanwhile.
fn make_bank() {
    if crate::bank_place::ready() {
        let _ = std::fs::create_dir_all(bank());
    }
}

pub(crate) fn bank_dir() -> std::path::PathBuf {
    bank()
}

/// Songs being fetched or played from the bank right now, which must stay.
pub(crate) fn busy() -> Vec<String> {
    let mut busy: Vec<String> = ACTIVE.lock().unwrap().iter().map(|(k, _)| k.clone()).collect();
    busy.extend(SWAPPING.lock().unwrap().iter().map(|(k, _)| k.clone()));
    // (And those playing, two at once as one song blends into the next.)
    for key in STREAMING.lock().unwrap().iter() {
        if !busy.contains(key) {
            busy.push(key.clone());
        }
    }
    busy
}

/// Runs `delete` (taking `key`'s files out of the bank) only if `key` is not being
/// fetched or played from the bank, holding both lists meanwhile so no fetch of it can
/// begin between the look and the deleting. Whether it ran and said it deleted.
pub(crate) fn unless_busy(key: &str, delete: impl FnOnce() -> bool) -> bool {
    let active = ACTIVE.lock().unwrap();
    let swapping = SWAPPING.lock().unwrap();
    // (Nor while it plays: two at once, as one song blends into the next.)
    let streaming = STREAMING.lock().unwrap();
    if active.iter().any(|(k, _)| k == key) || swapping.iter().any(|(k, _)| k == key) || streaming.iter().any(|k| k == key) {
        return false;
    }
    delete()
}

/// Marks `key` as being fetched (or not), as a download does, for the tests.
#[cfg(test)]
pub(crate) fn fetching_for_test(key: &str, on: bool) {
    let mut active = ACTIVE.lock().unwrap();
    active.retain(|(k, _)| k != key);
    if on {
        let cache = Cache { path: bank().join(key).with_extension("audio"), bytes: Default::default(), done: AtomicBool::new(false), why: Default::default(), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), ..Default::default() };
        active.push((key.to_owned(), Arc::new(cache)));
    }
}

/// A song taken out of the bank (see `bank::tidy`).
pub(crate) fn forget_banked(key: &str) {
    banked(|set| set.remove(key));
}

/// The bank moved (see `bank_place`): what it holds is read afresh from where it is now.
pub(crate) fn forget_all_banked() {
    crate::bank_place::look_again_for_old();
    *BANKED.lock().unwrap() = None;
    *TEMPS.lock().unwrap() = None;
}

/// Downloads in progress, by file name, so nothing is fetched twice at once.
/// Whether decoded audio is levelled to a common loudness.
/// Measures how loud a complete song in the bank is as a whole (EBU R128, the measure
/// streaming services level by) and its highest peak, and notes both beside it. Done
/// once per song; it takes a second or two.
fn measure(path: &std::path::Path) {
    static BUSY: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
    let note = path.with_extension("loud");
    if note.exists() || !path.with_extension("ok").exists() {
        return;
    }
    {
        let mut busy = BUSY.lock().unwrap();
        if busy.iter().any(|p| p == path) {
            return;
        }
        busy.push(path.to_owned());
    }
    let said = tool("ffmpeg").args(["-hide_banner", "-nostats", "-i"]).arg(path).args(["-vn", "-af", "ebur128=peak=true", "-f", "null", "-"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output();
    if let Ok(said) = said {
        let said = String::from_utf8_lossy(&said.stderr);
        // The summary comes last: "I: -9.5 LUFS" for the whole song, "Peak: 0.3 dBFS".
        let summary = said.rsplit("Summary:").next().unwrap_or_default();
        let number = |after: &str, unit: &str| summary.split(after).nth(1)?.split(unit).next()?.trim().parse::<f32>().ok();
        if let (Some(lufs), Some(peak)) = (number("I:", "LUFS"), number("Peak:", "dBFS")) {
            let _ = crate::config::save(&note, format!("{lufs} {peak}"));
        }
    }
    BUSY.lock().unwrap().retain(|p| p != path);
}

/// The loudness songs are levelled to at "Loud": -11 LUFS, Spotify's "Loud" setting.
/// At -14 (its "Normal") noobify at full volume was quieter than Spotify's desktop app.
const LOUDNESS: f32 = -11.0;

/// The loudness at "Normal", the default: -14 LUFS.
const NORMAL: f32 = -14.0;

/// What follows the levelling at "Loud": a limiter that holds peaks 1 dB under full
/// scale, so a song turned up never clips. It only touches the odd peak; `level=false`
/// keeps it from changing the volume itself. ("Normal" never turns a peak past -1 dB,
/// so it has none.)
const LIMITER: &str = "alimiter=limit=0.891:attack=5:release=50:level=false";

/// By how many dB to turn a song measured at `lufs` with its highest (true) peak at
/// `peak` dBFS up or down, at `level`. Normal levels to -14 LUFS, and up only so far
/// that the peak stays at -1 dBFS: nothing ever reaches a limiter, so no song's louds
/// and quiets are squeezed. Loud levels to -11, up so far that the limiter takes at
/// most 4 dB off its highest peak, so a quiet, open recording isn't squashed to be as
/// loud as a modern master. Off, or silence (measured at -60 and below): nothing.
fn level_gain(lufs: f32, peak: f32, level: crate::config::Level) -> Option<f32> {
    use crate::config::Level;
    if lufs <= -60.0 {
        return None;
    }
    match level {
        Level::Off => None,
        Level::Normal => Some((NORMAL - lufs).clamp(-15.0, 12.0).min(-1.0 - peak)),
        Level::Loud => Some((LOUDNESS - lufs).clamp(-15.0, 12.0).min(3.0 - peak)),
    }
}

/// `level_gain` for a song measured on disk (its `.loud` note).
fn gain(path: &std::path::Path, level: crate::config::Level) -> Option<f32> {
    let note = std::fs::read_to_string(path.with_extension("loud")).ok()?;
    let mut parts = note.split(' ').map(|p| p.parse::<f32>().ok());
    let (lufs, peak) = (parts.next()??, parts.next()??);
    level_gain(lufs, peak, level)
}

/// The normalization picked (`config::Level` as 0 Off, 1 Normal, 2 Loud).
static LEVEL: AtomicU8 = AtomicU8::new(1);

pub fn set_levelling(level: crate::config::Level) {
    use crate::config::Level;
    LEVEL.store(match level {
        Level::Off => 0,
        Level::Normal => 1,
        Level::Loud => 2,
    }, Ordering::Relaxed);
}

fn levelling() -> crate::config::Level {
    use crate::config::Level;
    match LEVEL.load(Ordering::Relaxed) {
        0 => Level::Off,
        2 => Level::Loud,
        _ => Level::Normal,
    }
}

/// Names of the songs fully in the bank, read from disk once and kept up to date.
static BANKED: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

fn banked<R>(f: impl FnOnce(&mut std::collections::HashSet<String>) -> R) -> R {
    let mut guard = BANKED.lock().unwrap();
    let set = guard.get_or_insert_with(|| {
        let files = std::fs::read_dir(bank()).into_iter().flatten().flatten();
        files.filter(|e| e.path().extension().is_some_and(|x| x == "ok")).filter_map(|e| Some(e.path().file_stem()?.to_str()?.to_owned())).collect()
    });
    f(set)
}

/// The songs whose audio here is SoundCloud's standing in while YouTube refused this
/// computer (a `.temp` beside it), by key, and whether it is kept until YouTube's own
/// copy has come to take its place (a downloaded song's: the `.temp` says "kept").
/// Kept in memory: asked of every list row.
static TEMPS: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);

/// What a kept stand-in's `.temp` says.
const KEPT: &str = "kept";

fn temps<R>(f: impl FnOnce(&mut std::collections::HashMap<String, bool>) -> R) -> R {
    let mut guard = TEMPS.lock().unwrap();
    let set = guard.get_or_insert_with(|| {
        let files = std::fs::read_dir(bank()).into_iter().flatten().flatten();
        files.filter(|e| e.path().extension().is_some_and(|x| x == "temp")).filter_map(|e| Some((e.path().file_stem()?.to_str()?.to_owned(), std::fs::read_to_string(e.path()).is_ok_and(|s| s.trim() == KEPT)))).collect()
    });
    f(set)
}

/// Whether the audio here for `key` is the song's own (not a stand-in).
fn own_audio(key: &str) -> bool {
    banked(|set| set.contains(key)) && !temps(|t| t.contains_key(key))
}

/// Whether there is audio here for `key` that plays: the song's own, or a stand-in.
fn here_now(key: &str) -> bool {
    banked(|set| set.contains(key))
}

/// Marks the stand-in here for `key` as kept until YouTube's copy takes its place: a
/// song wanted on this PC (see `downloads`), which a stand-in found for playing it is
/// too once it is.
pub(crate) fn keep_stand_in(key: &str) {
    if temps(|t| t.get(key).is_some_and(|kept| !*kept)) && crate::config::save(bank().join(format!("{key}.temp")), KEPT).is_ok() {
        temps(|t| t.insert(key.to_owned(), true));
    }
}

/// Whether the audio here for this song is a stand-in (SoundCloud's, while YouTube
/// limited noobify), by key.
pub(crate) fn is_stand_in(key: &str) -> bool {
    here_now(key) && temps(|t| t.contains_key(key))
}

fn clean(key: &str) -> String {
    key.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect()
}

/// The name an upload's files are under in the bank, by its id (`soundcloud:<id>` for
/// one of SoundCloud's). It says whose it is first, so that no id, whatever it says,
/// is ever a whole name by itself: Windows keeps some ("CON", "NUL", "COM1", with any
/// ending) for devices, and opening one is not opening a file. (Those from before
/// were the id alone: see `bank_place::rename_old`.)
pub(crate) fn upload_key(id: &str) -> String {
    match id.strip_prefix("soundcloud:") {
        Some(track) => format!("sc_{}", clean(track)),
        None => format!("yt_{}", clean(id)),
    }
}

/// Whether a file called `name` is called as the bank calls its songs (`upload_key`,
/// `matched_key`), whatever comes after the key: its ending, a copy's " (1)". Such a
/// file never goes to the phone as one of the listener's own (see `lan_index`), even
/// one that no list of what noobify fetched knows.
pub(crate) fn has_bank_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let whole = |rest: &str, is: fn(char) -> bool, lens: std::ops::RangeInclusive<usize>| {
        let key = rest.find(|c| !is(c)).unwrap_or(rest.len());
        lens.contains(&key) && !rest[key..].starts_with(|c: char| c.is_ascii_alphanumeric())
    };
    let digit = |c: char| c.is_ascii_digit();
    let Some((kind, rest)) = name.split_at_checked(3) else { return false };
    match kind {
        "yt_" => rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')).count() >= 11,
        "sc_" | "dz-" | "dg-" => !rest.starts_with('0') && whole(rest, digit, 1..=20),
        "sp-" => whole(rest, |c| c.is_ascii_alphanumeric(), 22..=22),
        "nm-" | "lo-" => whole(rest, |c| c.is_ascii_hexdigit(), 16..=16),
        _ => false,
    }
}

pub(crate) fn key_of(source: &Source) -> String {
    match source {
        Source::Video(id, _) => upload_key(id),
        Source::Match(_, _, key, _) => clean(key),
        Source::File(path) => format!("file-{}", clean(&path.to_string_lossy())),
    }
}

/// Where this track's audio would come from on YouTube. A Spotify song is matched by
/// artist and title when `match_spotify` is set, and is `None` otherwise.
pub fn source_for(track: &Track, match_spotify: bool) -> Option<Source> {
    #[cfg(feature = "e2e")]
    if let Some(path) = crate::e2e::song(&track.uri) {
        return Some(Source::File(path));
    }
    if crate::local::is_local(&track.uri) {
        // (Not found, the path it had: playing it then says it's missing.)
        // (Nor searched for here, which takes as long as the drive does: the player
        // looks for a moved file off its own thread, see `Engine::load`.)
        let path = crate::local::quick(&track.uri).or_else(|| crate::local::entry(&track.uri).map(|e| e.path.into()))?;
        return Some(Source::File(path));
    }
    // Everyone credited, not the first name alone: that one may be a group's sign
    // ("¥$") that no search and no upload's title can be checked against.
    let credited = track.credits.iter().take(3).map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ");
    let artist = if credited.is_empty() { &track.artists } else { &credited };
    if is_track(&track.uri) && !is_record(&track.uri) {
        let song = (!track.name.is_empty() && !artist.is_empty() && !is_sound(&track.uri)).then(|| (format!("{artist} - {}", track.name), track.duration_ms / 1000));
        return Some(Source::Video(track.uri.trim_start_matches("youtube:").to_owned(), song));
    }
    // (A song Spotify couldn't describe has nothing to search YouTube by. Its key in
    // the bank is still its uri's: see `bank_key`.)
    if track.unloaded() {
        return None;
    }
    let key = matched_key(&track.uri, match_spotify)?;
    let query = if artist.is_empty() && track.uri.starts_with("spotify:local:") { track.name.clone() } else { format!("{artist} - {}", track.name) };
    Some(Source::Match(query, track.duration_ms / 1000, key, Mark::of(track)))
}

/// The name a song's audio is filed under in the bank, from its uri alone: what
/// `key_of(source_for(..))` gives for that song, whatever else is known of it. The
/// bank's keeper goes by this to know which songs are liked, saved and played (it has
/// nothing but their uris), so it must never need the song's name: a liked song it
/// couldn't name was taken for a guess fetched ahead, and let go two days later.
/// `None` for a song never downloaded (a file on this PC).
pub(crate) fn bank_key(uri: &str) -> Option<String> {
    if crate::local::is_local(uri) {
        return None;
    }
    if is_track(uri) && !is_record(uri) {
        return Some(upload_key(uri.trim_start_matches("youtube:")));
    }
    matched_key(uri, true)
}

/// The bank's key for a song matched on YouTube by artist and title (a Spotify song,
/// a record, a local file in a Spotify playlist), from its uri: `None` for any other,
/// and for a Spotify song unless `match_spotify`.
fn matched_key(uri: &str, match_spotify: bool) -> Option<String> {
    // A local file in a Spotify playlist: never Spotify's to play, so always matched.
    if uri.starts_with("spotify:local:") {
        let hash = crate::hash::fnv1a64(uri.bytes());
        return Some(format!("lo-{hash:016x}"));
    }
    // A song imported by its name alone, not matched yet (see `resolve`): matched the
    // same way, by artist and title.
    if let Some(id) = crate::resolve::named_id(uri) {
        return Some(format!("nm-{id}"));
    }
    let found = is_record(uri);
    if !found && (!match_spotify || !uri.starts_with("spotify:track:")) {
        return None;
    }
    let from = if crate::discogs::is_found(uri) { "dg" } else if found { "dz" } else { "sp" };
    Some(clean(&format!("{from}-{}", uri.rsplit(':').next().unwrap_or_default())))
}

/// True when the track's audio is already saved, so it will start at once.
pub fn is_banked(track: &Track) -> bool {
    // A local song is on this PC already, wherever the bank is.
    if crate::local::is_local(&track.uri) {
        return !crate::local::missing(&track.uri);
    }
    // (So is an e2e run's song: it plays while YouTube refuses this PC, as the bank's do.)
    #[cfg(feature = "e2e")]
    if crate::e2e::song(&track.uri).is_some() {
        return true;
    }
    source_for(track, true).is_some_and(|s| here_now(&key_of(&s)))
}

/// True when the song's own audio is here: not missing, and not a stand-in waiting for
/// YouTube's copy. What a download still has to bring in.
pub fn is_own(track: &Track) -> bool {
    if crate::local::is_local(&track.uri) {
        return is_banked(track);
    }
    source_for(track, true).is_some_and(|s| own_audio(&key_of(&s)))
}

/// Whether the track's audio in the bank is SoundCloud's, standing in for YouTube's
/// (from what is in memory: cheap enough for every row of a list). Said until YouTube's
/// own copy has taken its place.
pub fn banked_stand_in(track: &Track) -> bool {
    source_for(track, true).is_some_and(|s| is_stand_in(&key_of(&s)))
}

/// The saved audio file for a track, once it is completely in the bank.
pub fn banked_file(track: &Track) -> Option<std::path::PathBuf> {
    let key = key_of(&source_for(track, true)?);
    banked(|set| set.contains(&key)).then(|| bank().join(format!("{key}.audio")))
}

/// Where a download is offered to be saved: the folder picked last time, or else a
/// Noobify folder in the user's Music.
pub fn exports() -> std::path::PathBuf {
    exports_of(&config::load())
}

/// `exports`, for the settings `cfg`.
pub fn exports_of(cfg: &config::Config) -> std::path::PathBuf {
    let picked = &cfg.download_dir;
    if !picked.is_empty() {
        return picked.into();
    }
    crate::config::home_dir().unwrap_or_default().join("Music").join("Noobify")
}

/// The file name a download is offered under: "Artist - Title", without an ending.
pub fn export_name(track: &Track) -> String {
    let (artist, title, _) = crate::lyrics::wanted(track);
    let name: String = format!("{artist} - {title}").chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '_' } else { c }).collect();
    name.trim().trim_end_matches('.').to_owned()
}

/// Saves a song as a file named `named` (or "Artist - Title"), and says where. `kind` is 0 for MP3,
/// 1 for WAV. The song bank holds the stream as YouTube sent it, so the WAV is made
/// straight from the source (the best audio YouTube has for the video, fetched first if
/// need be): it is decoded
/// once, at its own rate and 24 bits so nothing more is lost; only MP3 packs it again.
pub fn export(track: &Track, kind: u8, folder: &std::path::Path, named: Option<&str>) -> Result<std::path::PathBuf, String> {
    let cache = ensure(source_for(track, true).ok_or("There is no audio to save for this song")?);
    let begun = std::time::Instant::now();
    loop {
        // The download ends, whole or not; four minutes covers a long mix.
        // (Looked at first: a whole song's `ok` is written before its download is done.)
        let over = cache.done.load(Ordering::Relaxed) || begun.elapsed() > Duration::from_secs(240);
        if cache.path.with_extension("ok").exists() {
            break;
        }
        if over {
            return Err(format!("Could not fetch the audio of {}", track.name));
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let (artist, title, _) = crate::lyrics::wanted(track);
    let name = named.map(str::to_owned).unwrap_or_else(|| export_name(track));
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    // The original is Opus for nearly every video and AAC for the rest; each has its
    // own kind of file, so the first that takes it is the one.
    let ways: &[(&str, &[&str])] = match kind {
        0 => &[("mp3", &["-c:a", "libmp3lame", "-b:a", "320k"])],
        _ => &[("wav", &["-c:a", "pcm_s24le"])],
    };
    let mut said = String::new();
    for (ending, how) in ways {
        let to = folder.join(format!("{name}.{ending}"));
        // Written under a name no music folder takes, listed as the app's (see
        // `origin`), and only then given its own: never unlisted where it could be
        // taken for one of the listener's own files.
        let part = folder.join(format!("{name}.{ending}.noobify-part"));
        let mut cmd = tool("ffmpeg");
        cmd.args(["-loglevel", "error", "-y", "-i"]).arg(&cache.path).args(["-vn", "-map_metadata", "-1", "-metadata", &format!("title={title}"), "-metadata", &format!("artist={artist}")]);
        let done = cmd.args(*how).args(["-f", ending]).arg(&part).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).output().map_err(|_| "Saving a file needs ffmpeg".to_owned())?;
        if done.status.success() && part.exists() {
            // (Listed, then given its name; neither done, nothing is left behind.)
            let given = crate::origin::note_file(&part).and_then(|()| std::fs::rename(&part, &to));
            if let Err(e) = given {
                let _ = std::fs::remove_file(&part);
                return Err(format!("Could not save {}: {e}", track.name));
            }
            return Ok(to);
        }
        let _ = std::fs::remove_file(&part);
        said = String::from_utf8_lossy(&done.stderr).lines().last().unwrap_or_default().to_owned();
    }
    Err(format!("Could not save {}: {said}", track.name))
}

/// Starts fetching a song's audio into the bank, so it is on its way (or there) by the
/// time the user has said where to save it.
pub fn fetch_for_saving(track: &Track) {
    if refused() && !is_sound(&track.uri) {
        return;
    }
    if let Some(source) = source_for(track, true) {
        ensure(source);
    }
}

/// A song put in the bank whole from `wav`, as if it had come before, for the e2e
/// rate-limit stress test (songs that play while YouTube refuses this PC).
#[cfg(feature = "e2e")]
pub fn e2e_bank(track: &Track, wav: &std::path::Path) -> Result<(), String> {
    let source = source_for(track, true).ok_or_else(|| format!("no source for {}", track.uri))?;
    let key = key_of(&source);
    let base = bank().join(&key);
    std::fs::create_dir_all(bank()).map_err(|e| e.to_string())?;
    std::fs::copy(wav, base.with_extension("audio")).map_err(|e| e.to_string())?;
    crate::config::save(base.with_extension("ok"), b"").map_err(|e| e.to_string())?;
    banked(|set| set.insert(key));
    Ok(())
}

/// How many videos YouTube wanted a sign-in for are still held against them (see
/// `gated`), for the e2e rate-limit stress test.
#[cfg(feature = "e2e")]
pub fn gated_count() -> usize {
    let now = crate::now_secs();
    GATED.lock().unwrap().iter().filter(|(_, at)| now.saturating_sub(*at) < 600).count()
}

/// Whether a SoundCloud upload is kept as this search's match for the month (see
/// `searched`), for the e2e rate-limit stress test.
#[cfg(feature = "e2e")]
pub fn matched_soundcloud(query: &str, secs: u32) -> bool {
    [Mark::Explicit, Mark::Clean, Mark::Unknown].into_iter().any(|mark| kept_only::<Vec<String>>(&match_name(query, secs, mark)).is_some_and(|ids| ids.iter().any(|id| is_sound(id))))
}

/// How long this song is, read from its audio in the song bank (also while that is
/// still arriving, once its start is here). None while that cannot be told yet.
pub fn length_of(track: &Track) -> Option<u32> {
    let path = bank().join(format!("{}.audio", key_of(&source_for(track, true)?)));
    // SoundCloud's audio comes in pieces and only adds up to its length once it is all here.
    let there = is_sound(&track.uri) || std::fs::read_to_string(path.with_extension("id")).is_ok_and(|id| id.starts_with("soundcloud:"));
    if there && !path.with_extension("ok").exists() {
        return None;
    }
    file_length(&path)
}

/// How long the audio `source` plays is (ms): a file on this computer read where it
/// is, any other from its copy in the song bank (a SoundCloud one once all of it is
/// here). None where it can't be told. Reads the file: never on the player's own loop.
pub fn source_length(source: &Source) -> Option<u32> {
    if let Source::File(path) = source {
        return file_length(path);
    }
    let path = bank().join(format!("{}.audio", key_of(source)));
    let pieces = std::fs::read_to_string(path.with_extension("id")).is_ok_and(|id| id.starts_with("soundcloud:"));
    if pieces && !path.with_extension("ok").exists() {
        return None;
    }
    file_length(&path)
}

/// How long the audio in a file is (ms), as ffmpeg reads it; None where it can't say.
fn file_length(path: &std::path::Path) -> Option<u32> {
    // Asked for no output, ffmpeg describes the file and stops.
    let said = tool("ffmpeg").args(["-hide_banner", "-i"]).arg(path).stdout(Stdio::null()).stderr(Stdio::piped()).output().ok()?.stderr;
    let said = String::from_utf8_lossy(&said);
    let at = said.split("Duration: ").nth(1)?.split(',').next()?.trim();
    let mut parts = at.split(':').map(|p| p.parse::<f64>().ok());
    let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
    let ms = ((h * 3600.0 + m * 60.0 + s) * 1000.0) as u32;
    (ms > 0).then_some(ms)
}

/// `secs` seconds of a saved file from `from` seconds in, as mono samples at `rate`.
pub fn decode_mono(path: &std::path::Path, from: u32, secs: u32, rate: usize) -> Vec<f32> {
    let mut cmd = tool("ffmpeg");
    cmd.args(["-loglevel", "error", "-ss", &from.to_string(), "-t", &secs.to_string(), "-i"]).arg(path);
    cmd.args(["-vn", "-ac", "1", "-ar", &rate.to_string(), "-f", "f32le", "pipe:1"]);
    let bytes = cmd.stderr(Stdio::null()).output().map(|o| o.stdout).unwrap_or_default();
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

/// What picking a song's version goes by: its search words, length, key in the bank,
/// and, for an upload, the upload's own id. A matched song (Spotify's, the catalogue's)
/// and an upload whose song is known both have other versions: another upload of the
/// same song can be picked when this one is the wrong one or won't play.
fn pickable(track: &Track) -> Option<(String, u32, String, Option<String>)> {
    match source_for(track, true)? {
        Source::Match(query, secs, key, _) => Some((query, secs, clean(&key), None)),
        Source::Video(id, Some((query, secs))) if !id.starts_with("soundcloud:") => Some((query, secs, upload_key(&id), Some(id))),
        _ => None,
    }
}

/// Whether this song has other versions to pick from (see `versions`).
pub fn can_pick(track: &Track) -> bool {
    pickable(track).is_some()
}

/// The upload a song is heard from now: the one chosen by hand (see `use_version`),
/// else the one its match settled on, else the upload itself. `None` for a song with
/// no other versions, or one not fetched yet.
pub fn heard_upload(track: &Track) -> Option<String> {
    let (_, _, key, own) = pickable(track)?;
    let base = bank().join(&key);
    let last = |ext: &str| std::fs::read_to_string(base.with_extension(ext)).ok().and_then(|s| s.lines().last().map(|l| l.trim().to_owned())).filter(|l| !l.is_empty());
    last("pick").or_else(|| last("id")).or(own)
}

/// Every upload a song has been heard from: chosen by hand, matched, and its own.
pub fn tried(track: &Track) -> Vec<String> {
    let Some((_, _, key, own)) = pickable(track) else { return Vec::new() };
    let base = bank().join(&key);
    let mut tried: Vec<String> = ["pick", "id"].iter().flat_map(|ext| std::fs::read_to_string(base.with_extension(ext)).unwrap_or_default().lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect::<Vec<_>>()).collect();
    tried.extend(own);
    tried
}

/// What `chosen` has read, by key in the bank.
static CHOSEN: Mutex<Vec<(String, Option<String>)>> = Mutex::new(Vec::new());

/// The upload chosen by hand for the song filed under `key` in the bank, if one was
/// (see `use_version`): a YouTube video's id, or a SoundCloud track's uri. Read once,
/// then kept, as the gates ask it for every download.
fn chosen(key: &str) -> Option<String> {
    let mut known = CHOSEN.lock().unwrap();
    if let Some((_, id)) = known.iter().find(|(k, _)| k == key) {
        return id.clone();
    }
    let id = std::fs::read_to_string(bank().join(key).with_extension("pick")).ok().and_then(|s| s.lines().last().map(|l| l.trim().to_owned())).filter(|id| !id.is_empty());
    known.push((key.to_owned(), id.clone()));
    let over = known.len().saturating_sub(2000);
    known.drain(..over);
    id
}

/// Whether the song's audio is a SoundCloud upload chosen by hand: SoundCloud's to
/// give, so it needs nothing of YouTube (nor a stand-in while YouTube limits noobify).
pub fn chose_sound(track: &Track) -> bool {
    pickable(track).is_some_and(|(_, _, key, _)| chosen(&key).is_some_and(|id| is_sound(&id)))
}

/// Makes `want` the upload a Spotify song plays from, or with `None` the next one
/// not tried yet. The choice sticks.
///
/// Audio of the song here stays, and plays, until the chosen version is whole beside
/// it (see `swap_in`); then that takes its place, at once or, while the song plays,
/// as it starts again. A download that fails (YouTube limiting noobify, no internet,
/// an upload gone) leaves the song as it was: the choice is kept, and the chosen one
/// is fetched again the next time the song is wanted (see `rematch`).
///
/// `pick` is this choice's turn (see `pick_version`). Once another version of the song is
/// chosen after it, it changes nothing more and has no news: `Ok`, the later one's to tell.
pub fn use_version(track: &Track, want: Option<String>, pick: Option<Pick>) -> Result<(), String> {
    let (Some((query, secs, key, own)), Some(pick)) = (pickable(track), pick) else {
        return Err("This song has no other versions to pick from".into());
    };
    let Some(files) = pick.files() else { return Ok(()) };
    // A download of the old version still under way (fetched ahead, or the one that
    // wouldn't start) is stopped: the listener has said it's the wrong one.
    if let Some(cache) = ACTIVE.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, c)| c.clone()) {
        cache.cancel.store(true, Ordering::Relaxed);
        if let Some(child) = cache.proc.lock().unwrap().as_mut() {
            crate::procs::kill(child);
        }
    }
    clear_out(&key);
    // So is a copy of another version coming in beside it (a new match, see `rematch`).
    if !stop_swap(&key) {
        return if pick.is_last() { Err("The old version is still being let go of. Try again in a moment.".into()) } else { Ok(()) };
    }
    // (A search may take seconds: a later choice doesn't wait for it.)
    drop(files);
    let base = bank().join(&key);
    let lines = |ext: &str| -> Vec<String> {
        std::fs::read_to_string(base.with_extension(ext)).unwrap_or_default().lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
    };
    // Everything already tried: earlier choices, and what the automatic match picked.
    let mut tried = lines("pick");
    tried.extend(lines("id"));
    tried.extend(own);
    // The fitting videos in order, then whatever else the search has.
    // Only searched for when stepping to the next one: a version chosen by hand is known.
    let mut ids = Vec::new();
    if want.is_none() {
        let found = dump("search", &[], &format!("ytsearch8:{query}"))?;
        ids = ranked(&query, secs, Mark::of(track), &key, true);
        for id in entries(&found).filter_map(track_id) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let next = match want.or_else(|| ids.iter().find(|id| !tried.contains(id)).cloned()) {
        Some(id) => id,
        None => {
            // Been through them all: start again from the top result.
            tried.clear();
            ids.first().cloned().ok_or("No other versions were found")?
        }
    };
    #[cfg(test)]
    held_before_picking(&next);
    let Some(files) = pick.files() else { return Ok(()) };
    // The choice is the last line; one chosen before moves there.
    tried.retain(|id| *id != next);
    tried.push(next);
    make_bank();
    crate::config::save(base.with_extension("pick"), tried.join("\n")).map_err(|e| e.to_string())?;
    CHOSEN.lock().unwrap().retain(|(k, _)| *k != key);
    // One that couldn't be downloaded may well come from this one: tried now.
    crate::downloads::try_again(&key);
    // A copy of another version that came whole beside it is not the one chosen.
    for ext in ["swap", "swapid", "swapok"] {
        let _ = std::fs::remove_file(base.with_extension(ext));
    }
    if !base.with_extension("ok").exists() {
        // Nothing whole here to keep (none yet, or a download cut short): the chosen
        // one comes as any song not here does, the next time it is wanted.
        for ext in ["loud", "id", "stale", "audio"] {
            let _ = std::fs::remove_file(base.with_extension(ext));
        }
        banked(|set| set.remove(&key));
        return Ok(());
    }
    // What is here plays on, and stays, until the chosen one is whole beside it.
    let source = source_for(track, true).ok_or("This song has no other versions to pick from")?;
    crate::config::save(base.with_extension("stale"), b"").map_err(|e| e.to_string())?;
    drop(files);
    // (The listener waits for it: a song getting ready to be heard, not one for the bank.)
    address::claim(&key);
    let waited = crate::jobs::song_waited();
    let came = swap_in_as(source, Some(&pick));
    drop(waited);
    let Some(_files) = pick.files() else { return Ok(()) };
    match came {
        Brought::Got => {
            // (In its place already, unless the song is playing: then as it starts again.)
            if !base.with_extension("swapok").exists() {
                let _ = std::fs::remove_file(base.with_extension("stale"));
            }
            Ok(())
        }
        Brought::Failed(why) => Err(format!("The version you chose couldn't be downloaded ({why}). The one you had plays on; noobify tries again by itself later.")),
        _ if refused() => Err(format!("{}. The version you chose comes once it answers; the one you had plays on meanwhile.", crate::limits::words("YouTube", minutes_left()))),
        _ => Err("The version you chose couldn't be downloaded just now. The one you had plays on; noobify tries again by itself later.".into()),
    }
}

/// The versions chosen by hand for one song (by its key in the bank): how many so far,
/// and what is held while one of them changes the song's files.
#[derive(Default)]
struct Picks {
    last: std::sync::atomic::AtomicU64,
    files: Mutex<()>,
}

static PICKS: Mutex<std::collections::BTreeMap<String, Arc<Picks>>> = Mutex::new(std::collections::BTreeMap::new());

/// One version chosen by hand, in its turn among those of its song (see `use_version`).
pub struct Pick {
    of: Arc<Picks>,
    turn: u64,
}

/// The turn of a version chosen now for `track`: taken as it is chosen, in the order the
/// listener chose, not as the work for it gets to begin. None for a song with no others.
pub fn pick_version(track: &Track) -> Option<Pick> {
    let (_, _, key, _) = pickable(track)?;
    let of = PICKS.lock().unwrap().entry(key).or_default().clone();
    let turn = of.last.fetch_add(1, Ordering::SeqCst) + 1;
    Some(Pick { of, turn })
}

impl Pick {
    /// Whether no version of the song was chosen after this one.
    fn is_last(&self) -> bool {
        self.of.last.load(Ordering::SeqCst) == self.turn
    }

    /// The song's files, held for this choice to change; none if a later one was made.
    fn files(&self) -> Option<std::sync::MutexGuard<'_, ()>> {
        let held = crate::lock(&self.of.files);
        self.is_last().then_some(held)
    }
}

/// `use_version`, chosen and brought in at once.
#[cfg(test)]
fn pick_now(track: &Track, want: Option<String>) -> Result<(), String> {
    use_version(track, want, pick_version(track))
}

/// In tests, the version named here stops just before it is written down as the choice:
/// it says so, and goes on once told.
#[cfg(test)]
type Held = (String, std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>);
#[cfg(test)]
static HOLD_PICK: Mutex<Option<Held>> = Mutex::new(None);

#[cfg(test)]
fn held_before_picking(id: &str) {
    let held = HOLD_PICK.lock().unwrap().take_if(|(of, ..)| of == id);
    if let Some((_, here, go)) = held {
        let _ = here.send(());
        let _ = go.recv_timeout(Duration::from_secs(20));
    }
}

/// How long another version waits for the old one's download, stopped, to clear out.
const MAKING_WAY: Duration = Duration::from_millis(600);

/// Waits for a download let go of to be over, `MAKING_WAY` at most: ended, one sending
/// the song is gone within moments; one in the middle of a search (which can't be cut
/// short, and may take many seconds) is taken off the list as `running` does, writes
/// nothing more, and leaves the song's file alone.
fn clear_out(key: &str) {
    let began = std::time::Instant::now();
    while began.elapsed() < MAKING_WAY {
        if !ACTIVE.lock().unwrap().iter().any(|(k, _)| k == key) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    crate::trace("audio: the old version's download hasn't cleared out yet; the new one doesn't wait for it");
    ACTIVE.lock().unwrap().retain(|(k, c)| k != key || !c.cancel.load(Ordering::Relaxed));
}

/// Whether a whole copy of another version of this song waits beside the audio being
/// played, to take its place as the song starts again (see `use_version`).
pub fn swap_waits(track: &Track) -> bool {
    pickable(track).is_some_and(|(_, _, key, _)| bank().join(key).with_extension("swapok").exists())
}

/// Whether the song's audio here is whole (it plays on while another version is
/// chosen and comes in: see `use_version`).
pub fn whole_here(track: &Track) -> bool {
    pickable(track).is_some_and(|(_, _, key, _)| bank().join(key).with_extension("ok").exists())
}

/// Words in a video's title that say it is not the record itself, each with how much
/// that counts against it. None counts when the song's own title has the word too, or
/// as often as the title and the artist's name in it have it ("Clean Bandit - Rather
/// Be" is the record; "Clean Bandit - Rather Be (Clean)" isn't). A channel's name is
/// not looked at for these: "Live Nation" and "Dance Music" put up records too.
const NOT_THE_RECORD: [(&str, f32); 34] = [
    ("reaction", 0.4), ("tutorial", 0.4), ("lesson", 0.4), ("full album", 0.4), ("remix", 0.25), ("rework", 0.25), ("mashup", 0.25),
    ("sped up", 0.2), ("speed up", 0.2), ("slowed", 0.2), ("reverb", 0.2), ("8d", 0.2), ("extended", 0.2), ("bass boosted", 0.2), ("acapella", 0.2),
    ("live", 0.15), ("concert", 0.15), ("session", 0.15), ("unplugged", 0.15), ("festival", 0.15), ("acoustic", 0.15), ("demo", 0.15),
    ("choreography", 0.3), ("dance", 0.15), ("loop", 0.3), ("1 hour", 0.3),
    // The record cleaned up for radio: the one as it was made comes first.
    ("clean", 0.35), ("radio edit", 0.35), ("edited", 0.35), ("censored", 0.35),
    ("bleeped", 0.35), ("tv edit", 0.35), ("radio version", 0.35), ("family friendly", 0.35),
];

/// Words that say a song is played again by others (on a piano, by a quartet, as
/// karaoke), in a video's title as `NOT_THE_RECORD`, or in its channel's name
/// ("Karaoke Studio Sessions", "8-Bit Misfits") unless the song's artist has the word
/// too ("Vitamin String Quartet").
const COVER_ACTS: [(&str, f32); 20] = [
    ("karaoke", 0.4), ("tribute", 0.4), ("originally performed", 0.4), ("lullaby", 0.4), ("lullabies", 0.4), ("8-bit", 0.4), ("music box", 0.4), ("sing king", 0.4),
    ("cover", 0.25), ("covers", 0.25), ("piano", 0.25), ("lofi", 0.25), ("lo-fi", 0.25), ("quartet", 0.25), ("orchestra", 0.25), ("strings", 0.25), ("guitar", 0.25), ("violin", 0.25),
    ("instrumental", 0.2), ("nightcore", 0.2),
];

/// How many times `word` (one or more words) is said in `text`, as whole words; a
/// hyphen reads as a space ("8-Bit", "Lo-Fi", "Live-Version").
fn times_said(text: &str, word: &str) -> usize {
    let want: Vec<String> = word.to_lowercase().replace('-', " ").split_whitespace().map(str::to_owned).collect();
    let text = text.to_lowercase().replace('-', " ");
    text.split(|c: char| !c.is_alphanumeric() && c != ' ')
        .map(|part| {
            let got: Vec<&str> = part.split_whitespace().collect();
            if want.is_empty() || got.len() < want.len() { 0 } else { got.windows(want.len()).filter(|w| w.iter().zip(&want).all(|(a, b)| a == b)).count() }
        })
        .sum()
}

/// Candidate artist names derived from a channel name by stripping trailing
/// channel-type suffixes one at a time, preserving the original name so an artist
/// whose own name ends in "Music" ("Nova Kade Music" on "Nova Kade Music Official")
/// matches after stripping " Official" without over-stripping " Music Official".
fn channel_artist_names(by: &str) -> Vec<&str> {
    const SUFFIXES: [&str; 6] = [" - topic", " official artist channel", " official channel", " official", " music official", "vevo"];
    let mut names = vec![by.trim()];
    let mut i = 0;
    while i < names.len() {
        let cur = names[i];
        for suf in SUFFIXES {
            if cur.len() > suf.len() && cur.is_char_boundary(cur.len() - suf.len()) && cur[cur.len() - suf.len()..].eq_ignore_ascii_case(suf) {
                let next = cur[..cur.len() - suf.len()].trim_end();
                if !next.is_empty() && !names.contains(&next) {
                    names.push(next);
                }
            }
        }
        i += 1;
    }
    names
}

/// Whether a dash's tail in a catalogue title only names an edition (a remaster, a
/// mono/stereo mix, an album/single/original version), never another recording (live,
/// acoustic, remix, a named mix or edit, instrumental, demo, sped up, a re-recording).
/// Decided by a closed list so real titles with a dash stay whole.
fn is_edition_tail(tail: &str) -> bool {
    const CORE: [&str; 4] = ["remaster", "remastered", "mono", "stereo"];
    const ALLOWED: [&str; 14] = [
        "remaster", "remastered", "mono", "stereo", "mix", "version", "edition", "master",
        "digital", "digitally", "original", "audio", "album", "single",
    ];
    let low = tail.to_lowercase();
    let tokens: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return false;
    }
    if matches!(tokens.as_slice(), ["album" | "single" | "original", "version"] | ["original", "master"]) {
        return true;
    }
    let is_year = |t: &str| t.len() == 4 && t.bytes().all(|b| b.is_ascii_digit()) && matches!(t.parse::<u16>(), Ok(1900..=2099));
    tokens.iter().any(|t| CORE.contains(t)) && tokens.iter().all(|t| ALLOWED.contains(t) || is_year(t))
}

/// Words that mark a remaining dash tail or bracket as another recording (live,
/// acoustic, remix, etc.): an edition suffix after one of these is never stripped.
fn has_take_qualifier(text: &str) -> bool {
    const TAKES: [&str; 22] = [
        "live", "acoustic", "unplugged", "remix", "rework", "mashup", "demo", "instrumental",
        "sped up", "speed up", "slowed", "reverb", "nightcore", "extended", "acapella",
        "cover", "karaoke", "radio edit", "clean", "edited", "censored", "concert",
    ];
    let has = |part: &str| TAKES.iter().any(|w| times_said(part, w) > 0);
    if let Some((_, tail)) = [" - ", " – ", " — "].iter().filter_map(|s| text.rfind(s).map(|at| (at, &text[at + s.len()..]))).max_by_key(|(at, _)| *at)
        && has(tail)
    {
        return true;
    }
    bracket_groups(text).into_iter().any(has)
}

/// Splits a catalogue title into `(base, stripped_edition)`. Only trailing spaced-dash
/// segments matching `is_edition_tail` are stripped, and never when a live, acoustic,
/// remix, or other take qualifier remains in `base`.
fn split_edition(title: &str) -> (&str, Option<&str>) {
    let trimmed = title.trim();
    let mut cur = trimmed;
    let mut cut_at: Option<usize> = None;
    while let Some((at, sep)) = [" - ", " – ", " — "].iter().filter_map(|s| cur.rfind(s).map(|at| (at, *s))).max_by_key(|(at, _)| *at) {
        let head = cur[..at].trim();
        let tail = cur[at + sep.len()..].trim();
        if head.is_empty() || !is_edition_tail(tail) {
            break;
        }
        cur = head;
        cut_at = Some(at + sep.len());
    }
    match cut_at {
        Some(start) if !has_take_qualifier(cur) => (cur, Some(trimmed[start..].trim())),
        _ => (trimmed, None),
    }
}

/// Whether `name` (raw, including brackets) mentions every token of the wanted edition
/// tail `edition` ("remaster" and "remastered" treated alike).
fn edition_matches(edition: &str, name: &str) -> bool {
    let toks = |s: &str| {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|t| !t.is_empty())
            .map(|t| if t == "remastered" { "remaster".to_owned() } else { t.to_owned() })
            .collect::<Vec<_>>()
    };
    let want = toks(edition);
    let got = toks(name);
    !want.is_empty() && want.iter().all(|w| got.contains(w))
}

/// The inner text of each outermost bracketed group in `s`.
fn bracket_groups(s: &str) -> Vec<&str> {
    let mut groups = Vec::new();
    let (mut open, mut depth) = (0usize, 0u32);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' | '【' | '（' | '［' | '〔' | '〖' => {
                if depth == 0 {
                    open = i + c.len_utf8();
                }
                depth += 1;
            }
            ')' | ']' | '}' | '】' | '）' | '］' | '〕' | '〗' if depth > 0 => {
                depth -= 1;
                if depth == 0 && open <= i {
                    groups.push(&s[open..i]);
                }
            }
            _ => {}
        }
    }
    groups
}

/// Like `lyrics::norm` without cutting at `" with "` or `" x "`, so real titles
/// ("Stay With Me", "Dancing With Myself") never collapse to a shorter song ("Stay",
/// "Dancing") in exact-title and bare-title checks.
fn title_norm(s: &str) -> String {
    let mut s = crate::fold::fold(&crate::lyrics::unbracketed(s));
    for cut in [" feat", " ft.", " ft ", " featuring"] {
        if let Some(i) = s.find(cut) {
            s.truncate(i);
        }
    }
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

fn fold_alnum(s: &str) -> String {
    crate::fold::fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn is_latin_letter(c: char) -> bool {
    c.is_alphabetic() && (c.is_ascii_alphabetic() || ('\u{00C0}'..='\u{024F}').contains(&c) || ('\u{1E00}'..='\u{1EFF}').contains(&c))
}

fn has_non_latin(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic() && !is_latin_letter(c))
}

fn is_latin_only(s: &str) -> bool {
    s.chars().any(is_latin_letter) && !has_non_latin(s)
}

/// Whether `by` is an unspaced legacy `<artist>Music` / `<artist>VEVO` channel handle
/// (used only to recognize clean Web twins for `Mark::Clean`, never to grant own-channel
/// score to fan handles like `TaylorSwiftMusic`).
fn is_legacy_music_handle(by: &str, artist: &str) -> bool {
    let s = by.trim();
    let key = crate::search::name_key;
    for suf in ["music", "vevo"] {
        if s.len() > suf.len()
            && s.is_char_boundary(s.len() - suf.len())
            && s[s.len() - suf.len()..].eq_ignore_ascii_case(suf)
            && !s[..s.len() - suf.len()].ends_with(char::is_whitespace)
        {
            let head = &s[..s.len() - suf.len()];
            let hk = key(head);
            if artist.split(',').any(|a| {
                let a = a.trim();
                !a.is_empty() && (a.eq_ignore_ascii_case(head) || (key(a).chars().count() > 1 && key(a) == hk))
            }) {
                return true;
            }
        }
    }
    false
}

/// Whether `side` credits the song's artist (exact artist credit, or a collaboration
/// credit like `"Prince & The Revolution"` / `"The Velvet Underground, Nico"` where
/// one collaborator matches the song's artist).
fn is_artist_or_collab(side: &str, artist: &str, want_artists: &[String], plain_artists: &[String]) -> bool {
    if is_artist_credit(side, artist, want_artists, plain_artists) {
        return true;
    }
    let norm = crate::lyrics::norm;
    let key = crate::search::name_key;
    for part in side.split([',', '&', '+']).map(str::trim).filter(|p| !p.is_empty()) {
        let (np, kp) = (norm(part), key(part));
        if (!np.is_empty() && (np == norm(artist) || want_artists.contains(&np)))
            || (!kp.is_empty() && (kp == key(artist) || plain_artists.contains(&kp)))
        {
            return true;
        }
    }
    false
}

/// Strips trailing video/format tags ("Official Music Video", "Official Video",
/// "Official Audio", "Official MV", "Lyric Video", "Music Video", "Visualizer",
/// "MV", "HD", "HQ", "4K") and edition tails from an unbracketed title fragment.
fn strip_format_tail(s: &str) -> &str {
    const TAGS: [&str; 15] = [
        "official music video", "official lyric video", "official video", "official audio",
        "official visualizer", "official visualiser", "visualiser",
        "official mv", "music video", "lyric video", "visualizer", "mv", "4k", "hd", "hq",
    ];
    let mut cur = s.trim();
    loop {
        let ed = split_edition(cur).0.trim();
        if ed.len() < cur.len() {
            cur = ed;
            continue;
        }
        let low = cur.to_ascii_lowercase();
        let mut stripped = false;
        for tag in TAGS {
            if low.ends_with(tag) && cur.len() > tag.len() && cur.is_char_boundary(cur.len() - tag.len()) {
                let before = &cur[..cur.len() - tag.len()];
                if before.chars().last().is_some_and(|c| !c.is_alphanumeric()) {
                    cur = before
                        .trim_end_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '"' | '」' | '』' | '’' | '”'))
                        .trim();
                    stripped = true;
                    break;
                }
            }
        }
        if !stripped {
            break;
        }
    }
    cur
}

#[cfg(test)]
#[test]
fn a_format_tail_goes_whatever_letters_come_before_it() {
    assert_eq!(strip_format_tail("İSTANBUL Official Video"), "İSTANBUL");
    assert_eq!(strip_format_tail("Kış İİİ (HD"), "Kış İİİ");
    for whole in ["İİİ", "İhd", "ẞİ4k", "日本mv"] {
        assert_eq!(strip_format_tail(whole), whole);
    }
}

/// Strips a leading artist-name prefix (e.g. `"Nova Kade 'Glass' Official Video"` ->
/// `"'Glass' Official Video"`, `"Nova Kade「Glass」Official MV"` -> `"「Glass」Official MV"`)
/// when followed by whitespace, quotes, or punctuation.
fn strip_leading_artist<'a>(s: &'a str, artist: &str) -> Option<&'a str> {
    let trimmed = s.trim_start();
    for a in std::iter::once(artist.trim()).chain(artist.split([',', '&']).map(str::trim)) {
        if a.is_empty() {
            continue;
        }
        let fa = crate::fold::fold(a);
        if fa.is_empty() {
            continue;
        }
        let mut end = None;
        let mut acc = String::new();
        for (idx, ch) in trimmed.char_indices() {
            acc.push_str(&crate::fold::fold(&ch.to_string()));
            if acc == fa {
                end = Some(idx + ch.len_utf8());
                break;
            }
            if acc.len() > fa.len() {
                break;
            }
        }
        if let Some(pos) = end {
            let rest = &trimmed[pos..];
            if rest.chars().next().is_some_and(|c| !c.is_alphanumeric()) {
                return Some(rest.trim_start());
            }
        }
    }
    None
}

/// Whether `name` is an official/video/collab formatting of `base_title` itself (e.g.
/// `Artist 'Song' Official Video`, `Artist「Song」Official MV`, `【MV】Song / Artist`,
/// `Song | Artist (Official Video)`, `ARTIST: SONG`, `Artist & Guest - Song`,
/// `Artist- "Song"`, `Artist - Song | Album`) rather than a strictly longer different
/// song (`One More Time`, `Hello, Goodbye`, `Stay With Me`, `Heroes / "Helden"`).
fn is_same_song_upload_title(artist: &str, base_title: &str, name: &str, want_artists: &[String], plain_artists: &[String]) -> bool {
    if is_exact_song_title(artist, base_title, name, want_artists, plain_artists) {
        return true;
    }
    let want_base = title_norm(base_title);
    if want_base.is_empty() {
        return false;
    }
    // For non-edition dash queries like "Harness Your Hopes - B-side" or
    // "Won't Get Fooled Again - Single Edit", an official upload titled with the exact
    // song head before the dash is still the same song (not a longer different song).
    let dash_head = [" - ", " – ", " — "]
        .iter()
        .filter_map(|sep| base_title.split_once(sep).map(|(h, _)| title_norm(h)))
        .find(|h| !h.is_empty());
    let matches_want = |cand: &str| {
        let raw_n = title_norm(cand);
        let stripped_n = title_norm(strip_format_tail(cand));
        let ok = |n: &str| n == want_base || dash_head.as_deref() == Some(n);
        ok(&raw_n) || ok(&stripped_n)
    };
    let check_core = |frag: &str| -> bool {
        if matches_want(frag) {
            return true;
        }
        for sep in [" - ", " – ", " — ", "- ", " -", ": ", " / "] {
            if let Some((left, right)) = frag.split_once(sep)
                && is_artist_or_collab(left, artist, want_artists, plain_artists)
                && matches_want(right)
            {
                return true;
            }
            if let Some((left, right)) = frag.rsplit_once(sep)
                && is_artist_or_collab(right, artist, want_artists, plain_artists)
                && matches_want(left)
            {
                return true;
            }
        }
        if let Some(rest) = strip_leading_artist(frag, artist)
            && matches_want(rest)
        {
            return true;
        }
        false
    };
    let unbr = crate::lyrics::unbracketed(name);
    if check_core(&unbr) {
        return true;
    }
    for pipe in [" | ", "｜"] {
        if let Some((left, right)) = unbr.split_once(pipe) {
            if (is_artist_or_collab(left, artist, want_artists, plain_artists) && matches_want(right))
                || (is_artist_or_collab(right, artist, want_artists, plain_artists) && matches_want(left))
                || (!has_non_studio_word(right) && check_core(left))
            {
                return true;
            }
        }
    }
    false
}

fn has_non_studio_word(text: &str) -> bool {
    const BAD: [&str; 38] = [
        "live", "acoustic", "unplugged", "remix", "rework", "mashup", "demo", "instrumental",
        "sped up", "speed up", "slowed", "reverb", "nightcore", "extended", "acapella",
        "cover", "karaoke", "edit", "mix", "alternate", "rerecorded", "re-recorded",
        "version", "piano", "orchestral", "concert", "session", "unreleased",
        "off vocal", "ver", "tv size", "short", "inst", "minus one", "backing",
        "game size", "anime size", "without vocals",
    ];
    BAD.iter().any(|w| times_said(text, w) > 0)
}

/// Removes only outermost bracketed groups whose inner text is purely an edition tag
/// ("(2022 Remaster)"), preserving non-edition qualifiers like "(2021 Mix)" or "(B-side)".
fn strip_edition_brackets(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let (mut open, mut depth, mut last) = (0usize, 0u32, 0usize);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' | '【' | '（' | '［' | '〔' | '〖' => {
                if depth == 0 {
                    out.push_str(&s[last..i]);
                    open = i;
                }
                depth += 1;
            }
            ')' | ']' | '}' | '】' | '）' | '］' | '〕' | '〗' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner = &s[open + s[open..].chars().next().map_or(1, char::len_utf8)..i];
                    if !is_edition_tail(inner.trim()) {
                        out.push_str(&s[open..i + c.len_utf8()]);
                    }
                    last = i + c.len_utf8();
                }
            }
            _ => {}
        }
    }
    if depth == 0 {
        out.push_str(&s[last..]);
    } else {
        out.push_str(&s[open..]);
    }
    out
}

/// Whether every bracketed group in `name` is harmless for a studio match: empty, an
/// edition tag ("(2022 Remaster)", respecting Mono/Stereo direction), a featured-artist
/// credit ("(feat. ...)"), "(Explicit)", a film/soundtrack provenance tag
/// ("(From \"8 Mile\" Soundtrack)"), or already present in `wanted_title`. Unrequested
/// takes like "(Live)", "(Alternate Take)", "(Rerecorded)", "(ライブ)", or
/// "(Nova's Version)" return `false` unless `allow_live` is set for live-only brackets.
fn brackets_clean(name: &str, wanted_title: &str, allow_live: bool) -> bool {
    let wanted_fold = crate::fold::fold(wanted_title);
    let wanted_toks: Vec<&str> = wanted_fold.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
    let wants_mono = wanted_toks.contains(&"mono");
    for raw in bracket_groups(name) {
        let inner = raw.trim();
        if inner.is_empty() {
            continue;
        }
        let fold = crate::fold::fold(inner);
        let toks: Vec<&str> = fold.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty()).collect();
        if !toks.is_empty() && toks.iter().all(|t| wanted_toks.contains(t)) {
            continue;
        }
        if is_edition_tail(inner) {
            if toks.contains(&"mono") && !wants_mono {
                return false;
            }
            if toks.contains(&"stereo") && wants_mono {
                return false;
            }
            continue;
        }
        let low = inner.to_lowercase();
        if low == "explicit" || ["feat.", "feat ", "ft.", "ft ", "featuring ", "with "].iter().any(|p| low.starts_with(p)) {
            continue;
        }
        if low.starts_with("from ") && !has_non_studio_word(&low) {
            continue;
        }
        if allow_live
            && times_said(&low, "live") > 0
            && !["acoustic", "unplugged", "remix", "demo", "instrumental", "cover", "karaoke", "alternate", "rerecorded", "re-recorded", "mashup", "rework"]
                .iter()
                .any(|w| times_said(&low, w) > 0)
        {
            continue;
        }
        return false;
    }
    true
}

fn is_artist_credit(side: &str, artist: &str, want_artists: &[String], plain_artists: &[String]) -> bool {
    let (norm, key) = (crate::lyrics::norm, crate::search::name_key);
    let (ns, ks) = (norm(side), key(side));
    if (!ns.is_empty() && (ns == norm(artist) || want_artists.contains(&ns))) || (!ks.is_empty() && (ks == key(artist) || plain_artists.contains(&ks))) {
        return true;
    }
    let parts: Vec<&str> = side.split([',', '&']).map(str::trim).filter(|p| !p.is_empty()).collect();
    parts.len() > 1 && parts.iter().all(|p| want_artists.contains(&norm(p)) || plain_artists.contains(&key(p)))
}

/// Whether `name` names the wanted song `base_title` itself (bare, with a trailing
/// edition tag, with dash-vs-bracket non-edition qualifier equivalence, as a bilingual
/// `<non-Latin> - <Latin transliteration>` Topic title, or as "Artist - Song" /
/// "Song - Artist"), not a longer different song like "Harbor Lights", "Glass House",
/// "Stay With Me", or "Heroes / Helden".
fn is_exact_song_title(artist: &str, base_title: &str, name: &str, want_artists: &[String], plain_artists: &[String]) -> bool {
    let want_base = title_norm(base_title);
    if want_base.is_empty() {
        return false;
    }
    if title_norm(name) == want_base {
        return true;
    }
    let want_full = fold_alnum(base_title);
    let kept_qual = strip_edition_brackets(name);
    if !want_full.is_empty() && (fold_alnum(name) == want_full || fold_alnum(&kept_qual) == want_full) {
        return true;
    }
    let unbr = crate::lyrics::unbracketed(name);
    if title_norm(split_edition(&unbr).0) == want_base {
        return true;
    }
    for sep in [" - ", " – ", " — "] {
        if let Some((left, right)) = unbr.split_once(sep) {
            if is_artist_credit(left, artist, want_artists, plain_artists)
                && (title_norm(right) == want_base || title_norm(split_edition(right).0) == want_base)
            {
                return true;
            }
            if title_norm(left) == want_base && has_non_latin(left) && is_latin_only(right) && !has_non_studio_word(right) {
                return true;
            }
        }
        if let Some((left, right)) = unbr.rsplit_once(sep)
            && is_artist_credit(right, artist, want_artists, plain_artists)
            && (title_norm(left) == want_base || title_norm(split_edition(left).0) == want_base)
        {
            return true;
        }
        if !want_full.is_empty() {
            if let Some((left, right)) = kept_qual.split_once(sep)
                && is_artist_credit(left, artist, want_artists, plain_artists)
                && fold_alnum(right) == want_full
            {
                return true;
            }
            if let Some((left, right)) = kept_qual.rsplit_once(sep)
                && is_artist_credit(right, artist, want_artists, plain_artists)
                && fold_alnum(left) == want_full
            {
                return true;
            }
        }
    }
    false
}

/// Detailed fit result used by `searched` and `ytm_songs::rescore_detail`.
pub(super) struct FitInfo {
    pub(super) score: f32,
    /// Unbadged clean studio bare-title art track on the artist's own channel (or legacy
    /// `<Artist>Music`/`<Artist>VEVO` handle, without granting own-channel score to the latter).
    pub(super) web_clean_twin: bool,
    /// Clean studio candidate of the same song (`penalty == 0.0 && same_song`).
    pub(super) clean_studio_same_song: bool,
    /// Exact-title live-only artist Topic record (credited only when no studio candidate exists).
    pub(super) live_topic: bool,
    /// The label's own studio record of the song (what earns a Topic upload its bonus, or
    /// the same one listed on the artist's channel under the song's name alone).
    pub(super) master: bool,
}

/// How well a video fits the song "artist - title" of `secs` seconds, from about -1 to
/// 1.5: the title and the artist have to be there, the length has to agree, the label's
/// own upload ("Artist - Topic", the channel named for one of the song's artists) is
/// preferred, and a live, sped up, covered or remixed version is marked down. `None`
/// for a video that cannot be the song. An upload on any service is given by its
/// title, who put it up, its length in seconds and its plays.
fn fit_of(artist: &str, title: &str, secs: u32, name: &str, by: &str, length: f64, plays: f64) -> Option<f32> {
    fit_scored(artist, title, secs, name, by, length, plays, Mark::Unknown, true)
}

/// `fit_of` with the song's explicit/clean `mark` and whether edition-only dash tails
/// may be stripped for automatic matching (`same_recording` passes `false` so search
/// deduplication does not fold distinct editions together).
fn fit_scored(artist: &str, title: &str, secs: u32, name: &str, by: &str, length: f64, plays: f64, mark: Mark, strip_edition: bool) -> Option<f32> {
    fit_detail(artist, title, secs, name, by, length, plays, mark, strip_edition).map(|info| info.score)
}

/// Scores a candidate and reports art-track, studio, and live-Topic metadata.
fn fit_detail(artist: &str, title: &str, secs: u32, name: &str, by: &str, length: f64, plays: f64, mark: Mark, strip_edition: bool) -> Option<FitInfo> {
    let (low, norm) = (name.to_lowercase(), crate::lyrics::norm);
    let (base_title, edition) = if strip_edition { split_edition(title) } else { (title, None) };
    let want_title = norm(base_title);
    // Any of the song's artists will do; a name with nothing to compare is left out.
    let want_artists: Vec<String> = artist.split([',', '&']).map(norm).filter(|a| a.chars().count() > 1).collect();
    let (has_title, has_by) = (crate::lyrics::norm(name), norm(by));
    // The whole title, or most of its words (without trailing edition-only dash tags).
    let words: Vec<String> = base_title.split_whitespace().map(norm).filter(|w| !w.is_empty()).collect();
    let titled = if !want_title.is_empty() && has_title.contains(&want_title) { 1.0 } else { words.iter().filter(|w| has_title.contains(w.as_str())).count() as f32 / words.len().max(1) as f32 };
    let squeezed: String = low.chars().filter(|c| c.is_alphanumeric()).collect();
    // The artists as a name is written plainly too: "A$AP Rocky" is "ASAP Rocky",
    // "P!nk" "Pink", "Rosalía" "Rosalia" (see `search::name_key`).
    let key = crate::search::name_key;
    let plain_artists: Vec<String> = artist.split([',', '&']).map(key).filter(|a| a.chars().count() > 1).collect();
    let (plain_name, plain_by) = (key(name), key(by));
    let by_candidates = channel_artist_names(by);
    let own_channel = official::is_channel_of(artist, by);
    let credited = own_channel || want_artists.iter().any(|a| has_by.contains(a.as_str()) || squeezed.contains(a.as_str())) || plain_artists.iter().any(|a| plain_by.contains(a.as_str()) || plain_name.contains(a.as_str()));
    let off = (length - secs as f64).abs();
    // Without the artist anywhere, only the very title at the very length can be the
    // song: plenty of songs share a title ("Burn"), few its length to the second too.
    if titled < 0.6 || (!credited && (titled < 1.0 || secs == 0 || off > 3.0)) {
        return None;
    }
    let timed = match (secs, length) {
        (0, _) => 0.5,
        (_, l) if l <= 0.0 => 0.3,
        _ if off <= 3.0 => 1.0,
        _ if off <= 10.0 => 0.8,
        _ if off <= 30.0 => 0.4,
        // Much longer or shorter is another cut of it, or not the song.
        _ => return None,
    };
    let seen = (plays.max(1.0).log10() / 9.0).min(1.0) as f32;
    let mut score = 0.30 * titled + if credited { 0.30 } else { 0.0 } + 0.20 * timed + 0.10 * seen;
    // The artists named in the title itself (outside brackets: "Live - Lightning
    // Crashes", not "Lightning Crashes (Live)"), whose words are theirs, not the video's.
    let named = crate::lyrics::unbracketed(name);
    let artists_named: Vec<&str> = artist.split([',', '&']).map(str::trim).filter(|a| !a.is_empty() && times_said(&named, a) > 0).collect();
    let channel = by.trim().trim_end_matches(" - Topic");
    let in_title = |word: &str| times_said(name, word) > times_said(title, word) + artists_named.iter().map(|a| times_said(a, word)).sum::<usize>();
    let mut penalty = 0.0f32;
    for (word, cost) in NOT_THE_RECORD {
        if in_title(word) {
            penalty += cost;
        }
    }
    for (word, cost) in COVER_ACTS {
        if in_title(word) || (times_said(channel, word) > 0 && times_said(artist, word) == 0) {
            penalty += cost;
        }
    }
    if mark == Mark::Clean && times_said(name, "explicit") > times_said(title, "explicit") {
        penalty += 0.25;
    }
    let clean_studio = penalty == 0.0;
    let exact_title = is_exact_song_title(artist, base_title, name, &want_artists, &plain_artists);
    let same_song_title = exact_title || is_same_song_upload_title(artist, base_title, name, &want_artists, &plain_artists);
    let bare_exact = title_norm(name) == title_norm(base_title);
    let clean_brackets = brackets_clean(name, title, false);
    let artist_channel = own_channel || by_candidates.iter().any(|c| want_artists.contains(&norm(c)));
    let official_mv_ok = (artist_channel || low.contains("official")) && (off <= 3.0 || low.contains("official audio"));
    let same_song = exact_title || (official_mv_ok && same_song_title);
    let exempt_longer_penalty = same_song || (same_song_title && clean_brackets && off <= 3.0);
    let mut is_artist_topic = false;
    let mut web_clean_twin = false;
    let (mut live_topic, mut master) = (false, false);
    if let Some(topic) = by.trim().strip_suffix(" - Topic") {
        // The label's own upload only on a channel named for the song's artist (or all
        // of them) and for the song's own studio title (not a longer different song or
        // an unrequested live/alternate take). A Topic record more than 3 s off the wanted
        // length (e.g. a studio re-recording) earns +0.18 rather than +0.25 so an exact-
        // length artist bare art track (+0.20) stays ahead of it.
        let channel: Vec<String> = topic.split([',', '&']).map(norm).filter(|a| !a.is_empty()).collect();
        let plain_channel: Vec<String> = topic.split([',', '&']).map(key).filter(|a| !a.is_empty()).collect();
        is_artist_topic = own_channel || want_artists.contains(&norm(topic)) || channel.iter().any(|c| want_artists.contains(c)) || plain_channel.iter().any(|c| plain_artists.contains(c));
        if is_artist_topic && exact_title {
            if clean_studio && clean_brackets {
                master = true;
                score += if off <= 3.0 || secs == 0 { 0.25 } else { 0.18 };
            } else if penalty > 0.0 && penalty <= 0.15 && times_said(name, "live") > times_said(title, "live") && brackets_clean(name, title, true) {
                live_topic = true;
            }
        }
    } else if clean_studio && artist_channel && bare_exact && clean_brackets && off <= 3.0 && secs > 0 {
        // Exact bare title at the record's length on the artist's own or "<Artist> Official"
        // channel (YouTube's ordinary search lists art tracks without " - Topic"): beats
        // music videos and fan copies (+0.10/+0.00), while staying below the label's
        // Topic record (+0.25) when YouTube Music answers.
        score += 0.20;
        master = true;
        web_clean_twin = times_said(name, "explicit") == 0;
    } else if clean_studio && same_song && (low.contains("official audio") || (off <= 3.0 && secs > 0 && (low.contains("official") || artist_channel))) {
        // A video is often cut longer than the record; only the record's own length and
        // a non-longer title of the same song count (allowing official MV/quote/pipe/collab
        // formats while blocking longer different songs on the artist's channel).
        score += 0.10;
    }
    // An unbadged bare-title exact-length clean Web upload on a legacy `<Artist>Music` /
    // `<Artist>VEVO` handle counts as a clean twin for `Mark::Clean` without granting
    // own-channel score to fan handles like `TaylorSwiftMusic`.
    if !web_clean_twin
        && by.trim().strip_suffix(" - Topic").is_none()
        && clean_studio
        && bare_exact
        && clean_brackets
        && off <= 3.0
        && secs > 0
        && times_said(name, "explicit") == 0
        && is_legacy_music_handle(by, artist)
    {
        web_clean_twin = true;
    }
    // A longer, different song whose title happens to contain the wanted title ("Harbor
    // Lights" for "Harbor", "One More Time" for "One") trails an exact-title studio
    // upload of the same song, even against a low-view fan copy.
    if strip_edition && clean_studio && !exempt_longer_penalty {
        score -= 0.11;
    }
    // When the catalogue explicitly asks for the explicit version, an explicit-titled
    // upload on the artist's own channel beats an unbadged upload (still below a badged
    // [E] Topic record).
    if mark == Mark::Explicit && clean_studio && artist_channel && by.trim().strip_suffix(" - Topic").is_none() && times_said(name, "explicit") > times_said(title, "explicit") {
        score += 0.10;
    }
    // When an edition-only dash tail was stripped, prefer a clean exact-title candidate
    // that actually names that edition (stronger on official/Topic channels than fans).
    if let Some(ed) = edition
        && clean_studio
        && exact_title
        && edition_matches(ed, name)
    {
        let official_src = is_artist_topic || artist_channel || low.contains("official");
        score += if official_src { 0.20 } else { 0.05 };
    }
    score -= penalty;
    Some(FitInfo { score, web_clean_twin, clean_studio_same_song: clean_studio && same_song_title, live_topic, master })
}

/// How well a song from anywhere (`name` by `by`, `length` seconds) fits the song
/// "artist - title" of `secs` seconds, as an upload is measured (see `fit_of`).
pub(crate) fn fit(artist: &str, title: &str, secs: u32, name: &str, by: &str, length: f64) -> Option<f32> {
    fit_of(artist, title, secs, name, by, length, 0.0)
}

/// Whether `upload` is the recording `record` (a song from Spotify or the catalogue)
/// with no picture of its own: the label's audio, an "official audio" or a lyric
/// video. Its music video, a live take or a remix is something else to choose.
pub fn same_recording(record: &Track, upload: &Track) -> bool {
    let credited = record.credits.iter().take(3).map(|c| c.0.as_str()).collect::<Vec<_>>().join(", ");
    let artist = if credited.is_empty() { &record.artists } else { &credited };
    let fit = fit_scored(artist, &record.name, record.duration_ms / 1000, &upload.name, &upload.artists, upload.duration_ms as f64 / 1000.0, 0.0, Mark::Unknown, false);
    fit.is_some_and(|fit| fit >= 0.6) && !own_picture(&upload.name, crate::video::known_kind(&video_id(upload)))
}

/// Whether an upload titled `name` is a picture to choose for itself, a music video,
/// going by what YouTube says it is (`kind`) and not by a word in its title: plenty of
/// official videos are titled with the song's name alone, and plenty of fans' uploads
/// say "official video". YouTube files a label's "official audio" and lyric videos as
/// music videos too, though, and those are the record with a still: only there does
/// the title decide. A label's audio is never a picture, whatever it is titled. Where
/// YouTube has no word on it (somebody's own upload, or one not asked about yet) the
/// title is all there is to go by, as it was for every upload before.
fn own_picture(name: &str, kind: Option<crate::video::Kind>) -> bool {
    match kind {
        Some(crate::video::Kind::Video) => !still_titled(name),
        Some(crate::video::Kind::Record) => false,
        Some(crate::video::Kind::Other) | None => name.to_lowercase().contains("video") && !still_titled(name),
    }
}

/// Whether a title says the upload is the sound with a still or the words on screen:
/// "(Official Audio)", "(Lyric Video)", "[Visualizer]".
fn still_titled(name: &str) -> bool {
    let low = name.to_lowercase();
    ["audio", "lyric", "visualizer", "visualiser"].iter().any(|word| low.contains(word))
}

/// What YouTube Music lists for a search through one of its filters (`params`, as its
/// own pages send them). `None` when it could not be asked.
fn music_search(query: &str, params: &str) -> Option<Value> {
    let pass = crate::limits::YOUTUBE_BROWSE.gate().ok()?;
    asked("search");
    let body = serde_json::json!({ "query": query, "params": params, "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": "1.20250101.01.00", "hl": "en", "gl": "US" } } });
    ask_youtube(&pass, "https://music.youtube.com/youtubei/v1/search?prettyPrint=false", Some(&body), 6)
}

/// All the text in column `n` of a row of YouTube Music's listings.
fn column(v: &Value, n: usize) -> String {
    v["flexColumns"][n]["musicResponsiveListItemFlexColumnRenderer"]["text"]["runs"].as_array().map(|runs| runs.iter().filter_map(|r| r["text"].as_str()).collect()).unwrap_or_default()
}

/// "4:13" or "1:02:03" in seconds.
fn clock_secs(text: &str) -> Option<f64> {
    text.trim().split(':').try_fold(0.0, |sum, part| part.parse::<f64>().ok().map(|n| sum * 60.0 + n))
}

/// What YouTube says the upload in a row of YouTube Music's listings is.
fn row_kind(v: &Value) -> Option<crate::video::Kind> {
    let mut said = Vec::new();
    find(v, "musicVideoType", &mut said);
    said.first().and_then(|kind| kind.as_str()).map(crate::video::Kind::named)
}

/// The videos YouTube Music has for a search, each with its plays and what YouTube
/// says it is: an official music video, or somebody's upload. One request tells it for
/// all twenty, where asking about each video takes a request apiece; every answer is
/// remembered (see `video::kind`). `None` when it could not be asked. A video is named
/// here as the record is, not by its own title on YouTube.
pub(crate) fn music_videos(query: &str) -> Option<Vec<(Track, u64, crate::video::Kind)>> {
    // (`params` is the Videos filter.)
    let v = music_search(query, "EgWKAQIQAWoKEAkQBRAKEAMQBA%3D%3D")?;
    let mut rows = Vec::new();
    find(&v, "musicResponsiveListItemRenderer", &mut rows);
    let found: Vec<(Track, u64, crate::video::Kind)> = rows
        .into_iter()
        .filter_map(|v| {
            let id = v["playlistItemData"]["videoId"].as_str().filter(|id| id.len() == 11)?;
            // "Artist & Other • 593M views • 4:13"
            let about = column(v, 1);
            let parts: Vec<&str> = about.split('•').map(str::trim).collect();
            let track = Track { uri: format!("youtube:{id}"), name: column(v, 0), artists: parts.first()?.to_string(), album: "YouTube".into(), art: thumb(id), art_big: thumb(id), duration_ms: (clock_secs(parts.last()?)? * 1000.0) as u32, ..Default::default() };
            Some((track, parts.get(1).and_then(|plays| count(plays)).unwrap_or(0), row_kind(v)?))
        })
        .collect();
    crate::video::note_kinds(found.iter().map(|(t, _, kind)| (video_id(t), *kind)));
    Some(found)
}

/// Videos matching a search, as `search` gives them, with what YouTube says each one
/// is found out on the way (asked of YouTube Music at the same time, so it costs no
/// wait): `same_recording` then knows a music video from the record by more than
/// its title. An upload that answer did not cover is asked about afterwards, for the
/// next search to know.
///
/// The last few searches are remembered for a few minutes, and one still being asked
/// is waited for rather than asked again: a search started while its words were being
/// typed (see `App::typed`) is the one Enter then shows.
pub fn search_songs(query: &str) -> Vec<Track> {
    type Asked = (std::time::Instant, Arc<std::sync::OnceLock<Vec<Track>>>);
    static RECENT: Mutex<Vec<(String, Asked)>> = Mutex::new(Vec::new());
    let key = query.trim().to_lowercase();
    let cell = {
        let mut recent = RECENT.lock().unwrap();
        recent.retain(|(_, (at, _))| at.elapsed() < std::time::Duration::from_secs(180));
        match recent.iter().find(|(k, _)| *k == key) {
            Some((_, (_, cell))) => cell.clone(),
            None => {
                let cell = Arc::new(std::sync::OnceLock::new());
                recent.push((key, (std::time::Instant::now(), cell.clone())));
                if recent.len() > 12 {
                    recent.remove(0);
                }
                cell
            }
        }
    };
    let found = cell.get_or_init(|| ask_songs(query)).clone();
    if found.is_empty() {
        // Nothing found may be a moment offline: the next search asks again.
        RECENT.lock().unwrap().retain(|(_, (_, c))| !Arc::ptr_eq(c, &cell));
    }
    found
}

/// `search_songs` for noobify's own looking up (see `resolve`): what kind each upload
/// is goes unasked, as each of those is one of the hour's checks.
pub(crate) fn search_songs_only(query: &str) -> Vec<Track> {
    // A search's first answers are kept three days: what YouTube lists for the same
    // words hardly changes in that time, and searches are asked again a lot (the same
    // artist, the box typed into again). Only the first page; more is asked for live.
    let key = format!("songs {}", query.trim().to_lowercase());
    kept(&key, 72, Vec::is_empty, || {
        crate::pool::scope(|s| {
            s.spawn(|| music_videos(query));
            search(query)
        })
    })
}

fn ask_songs(query: &str) -> Vec<Track> {
    let found = search_songs_only(query);
    // What kind each upload is (a music video, a still) is asked for the first few, and
    // only while noobify isn't asking YouTube much: one search was 20 more requests.
    let unknown: Vec<String> = found.iter().take(8).map(video_id).filter(|id| id.len() == 11 && crate::video::known_kind(id).is_none()).collect();
    if !unknown.is_empty() && !refused() && pace() == Pace::Calm {
        crate::jobs::later(crate::jobs::Pri::Idle, move || {
            for some in unknown.chunks(4) {
                crate::pool::scope(|s| some.iter().for_each(|id| drop(s.spawn(move || crate::video::kind(id, Spend::Listed)))));
            }
        });
    }
    found
}

/// How likely an upload (`t`, its channel in `artists`, played `plays` times) found
/// for "artist - title" of `secs` seconds is the song's music video, for ranking them
/// (see `official_videos`): its plays (on a log scale), a minute off the song's length
/// costing as much as ten times fewer plays, the artist's own channel (or a VEVO one)
/// ahead, and the record with a still ("official audio") far behind. Its title's words
/// count too (see `video_words`).
fn video_likely(artist: &str, title: &str, secs: u32, t: &Track, plays: u64) -> f64 {
    let squash = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let own_channel = |channel: &str| {
        let (channel, artist) = (squash(channel), squash(artist.split(',').next().unwrap_or(artist)));
        !artist.is_empty() && (channel.contains(&artist) || channel.ends_with("vevo"))
    };
    let off_by = if secs == 0 { 0.0 } else { (t.duration_ms as f64 / 1000.0 - secs as f64).abs() };
    let own = own_channel(&t.artists);
    let mut score = (plays as f64 + 1.0).ln() - off_by / 60.0 * 10f64.ln() + if own { 1.0 } else { 0.0 };
    if still_titled(&t.name) && !still_titled(title) {
        score -= 1000.0;
    }
    score + video_words(artist, title, &t.name, own)
}

/// Words in a music video's title that say it is the cleaned-up cut ("Clean", "Radio
/// Edit", "Bleeped"…): such a video is put behind as if a thousand times less played.
const CLEANED_UP: [&str; 5] = ["clean", "censored", "radio edit", "tv edit", "bleeped"];
/// Words in a music video's title that say it is the cut as it was made ("Explicit",
/// "Uncensored"…): put ahead as if a hundred times more played, but only on the
/// artist's own channel or a VEVO one, so a fan's re-upload never comes before the
/// real video by saying so.
const AS_MADE: [&str; 4] = ["explicit", "uncensored", "dirty", "unrated"];

/// What a music video's title (`name`) says of which cut it is, on the scale of
/// `video_likely`: none of it for a word the song's own title (or its artist's name,
/// "Clean Bandit") has too. `own`: the artist's own channel, or a VEVO one. (YouTube's
/// listings carry no explicit mark for videos: the title is all there is.)
fn video_words(artist: &str, title: &str, name: &str, own: bool) -> f64 {
    let said = |word: &str| times_said(name, word) > times_said(title, word) + times_said(artist, word);
    let mut score = 0.0;
    if CLEANED_UP.iter().any(|w| said(w)) {
        score -= 1000f64.ln();
    }
    if own && AS_MADE.iter().any(|w| said(w)) {
        score += 100f64.ln();
    }
    score
}

/// The official music videos there are for the song `title` by `artist` (`secs`
/// long, 0 if not known), the likeliest first: each one's id and length in seconds.
/// Only what YouTube itself marks as an official music video counts, and it has to
/// name the artist and the title as `fit_of` asks of any upload (its length is left
/// out of that: a video is often cut longer than the record). `None` when YouTube
/// could not be asked, which is not the same as there being none. With them, whether
/// every candidate asked about was answered for: if not, finding none of these is no
/// "none" (one unanswered may be the video).
///
/// The likeliest is the most watched (of a song's official uploads, its music video
/// is the one people watch; a vertical cut or a "making of" trails far behind), on
/// the artist's own channel or their label's VEVO, and near the record's length: a
/// minute longer weighs as much as a tenth of the plays, so a short film, a live take
/// or an extended cut goes behind the video proper. One titled as the audio, the
/// lyrics or a visualiser is the record with a still or words over it: those come
/// after every real video, for a song that has nothing else. A title saying it is the
/// cleaned-up cut goes behind, and one saying it is the explicit cut, on the artist's
/// own channel or VEVO, ahead (see `video_words`).
pub(crate) fn official_videos(artist: &str, title: &str, secs: u32, spend: Spend) -> Option<(Vec<(String, u32)>, bool)> {
    let query = format!("{artist} - {title}");
    // YouTube's own search knows each upload's full title ("... (Official Video)");
    // YouTube Music's knows what each one is. Asked at once.
    // (Once a session, when both answered: a song's video looked for again asks only
    // what is still unknown, see `video::Retries`.)
    static SEARCHED: crate::video::Memo<(Vec<(Track, u64)>, Option<Vec<(Track, u64, crate::video::Kind)>>)> = crate::video::Memo::new();
    let (uploads, listed) = SEARCHED.or_ask(
        &query,
        || {
            crate::pool::scope(|s| {
                let listed = s.spawn(|| music_videos(&query));
                (search_counted(&format!("{query} official video")), listed.join().ok().flatten())
            })
        },
        |(uploads, listed)| !uploads.is_empty() && listed.is_some(),
    );
    if uploads.is_empty() && listed.is_none() {
        return None;
    }
    // (The title without "(feat. ...)": those words would let through any other song
    // the featured artist is on.)
    let plain = Some(crate::lyrics::unbracketed(title)).filter(|plain| !plain.is_empty()).unwrap_or(title.to_owned());
    let fitting = |t: &Track, plays: u64| fit_of(artist, &plain, 0, &t.name, &t.artists, t.duration_ms as f64 / 1000.0, plays as f64).is_some();
    let likely = |t: &Track, plays: u64| video_likely(artist, title, secs, t, plays);
    // (score, id, seconds)
    let mut found: Vec<(f64, String, u32)> = uploads.iter().filter(|(t, plays)| fitting(t, *plays)).map(|(t, plays)| (likely(t, *plays), video_id(t), t.duration_ms / 1000)).collect();
    // What only YouTube Music listed has the record's title for a name, which cannot
    // tell a video from a still; it is its plays that put it before or behind.
    for (t, plays, kind) in listed.iter().flatten() {
        if *kind == crate::video::Kind::Video && !uploads.iter().any(|u| u.0.uri == t.uri) && fitting(t, *plays) {
            found.push((likely(t, *plays), video_id(t), t.duration_ms / 1000));
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Most are known from the listing; the likeliest few of the rest are asked about,
    // as many as `spend` may still ask (asked at once, more than that would leave which
    // got a check to chance, the likeliest perhaps not).
    let unknown: Vec<&String> = found.iter().map(|f| &f.1).filter(|id| crate::video::known_kind(id).is_none()).take(6).collect();
    ask_candidate_kinds(&unknown[..unknown.len().min(checks_left_for(spend))], spend);
    // (Unsaid: one of them still not known, asked in vain or not asked for want of
    // checks. Not settled as none, then.)
    let unsaid = unknown.iter().any(|id| crate::video::known_kind(id).is_none());
    found.retain(|(_, id, _)| crate::video::known_kind(id) == Some(crate::video::Kind::Video));
    // (With none found and some not answered for, there may yet be one.)
    (!found.is_empty() || !unsaid).then(|| (found.into_iter().map(|(_, id, secs)| (id, secs)).collect(), !unsaid))
}

/// Asks what these uploads are, at once: candidates for a song's music video, from
/// `spend`'s share. For the song playing they may take the last of the hour's, within
/// its `CHECKS_A_SONG` (before, six candidates a song took six of those, any song).
fn ask_candidate_kinds(ids: &[&String], spend: Spend) {
    crate::pool::scope(|s| ids.iter().for_each(|id| drop(s.spawn(move || crate::video::kind(id, spend)))));
}

/// What YouTube says the upload a YouTube song plays from is. When it will not say
/// that of the one upload (it refuses those questions for hours at a time, while its
/// searches go on answering), a search for the song is asked instead: the song is
/// nearly always in its own listing, where every row says what it is.
pub(crate) fn kind_of(track: &Track, spend: Spend) -> Option<crate::video::Kind> {
    // For testing a song whose first ask fails (as when YouTube refuses it):
    // `--fail-kind-once` makes the first ask of the run come back unanswered, asking
    // nothing.
    #[cfg(feature = "dev")]
    {
        static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if crate::args::all().any(|a| a == "--fail-kind-once") && !FAILED.swap(true, Ordering::Relaxed) {
            crate::trace("video: --fail-kind-once: this kind ask fails");
            return None;
        }
    }
    let id = video_id(track);
    crate::video::kind(&id, spend).or_else(|| {
        // (Once a session a song, when it answered: the same search says the same
        // again, and a song's video looked for again while the player won't say
        // repeated it every time.)
        static SEARCHED: crate::video::Memo<Option<()>> = crate::video::Memo::new();
        let query = format!("{} {}", track.artists, track.name);
        SEARCHED.or_ask(
            &id,
            || {
                crate::pool::scope(|s| {
                    let listed = s.spawn(|| music_videos(&query));
                    let _ = note_record_kinds(&query);
                    listed.join().ok().flatten().is_some().then_some(())
                })
            },
            Option::is_some,
        );
        crate::video::known_kind(&id)
    })
}

/// Which upload a song's audio in the bank came from: the one chosen by hand if one
/// was, or else the match. `None` for a song not fetched yet.
pub(crate) fn matched_id(track: &Track) -> Option<String> {
    let source = source_for(track, true)?;
    let base = bank().join(key_of(&source));
    let last = |ext: &str| std::fs::read_to_string(base.with_extension(ext)).ok().and_then(|s| s.lines().last().map(|l| l.trim().to_owned())).filter(|id| !id.is_empty());
    if let Source::Video(id, _) = &source {
        // (`.id` only when another upload stood in for this one.)
        return last("id").or_else(|| Some(id.clone()));
    }
    last("pick").or_else(|| last("id"))
}

/// The track's audio in the song bank, fetched first if it is not there: waits up to
/// `secs` seconds for all of it. `None` when it did not come.
pub(crate) fn banked_within(track: &Track, secs: u64) -> Option<std::path::PathBuf> {
    let cache = ensure(source_for(track, true)?);
    let begun = std::time::Instant::now();
    while !cache.done.load(Ordering::Relaxed) && begun.elapsed().as_secs() < secs {
        std::thread::sleep(Duration::from_millis(100));
    }
    banked_file(track)
}

/// Where what is known about a song's music video is noted: beside its audio in the
/// song bank.
pub(crate) fn video_note(track: &Track) -> Option<std::path::PathBuf> {
    Some(bank().join(key_of(&source_for(track, true)?)).with_extension("video"))
}

/// YouTube's uploads for a search as (id, title, channel, seconds, plays, whether YouTube
/// has verified the channel as an artist's own: see `search_badged`). Asked of
/// YouTube directly, which takes a few tenths of a second; through yt-dlp, which takes
/// a few seconds, only when that gives nothing.
fn candidates(query: &str) -> Vec<(String, String, String, f64, f64, bool)> {
    let quick: Vec<_> = search_badged(query, VIDEOS).into_iter().take(12).map(|(t, plays, badge, topic)| (t.uri.trim_start_matches("youtube:").to_owned(), t.name, if topic { format!("{} - Topic", t.artists) } else { t.artists }, t.duration_ms as f64 / 1000.0, plays as f64, badge)).collect();
    if !quick.is_empty() {
        return quick;
    }
    let found = dump("search", &[], &format!("ytsearch10:{query}")).unwrap_or_default();
    entries(&found).map(|v| (text(&v["id"]), text(&v["title"]), channel(v), v["duration"].as_f64().unwrap_or(0.0), v["view_count"].as_f64().unwrap_or(0.0), false)).filter(|c| c.0.len() == 11).collect()
}

/// YouTube Music's last few "Songs" answers, by the words searched (see `note_record_kinds`).
static ANSWERED: Mutex<Vec<(String, Arc<Vec<Value>>)>> = Mutex::new(Vec::new());

/// Which records YouTube Music has said this session are explicit (`true`), and which
/// are the cleaned-up copy of one that is (`false`), by id. What it doesn't say of any
/// other isn't guessed.
static MARKS: Mutex<Option<std::collections::HashMap<String, bool>>> = Mutex::new(None);

/// What `MARKS` has of this upload.
pub(crate) fn marked(id: &str) -> Option<bool> {
    MARKS.lock().unwrap().as_ref()?.get(id).copied()
}

/// Asks YouTube Music for a song's records (one lookup, none when it was asked before),
/// for `marked` to know them by.
pub(crate) fn learn_marks(query: &str) {
    note_record_kinds(query);
}

/// What YouTube Music's "Songs" for a search say each one is (a song, a music video),
/// remembered (see `kind_of`); and its rows, for matching (see `searched`). Empty when
/// it could not be asked. One answer serves both: the last few are kept for the
/// session, by the words searched (`kind_of` and `searched` word a song alike but for
/// the dash), so a song looked up both ways asks once.
fn note_record_kinds(query: &str) -> Arc<Vec<Value>> {
    let words = query.replace(" - ", " ").to_lowercase();
    if let Some((_, rows)) = ANSWERED.lock().unwrap().iter().find(|(w, _)| *w == words) {
        return rows.clone();
    }
    // (`params` is the Songs filter.)
    let Some(v) = music_search(query, "EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D") else { return Arc::default() };
    let mut found = Vec::new();
    find(&v, "musicResponsiveListItemRenderer", &mut found);
    // (What YouTube says each one is comes with the answer: remembered, for free.)
    crate::video::note_kinds(found.iter().filter_map(|v| Some((v["playlistItemData"]["videoId"].as_str()?.to_owned(), row_kind(v)?))));
    let rows = Arc::new(found.into_iter().cloned().collect::<Vec<Value>>());
    MARKS.lock().unwrap().get_or_insert_default().extend(ytm_songs::marks(&rows));
    let mut answered = ANSWERED.lock().unwrap();
    answered.retain(|(w, _)| *w != words);
    answered.push((words, rows.clone()));
    if answered.len() > 16 {
        answered.remove(0);
    }
    rows
}

/// For the probe: every search result for a song with how well it fits.
pub fn fits(query: &str, secs: u32) -> Vec<String> {
    let (artist, title) = query.split_once(" - ").unwrap_or(("", query));
    candidates(query).iter().map(|(_, name, by, length, plays, _)| format!("{:>5} {:>4}s {name} | {by}", fit_of(artist, title, secs, name, by, *length, *plays).map(|f| format!("{f:.2}")).unwrap_or("-".into()), *length as u32)).collect()
}

/// The videos for a song, the best fit first. A song whose record names its own
/// video (a Discogs release lists them; `key` says which song it is) has that one
/// first, and nothing is searched for unless `further` asks for the ones after it.
fn ranked(query: &str, secs: u32, mark: Mark, key: &str, further: bool) -> Vec<String> {
    let Some(named) = key.strip_prefix("dg-").and_then(crate::discogs::video) else { return searched(query, secs, mark) };
    let mut ids = vec![named];
    if further {
        let more: Vec<String> = searched(query, secs, mark).into_iter().filter(|id| *id != ids[0]).collect();
        ids.extend(more);
    }
    ids
}

/// Under what a search's match is kept (see `searched`). ("match3": only YouTube's
/// own search was asked, and a "- Topic" channel counted as the label's only when named
/// for the artist; "match4": YouTube Music's records are asked beside it again, the
/// explicit one before its clean twin; "match5": kept apart by the song's mark, since a
/// record's explicit and clean songs are searched for by the same words, and a guess at
/// a song nothing fits is never kept; "match6": the artist's own uploads before the
/// catalogue's copies, see `official`; "match6a": the same with music videos off.)
fn match_name(query: &str, secs: u32, mark: Mark) -> String {
    let mark = match mark {
        Mark::Explicit => "explicit",
        Mark::Clean => "clean",
        Mark::Unknown => "unknown",
    };
    let audio = if music_videos_on() { "" } else { "a" };
    format!("match6{audio} {mark} {query} {secs}")
}

/// Whether music videos are on (Settings, Music videos: Always or When focused). Off,
/// the listener only hears the song, so a match takes the studio record before the
/// official video (see `searched`).
fn music_videos_on() -> bool {
    #[cfg(test)]
    if let Some(on) = tests_web::VIDEOS.get() {
        return on;
    }
    crate::config::load().video
}

/// What a banked match is noted as looked up by (its `.q`): the matcher, whether for
/// the sound alone, and the words searched for. Turning music videos on or off makes
/// another of it, so a song here is looked at again as it is next played.
fn looked_up_by(query: &str) -> String {
    format!("{MATCHER}{} {query}", if music_videos_on() { "" } else { "a" })
}

/// The videos a search finds for a song, the best fit first. Found once and kept for
/// a month; but for a guess, when nothing found fits, which is only played: a better
/// answer may come the next time (what it was found in is kept for hours all the same).
fn searched(query: &str, secs: u32, mark: Mark) -> Vec<String> {
    let (name, videos) = (match_name(query, secs, mark), music_videos_on());
    // While YouTube refuses this computer only what was found before is had: nothing
    // is asked, and nothing found meanwhile (SoundCloud's alone, YouTube unasked) is
    // kept for the month as the song's match.
    if refused() {
        return kept_only(&name).unwrap_or_default();
    }
    let guess = std::cell::Cell::new(false);
    kept(&name, 720, |ids: &Vec<String>| ids.is_empty() || guess.get() || refused(), || {
        let (artist, title) = query.split_once(" - ").unwrap_or(("", query));
        // The uploads on YouTube and the records on YouTube Music, asked at once.
        // (YouTube's uploads hold the label's own, "Artist - Topic", among them; only
        // YouTube Music's say which record is explicit.)
        let (found, rows) = crate::pool::scope(|s| {
            let rows = s.spawn(|| note_record_kinds(query));
            (candidates(query), rows.join().unwrap_or_default())
        });
        let mut web_art: Vec<String> = Vec::new();
        let mut entries: Vec<(String, FitInfo)> = found
            .iter()
            .filter_map(|(id, name, by, length, plays, _)| {
                let info = fit_detail(artist, title, secs, name, by, *length, *plays, mark, true)?;
                if info.web_clean_twin {
                    web_art.push(id.clone());
                }
                Some((id.clone(), info))
            })
            .collect();
        ytm_songs::rescore_detail(artist, title, secs, mark, &rows, &web_art, &mut entries);
        // Only credit a live-only Topic record when no studio candidate of the same song exists.
        let any_studio = entries.iter().any(|(_, e)| e.clean_studio_same_song && e.score >= 0.6);
        if !any_studio {
            for (_, e) in &mut entries {
                if e.live_topic {
                    e.score += 0.14;
                }
            }
        }
        // The artist's own uploads before the catalogue's copies (see `official`).
        let explicit = ytm_songs::explicit_there(artist, title, secs, mark, &rows);
        // (A song wanted clean, and there both ways or not said: its clean record is the
        // one thing surely that.)
        let ahead = mark != Mark::Clean || !explicit && !rows.is_empty();
        // With music videos off, the label's studio record comes before any video of the
        // song. (Not one of an explicit song that nothing there says is the explicit
        // record: that is likely the cleaned-up one, and the video the song as made.)
        let master = if videos || mark == Mark::Explicit && !explicit { None } else { entries.iter().filter(|(id, e)| e.master && crate::video::known_kind(id) != Some(crate::video::Kind::Video)).map(|(_, e)| e.score).max_by(f32::total_cmp) };
        for (id, name, by, length, _, badge) in &found {
            if ytm_songs::is_record(&rows, id) {
                continue;
            }
            let Some((_, entry)) = entries.iter_mut().find(|(e, info)| e == id && info.clean_studio_same_song) else { continue };
            let kind = crate::video::known_kind(id);
            // (By a channel of the very name of one YouTube has verified, without being
            // it: not theirs.)
            let theirs = *badge || !found.iter().any(|f| f.5 && f.2.eq_ignore_ascii_case(by));
            let own = official::own(artist, title, name, by, kind).filter(|_| theirs);
            if let Some(own) = own.filter(|_| ahead) {
                entry.score += official::ahead(own, secs, (length - f64::from(secs)).abs(), mark, explicit);
            }
            if let Some(master) = master.filter(|_| own == Some(official::Own::Video) || own_picture(name, kind)) {
                entry.score = entry.score.min(master - 0.01);
            }
        }
        let mut scored: Vec<(f32, String)> = entries.into_iter().map(|(id, e)| (e.score, id)).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        // When YouTube has no upload that is clearly the song (or is not answering),
        // SoundCloud may: its free-to-play uploads are held to the same measure and ranked
        // among them. Asking it takes several seconds, which a song YouTube plainly has
        // (right title, artist and length score 0.6 and up) is not made to wait for.
        if scored.first().is_none_or(|(best, _)| *best < 0.6) {
            scored.extend(sound_fits(query, artist, title, secs));
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        }
        crate::trace(&format!("match: {query} ({secs}s) -> {:?}", scored.iter().take(3).collect::<Vec<_>>()));
        // Nothing fits: whatever YouTube puts first is the best guess left.
        if scored.is_empty() {
            guess.set(true);
            return found.into_iter().map(|c| c.0).take(1).collect();
        }
        scored.into_iter().map(|(_, id)| id).collect()
    })
}

/// Which of these uploads of the song "artist - title" to take: the artist's own first (a
/// still before a video; with music videos off, the catalogue's copy between the two),
/// else in the order they came.
pub(crate) fn best_upload<'a>(artist: &str, title: &str, uploads: impl Iterator<Item = &'a Track>) -> Option<&'a Track> {
    // (`max_by_key` gives the last of several alike.)
    let mut uploads: Vec<&Track> = uploads.collect();
    uploads.reverse();
    let videos = music_videos_on();
    uploads.into_iter().max_by_key(|t| official::place(artist, title, &t.name, &t.artists, crate::video::known_kind(&video_id(t)), videos))
}

/// SoundCloud's free-to-play uploads that are the record itself, each with how well it
/// fits, best first: measured as its stand-ins are (see `standin::rank_sound`), never a
/// cover, a remix or a Go+ preview, and the artist's own before a fan's copy.
fn sound_fits(query: &str, artist: &str, title: &str, secs: u32) -> Vec<(f32, String)> {
    let _ = query;
    let song = Track { name: title.to_owned(), artists: artist.to_owned(), duration_ms: secs * 1000, ..Default::default() };
    crate::standin::sound_ranked(&song, &|q| sound_candidates(q, 25)).studio.into_iter().map(|p| (p.score, p.uri)).collect()
}

fn track_id(v: &Value) -> Option<String> {
    Some(track(v)?.uri.trim_start_matches("youtube:").to_owned())
}

/// Which way of matching a song to an upload the banked audio was found by; raised
/// when the matcher would now choose differently (2: by every credited artist, and
/// the record as it was made over the cleaned-up one; 3: YouTube's uploads alone, a
/// "- Topic" channel the label's only when named for the artist, and covers on a
/// piano or by a karaoke act's channel marked down; 4: YouTube Music's records asked
/// again beside the uploads, the explicit one first, so the clean ones 3 matched heal;
/// 5: the artist's own uploads before the catalogue's copies, see `official`).
const MATCHER: &str = "m5";

static ACTIVE: Mutex<Vec<(String, Arc<Cache>)>> = Mutex::new(Vec::new());
/// In tests (and the e2e stress test), every song `ensure_for` was asked for, by key.
#[cfg(any(test, feature = "e2e"))]
static ENSURED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Why a local file of `size` bytes (`None`: it isn't there) can't be played, in words;
/// empty when it can.
fn file_why(size: Option<u64>) -> String {
    match size {
        None => "This file isn't where it was any more. Right-click the song and pick Locate file… to point noobify at it".to_owned(),
        Some(0) => "This file is empty: there is nothing in it to play".to_owned(),
        Some(_) => String::new(),
    }
}

/// Whether a song that didn't come is asked for a second time, taking the next best
/// upload: only a song matched by search, on the first go (`strict`), when nothing came
/// (`got`), and not one whose upload was `picked` by hand, which is the same upload
/// both times.
fn second_go(strict: bool, matched: bool, got: bool, picked: bool) -> bool {
    strict && matched && !got && !picked
}

/// The banked audio for `source`, starting its download if it is not there yet.
pub fn ensure(source: Source) -> Arc<Cache> {
    ensure_for(source, false, false)
}

/// How long a song being played has for its tries, of the player's `LIMIT` (60 s): the
/// rest is the player's margin for starting the sound once it is here.
pub(crate) const PLAYING_BUDGET: Duration = Duration::from_secs(50);
/// The shortest try begun for a song being played: with less left, it says why now.
const SHORTEST_TRY: Duration = Duration::from_secs(4);

/// The song being played (by the `listener` themselves, or not) now waits for this
/// download, begun for it or for the bank before: it is promoted (see `Cache::playing`).
fn promote(cache: &Cache, listener: bool) {
    if listener {
        cache.listener.store(true, Ordering::Relaxed);
    }
    // (A trial's download that a song being played now waits for is that song's: its
    // other ways are tried as any song's are. See `bank_as_trial`.)
    cache.trial.store(false, Ordering::Relaxed);
    if !cache.playing.swap(true, Ordering::Relaxed) {
        cache.deadline.lock().unwrap().get_or_insert_with(|| std::time::Instant::now() + PLAYING_BUDGET);
    }
}

/// How long is left before the song being played is given up on, for this download;
/// `None` for one only the bank wants.
fn time_left(cache: &Cache) -> Option<Duration> {
    cache.playing.load(Ordering::Relaxed).then(|| cache.deadline.lock().unwrap().map_or(PLAYING_BUDGET, |d| d.saturating_duration_since(std::time::Instant::now())))
}

/// Whether another try has time to be made before the song being played is given up on.
fn time_for_a_try(cache: &Cache) -> bool {
    time_left(cache).is_none_or(|left| left >= SHORTEST_TRY)
}

/// `ensure`, for a song the `listener` started themselves (clicked, skipped to). While
/// YouTube limits noobify nothing is asked of it, the listener's own song included:
/// one not here yet comes from SoundCloud at once (see `stand_in`).
/// `playing`: for the song being played (see `promote`).
fn ensure_for(source: Source, listener: bool, playing: bool) -> Arc<Cache> {
    ensure_as(source, listener, playing, false)
}

/// The songs kept out of what plays by itself this session (see `resilience`), by the
/// key of what they were asked as: not fetched ahead either (see `ensure_as`). The
/// player notes them as a song fails for good (`keep_out`), and lets one in again as
/// it plays (`let_in`).
static KEPT_OUT: Mutex<std::collections::VecDeque<String>> = Mutex::new(std::collections::VecDeque::new());

pub(crate) fn keep_out(key: &str) {
    let mut kept = KEPT_OUT.lock().unwrap();
    if !kept.iter().any(|k| k == key) {
        if kept.len() >= crate::resilience::QUARANTINE_MOST {
            kept.pop_front();
        }
        kept.push_back(key.to_owned());
    }
}

pub(crate) fn let_in(key: &str) {
    KEPT_OUT.lock().unwrap().retain(|k| k != key);
}

fn kept_out(key: &str) -> bool {
    KEPT_OUT.lock().unwrap().iter().any(|k| k == key)
}

/// What became of a breaker's trial fetched into the bank (see `bank_as_trial`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tried {
    /// The whole song is in the bank, sent by the service tried: it answers.
    Came,
    /// The service tried didn't send it: whose doing, and why in words.
    Failed(crate::resilience::Failure, String),
    /// Nothing is said of the service tried (why, in words): let go of, this PC's own
    /// doing (its drive), another service's answer, or a song being played took the
    /// download over. The trial is given back, counting neither way.
    Unsaid(String),
}

/// How long a trial fetched into the bank may take in all (`bank_as_trial`'s `most`,
/// from the player): a slow line passes, as nothing is silent meanwhile.
pub(crate) const TRIAL_MOST: Duration = Duration::from_secs(300);
/// How long it may send nothing (at first, or partway) before it is given up on. The
/// download's own guard is shorter (`FIRST_BYTES`, `STALLED`); this holds where that
/// one isn't standing yet.
#[cfg(not(test))]
pub(crate) const TRIAL_STALL: Duration = Duration::from_secs(30);
#[cfg(test)]
pub(crate) const TRIAL_STALL: Duration = Duration::from_secs(4);
/// How often its holder is told it is still coming (`beat`), to keep its token.
pub(crate) const TRIAL_BEAT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// Fetches `source` into the bank as the trial of its service's breaker (see
/// `player::Engine::trial_ahead`): one try of that service, and only its own whole
/// file, in the bank, says it answers.
///
/// One yt-dlp is started: no other way, no second go, no fresh playlist, nothing
/// standing in (`Cache::trial`). It goes on for as long as it keeps coming, `most` at
/// most, `beat` called now and then meanwhile (its holder keeps the token alive by it,
/// and no one else: see `resilience::keep`). Nothing for `TRIAL_STALL`, `most` gone by,
/// or `stop` set: it is ended, its yt-dlp with it, and let go of, unless a song being
/// played waits for the same download by then (picked by hand: it is that song's).
pub(crate) fn bank_as_trial(source: &Source, most: Duration, stop: &AtomicBool, beat: &dyn Fn()) -> Tried {
    use crate::resilience::{Failure, Fault};
    let Some(tried) = provider_of(source) else { return Tried::Unsaid("a file here".into()) };
    if is_here(source) {
        // (Nothing was asked: nothing is known of the service.)
        return Tried::Unsaid("it is in the bank already".into());
    }
    let cache = ensure_as(source.clone(), false, false, true);
    let begun = std::time::Instant::now();
    let (mut seen, mut since, mut told) = (0, begun, begun);
    let ended = |cache: Arc<Cache>, said: Tried| {
        let_go(cache);
        said
    };
    while !cache.done.load(Ordering::Relaxed) {
        // (A download begun for the bank before, or one a song being played took over:
        // not this trial's one try.)
        if !cache.trial.load(Ordering::Relaxed) {
            return Tried::Unsaid("a song being played waits for it".into());
        }
        if stop.load(Ordering::Relaxed) {
            return ended(cache, Tried::Unsaid("let go of".into()));
        }
        let now = cache.bytes.load(Ordering::Relaxed);
        if now != seen {
            (seen, since) = (now, std::time::Instant::now());
        }
        if since.elapsed() >= TRIAL_STALL || begun.elapsed() >= most {
            let why = if begun.elapsed() >= most { "it took too long to come" } else { "nothing came of it for too long" };
            return ended(cache, Tried::Failed(Failure { provider: Some(tried), fault: if crate::net::up() { Fault::Passing } else { Fault::Offline } }, why.into()));
        }
        if told.elapsed() >= TRIAL_BEAT {
            told = std::time::Instant::now();
            beat();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let why = cache.why.lock().unwrap().clone();
    if !cache.trial.load(Ordering::Relaxed) {
        return Tried::Unsaid("a song being played waited for it".into());
    }
    if cache.cancel.load(Ordering::Relaxed) {
        return Tried::Unsaid("let go of".into());
    }
    // (The bank's drive wouldn't take it: this PC's doing, whatever came.)
    if cache.disk.load(Ordering::Relaxed) {
        return Tried::Unsaid(why);
    }
    let sent = cache.sent.lock().unwrap().map(provider);
    if cache.whole.load(Ordering::Relaxed) {
        // (Its own whole file, from the service tried. One sent by another, the upload
        // of SoundCloud's that fits a matched song best, says nothing of this one.)
        return if sent == Some(tried) && is_here(source) { Tried::Came } else { Tried::Unsaid("another service sent it".into()) };
    }
    if cache.offline.load(Ordering::Relaxed) || !crate::net::up() {
        return Tried::Failed(Failure { provider: Some(tried), fault: Fault::Offline }, why);
    }
    match *cache.fault.lock().unwrap() {
        // (What another service said, or this PC's own doing: nothing of the one tried.)
        Some(noted) if noted.provider != Some(tried) => Tried::Unsaid(why),
        Some(noted) => Tried::Failed(noted, why),
        // (Broke off partway, or sent nothing and said nothing: the service's.)
        None => Tried::Failed(Failure::of(tried, Fault::Passing), if why.is_empty() { "it broke off partway".into() } else { why }),
    }
}

/// `ensure_for`; `trial`: as a breaker's trial (`bank_as_trial`), asked for though its
/// service's breaker is open.
fn ensure_as(source: Source, listener: bool, playing: bool, trial: bool) -> Arc<Cache> {
    // A local file plays where it is: never downloaded, never thrown away after.
    if let Source::File(path) = source {
        let size = std::fs::metadata(&path).map(|m| m.len()).ok();
        let why = file_why(size);
        let size = size.unwrap_or(0);
        return Arc::new(Cache { path, bytes: size.into(), done: AtomicBool::new(true), why: Mutex::new(why), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(true), offline: Default::default(), ..Default::default() });
    }
    let key = key_of(&source);
    #[cfg(any(test, feature = "e2e"))]
    ENSURED.lock().unwrap().push(key.clone());
    // (Another take the listener asked for in its place, while YouTube refuses and
    // nothing of the song's own is here: beside the bank's files, never among them.)
    if playing && !trial && let Some(take) = takes::taken(&key) {
        return takes::ensure(&key, &take, listener);
    }
    let path = bank().join(format!("{key}.audio"));
    let complete = path.with_extension("ok"); // written only once the whole file is saved
    if let Some(cache) = running(&key) {
        if playing {
            promote(&cache, listener);
        }
        return cache;
    }
    // Found to be another song since (see `recheck`), or another version chosen by hand
    // (see `use_version`, for a known upload as for a match): the new one comes in
    // beside it and takes its place once whole, while what is here plays on.
    if path.with_extension("stale").exists() {
        rematch(&key, source.clone(), playing);
    }
    // A match is kept with what was searched for. Audio that was matched to a search
    // since put differently may be another song altogether, so it is matched afresh;
    // a version chosen by hand stays.
    if let Source::Match(query, secs, _, mark) = &source {
        let asked = path.with_extension("q");
        let was = std::fs::read_to_string(&asked).ok();
        let now = looked_up_by(query);
        // (Never while YouTube refuses this computer: the audio here plays as it is,
        // and is looked at once it answers.)
        if was.as_deref() != Some(now.as_str()) && !refused() {
            if complete.exists() && !path.with_extension("pick").exists() {
                // Audio is here: it plays at once, as it is, and is looked at after.
                if may_look_again(playing) {
                    recheck(&key, query, *secs, *mark, &now);
                }
            } else {
                // Nothing to check: noted, so it is not asked again.
                make_bank();
                let _ = crate::config::save(&asked, &now);
            }
        }
    }
    let mut active = ACTIVE.lock().unwrap();
    if let Some((_, cache)) = active.iter().find(|(k, _)| *k == key) {
        if cache.cancel.load(Ordering::Relaxed) {
            // Let go of just now: once it has cleared out, this starts afresh.
            drop(active);
            return ensure_as(source, listener, playing, trial);
        }
        if playing {
            promote(cache, listener);
        }
        return cache.clone();
    }
    if complete.exists() {
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size > 0 {
            if playing && from_youtube(&source) {
                crate::limits::flight::kept_here("audio");
            }
            return Arc::new(Cache { path, bytes: size.into(), done: AtomicBool::new(true), why: Default::default(), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(true), offline: Default::default(), ..Default::default() });
        }
    }
    // The drive the bank was put on isn't connected: nothing is fetched into it (nor
    // anywhere else instead) until it is back, and the player says so.
    // (Nor while it is being moved: the bank switches under it.)
    if let Some(why) = crate::bank_place::paused_why() {
        return Arc::new(Cache { path, bytes: Default::default(), done: AtomicBool::new(true), why: Mutex::new(why), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), fault: Mutex::new(Some(crate::resilience::Failure::OWN)), ..Default::default() });
    }
    // For the bank alone (fetched ahead, not the song being played): nothing is asked
    // for a song kept out of what plays by itself this session, nor of a service that
    // isn't answering, but as its breaker's trial. Judged here, by whoever asks, before
    // any job is made for it.
    if !playing && !trial {
        let kept = kept_out(&key);
        if kept || provider_of(&source).is_some_and(crate::resilience::down) {
            let provider = provider(service_of(&source));
            let (why, fault) = if kept { ("This song couldn't be played before, so it isn't fetched ahead".to_owned(), crate::resilience::Fault::Gone) } else { (crate::resilience::held_words(provider), crate::resilience::Fault::Held) };
            return Arc::new(Cache { path, bytes: Default::default(), done: AtomicBool::new(true), why: Mutex::new(why), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), fault: Mutex::new(Some(crate::resilience::Failure::of(provider, fault))), ..Default::default() });
        }
    }
    let _ = std::fs::create_dir_all(bank());
    let cache = Arc::new(Cache { path, bytes: Default::default(), done: AtomicBool::new(false), why: Default::default(), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), trial: AtomicBool::new(trial), ..Default::default() });
    if playing {
        promote(&cache, listener);
    }
    active.push((key.clone(), cache.clone()));
    let job = cache.clone();
    // (Whose it is, for the flight recorder: see `limits::flight`.)
    let lane = match crate::limits::tag().lane {
        _ if playing => crate::limits::flight::Lane::Playing,
        crate::limits::flight::Lane::Other => crate::limits::flight::Lane::Next,
        lane => lane,
    };
    let work = move || {
        let empty = || job.bytes.load(Ordering::Relaxed) == 0 && !job.cancel.load(Ordering::Relaxed) && !job.disk.load(Ordering::Relaxed);
        // (A breaker's trial is one try of its service: no other way, no other go, and
        // nothing standing in for it. See `bank_as_trial`.)
        let once = || job.trial.load(Ordering::Relaxed);
        let service = service_of(&source);
        // (The SoundCloud uploads asked for this song, each once: see `download`.)
        let mut sounds = Vec::new();
        // The quick way first, then the thorough one for the few videos that need it.
        // (Nothing is asked of YouTube while it refuses this computer, not even for the
        // listener's own song: straight to another upload, from SoundCloud.)
        // (Nor, for the bank alone, of a service that isn't answering: see `resilience`.
        // The song being played was let through by the player, or is its trial.)
        let unanswering = !job.playing.load(Ordering::Relaxed) && !job.trial.load(Ordering::Relaxed) && provider_of(&source).is_some_and(crate::resilience::down);
        if unanswering {
            *job.why.lock().unwrap() = crate::resilience::held_words(provider(service));
            note_fault(&job, service, crate::resilience::Fault::Held);
        }
        // (That one first while the quick way is being turned away: see `quick`.)
        let thorough_first = from_youtube(&source) && quick::off();
        if empty() && !unanswering && !held_off(&source) && time_for_a_try(&job) {
            let sent = fill_by(&job, &source, true, &mut sounds);
            *job.sent.lock().unwrap() = sent;
        }
        // (SoundCloud's has one way only: the thorough way is YouTube's JavaScript step,
        // so asking again was the same request twice more, over a minute's wait in all.
        // The same goes for SoundCloud's upload fitting a matched song: `sounds`.)
        let one_way = std::ptr::eq(service, &crate::limits::SOUNDCLOUD);
        if empty() && !once() && !thorough_first && !unanswering && !one_way && !held_off(&source) && !gated(&source) && time_for_a_try(&job) {
            crate::trace("audio: quick way gave nothing, trying the thorough way");
            let sent = fill_by(&job, &source, false, &mut sounds);
            *job.sent.lock().unwrap() = sent;
        }
        if empty() && !once() && !unanswering && !one_way && !held_off(&source) && !gated(&source) && time_for_a_try(&job) {
            // YouTube now and then refuses a download outright; another go usually works.
            // (Straight away for the song being played: it is waited for.)
            if !job.playing.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1500));
            }
            if time_for_a_try(&job) {
                let sent = fill_by(&job, &source, false, &mut sounds);
                *job.sent.lock().unwrap() = sent;
            }
        }
        // Out of time for the song being played, with nothing come and nothing said:
        // said as what it is, before the player's own limit cuts it off.
        if empty() && !time_for_a_try(&job) && job.why.lock().unwrap().is_empty() {
            *job.why.lock().unwrap() = format!("{} didn't send this song in time", service.name);
        }
        // While refused the stand-in is SoundCloud's, kept only until YouTube answers
        // (decided now: the refusal may well have lapsed by the time it's here).
        let for_now = refused();
        let stood_in = empty() && !once() && !unanswering && stand_in(&job, &source);
        if stood_in {
            // (Whatever sent it, it is not the song's own upload: no trial's answer.)
            *job.sent.lock().unwrap() = None;
        }
        if stood_in && for_now {
            let _ = crate::config::save(job.path.with_extension("temp"), b"");
            temps(|t| t.insert(key.clone(), false));
        } else if !stood_in && job.bytes.load(Ordering::Relaxed) > 0 {
            // The song's own: a `.temp` left from a stand-in before it must never mark
            // it as one, to be thrown away once YouTube answers.
            unmark_stand_in(&key);
        }
        // Not asked of YouTube, and no other upload to be had (a mix, or any video
        // with no song's name to look for elsewhere): said as what it is.
        if empty() && held_off(&source) && job.why.lock().unwrap().is_empty() {
            *job.why.lock().unwrap() = if one_way { crate::limits::words(service.name, service.minutes()) } else { limited_words() };
            note_fault(&job, service, crate::resilience::Fault::Refused);
        }
        // SoundCloud's own track that sent nothing, and said nothing of why.
        if empty() && one_way && job.why.lock().unwrap().is_empty() {
            *job.why.lock().unwrap() = SOUND_EMPTY.into();
        }
        // (Taken off the list while it cleared out, a fresh one in its place, see
        // `running`: the file is that one's now.)
        let listed = ACTIVE.lock().unwrap().iter().any(|(_, c)| Arc::ptr_eq(c, &job));
        if job.cancel.load(Ordering::Relaxed) {
            crate::trace("audio: skipped past, download stopped");
            if listed {
                let _ = std::fs::remove_file(&job.path);
            }
        } else if job.bytes.load(Ordering::Relaxed) > 0 && !job.whole.load(Ordering::Relaxed) {
            // Cut off partway: what came still plays, but isn't kept as the song, so
            // the next time it is played it comes afresh, whole.
            crate::trace("audio: the download stopped partway; not kept");
        } else if job.bytes.load(Ordering::Relaxed) > 0 {
            // (Listed as the app's before it is marked whole, see `origin`.)
            if let Err(e) = crate::origin::note_file(&job.path) {
                crate::trace(&format!("origin: a banked song wasn't listed ({e})"));
            }
            let _ = crate::config::save(&complete, b"");
            banked(|set| set.insert(key.clone()));
            crate::bank::added(job.bytes.load(Ordering::Relaxed));
            measure(&job.path);
        } else {
            let _ = std::fs::remove_file(&job.path);
        }
        ACTIVE.lock().unwrap().retain(|(_, c)| !Arc::ptr_eq(c, &job));
        job.done.store(true, Ordering::Relaxed);
    };
    crate::limits::in_lane(lane, || crate::pool::spawn(work));
    cache
}

/// Whether noobify may look by itself at what a song here is matched to: in Strict
/// Play-Only, only as it is played.
fn may_look_again(playing: bool) -> bool {
    playing || crate::playfirst::mode() != crate::playfirst::Mode::Strict
}

/// Looks again, behind everything else, at which upload a banked song matched by an
/// older matcher or other search words (kept before `MATCHER` was written, say) would
/// be matched to now. Its audio is played as it is meanwhile: asking cost a search, a
/// second or two, before a song in the bank could start. One that names another
/// upload now is marked (`.stale`) and its new match brought in beside it at once (see
/// `rematch`), not left for the next time the song is wanted: the old match would
/// otherwise play on for several more plays. No answer (offline, say) leaves it alone,
/// to be looked at another time, as does none left of the hour's few for what noobify
/// looks up by itself (see `playfirst`).
fn recheck(key: &str, query: &str, secs: u32, mark: Mark, now: &str) {
    static LOOKING: Mutex<Vec<String>> = Mutex::new(Vec::new());
    {
        let mut looking = LOOKING.lock().unwrap();
        if looking.iter().any(|k| k == key) {
            return;
        }
        looking.push(key.to_owned());
    }
    let (key, query, now) = (key.to_owned(), query.to_owned(), now.to_owned());
    crate::jobs::later(crate::jobs::Pri::Idle, move || {
        // (Not asked while YouTube refuses, or near its limit: looked at another time.)
        // (One chosen by hand is only noted: nothing is asked.)
        let free = || bank().join(&key).with_extension("pick").exists();
        // (Nor when music videos were switched since: as the song next plays, then.)
        if now == looked_up_by(&query) && !refused() && pace() != Pace::Hot && (free() || crate::playfirst::take(crate::playfirst::Lane::Again, &key)) {
            recheck_now(&key, &query, secs, mark, &now);
        }
        LOOKING.lock().unwrap().retain(|k| *k != key);
    });
}

/// `recheck`'s look, made now (its turn behind everything else come, and YouTube
/// neither refusing nor near its limit). A new match found is brought in beside the
/// audio in this same turn (see `rematch_by`).
fn recheck_now(key: &str, query: &str, secs: u32, mark: Mark, now: &str) {
    let base = bank().join(key);
    // (A version chosen by hand meanwhile stays: see `ensure_for`.)
    if base.with_extension("pick").exists() {
        let _ = crate::config::save(base.with_extension("q"), now);
        return;
    }
    let Some(best) = ranked(query, secs, mark, key, false).into_iter().next() else { return };
    let had = std::fs::read_to_string(base.with_extension("id")).ok();
    let other = base.with_extension("ok").exists() && had.as_deref().map(str::trim) != Some(best.as_str());
    if other {
        crate::trace(&format!("audio: {key} would be matched to {best} now; brought in beside it"));
        let _ = crate::config::save(base.with_extension("stale"), b"");
    }
    let _ = crate::config::save(base.with_extension("q"), now);
    if other {
        rematch_by(key, Source::Match(query.to_owned(), secs, key.to_owned(), mark), || true, |job| job());
    }
}

/// Brings in the new match of a song found to be matched to another upload since (a
/// `.stale` beside it: see `recheck`) as YouTube's copy of a stand-in comes (see
/// `swap_in`): beside the audio here, which plays meanwhile, and put in its place in
/// one step once whole. Nothing is thrown away first: a refusal or a lost connection
/// halfway would otherwise leave the song with no audio at all, and a downloaded
/// list one song short until YouTube answered again. Behind everything else, and one of
/// the hour's few (see `playfirst`), unless the listener chose the version by hand.
fn rematch(key: &str, source: Source, playing: bool) {
    let free = || bank().join(key).with_extension("pick").exists();
    let may = || free() || may_look_again(playing) && crate::playfirst::take(crate::playfirst::Lane::Again, key);
    rematch_by(key, source, may, |job| crate::jobs::later(crate::jobs::Pri::Idle, job));
}

/// `rematch`, if it `may` be asked for (looked at last: the new match may be here, or
/// coming), its download handed to `run`: queued behind everything else, or run in the
/// turn already given to it (see `recheck_now`).
fn rematch_by(key: &str, source: Source, may: impl FnOnce() -> bool, run: impl FnOnce(Box<dyn FnOnce() + Send + 'static>)) {
    static COMING: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let base = bank().join(key);
    // Whole already (it came while the song played): in its place now, unless a song is
    // playing from the old file this moment (then as the song next starts).
    if !streaming(key) && swapped(key) {
        let _ = std::fs::remove_file(base.with_extension("stale"));
        return;
    }
    if refused() || base.with_extension("swapok").exists() {
        return;
    }
    {
        let mut coming = COMING.lock().unwrap();
        if coming.iter().any(|k| k == key) || !may() {
            return;
        }
        coming.push(key.to_owned());
    }
    let key = key.to_owned();
    run(Box::new(move || {
        crate::trace(&format!("audio: {key} was matched to another upload since; that one comes in beside it"));
        // (Once in its place, no `.swapok` is left: the new match is the song's now.)
        if matches!(swap_in(source), Brought::Got) && !base.with_extension("swapok").exists() {
            let _ = std::fs::remove_file(base.with_extension("stale"));
        }
        COMING.lock().unwrap().retain(|k| *k != key);
    }));
}

/// The download of this song under way, if there is one. One that was let go of is
/// waited out (it stops within moments), so a fresh one never shares its file.
/// Waited out for at most `CLEARING_MOST`: one let go of in the middle of a step that
/// can't be cut short (a search) clears only once that step ends, and coming back to
/// the song must not wait all that while. Past it, the old one is taken off the list
/// (it finishes on its own, its file thrown away: see `ensure_for`) and a fresh one
/// starts in its place.
fn running(key: &str) -> Option<Arc<Cache>> {
    running_within(key, CLEARING_MOST)
}

/// How long `running` waits for a download let go of to clear out.
const CLEARING_MOST: Duration = Duration::from_secs(3);

fn running_within(key: &str, most: Duration) -> Option<Arc<Cache>> {
    let began = std::time::Instant::now();
    loop {
        let found = ACTIVE.lock().unwrap().iter().find(|(k, _)| k == key).map(|(_, c)| c.clone());
        match found {
            Some(c) if c.cancel.load(Ordering::Relaxed) && began.elapsed() < most => std::thread::sleep(Duration::from_millis(20)),
            Some(c) if c.cancel.load(Ordering::Relaxed) => {
                crate::trace("audio: a download let go of hasn't cleared out yet; a fresh one starts in its place");
                ACTIVE.lock().unwrap().retain(|(_, other)| !Arc::ptr_eq(other, &c));
                return None;
            }
            other => return other,
        }
    }
}

/// Done with a song: if it is still coming and nothing else wants it (not the bank's
/// fetching ahead, nor a song playing it), its download stops. Skipping through a
/// queue would otherwise leave a download running for every song passed, crowding
/// out the one landed on, and enough at once get this computer refused by YouTube.
pub fn let_go(cache: Arc<Cache>) {
    let active = ACTIVE.lock().unwrap();
    // Held by the list of downloads, the download itself and this.
    // (It stays listed until it has cleared out: see `running`.)
    if !cache.done.load(Ordering::Relaxed) && Arc::strong_count(&cache) <= 3 && active.iter().any(|(_, c)| Arc::ptr_eq(c, &cache)) {
        cache.cancel.store(true, Ordering::Relaxed);
        // Stopped now, not at its next word: a yt-dlp still working out the video says
        // nothing for a while, and until it has gone, the song can't be asked for
        // again (see `running`); coming back to it would wait all that while.
        if let Some(child) = cache.proc.lock().unwrap().as_mut() {
            crate::procs::kill(child);
        }
    }
}

/// SoundCloud's upload found to stand in for a song (by its key in the bank), while
/// YouTube limits noobify: what `stand_in` fetches, without searching again.
static STAND_IN_FOR: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Notes that SoundCloud's `uri` is this very song (see `standin`).
pub(crate) fn stands_in_for(track: &Track, uri: &str) {
    let Some(key) = source_for(track, true).map(|s| key_of(&s)) else { return };
    let mut found = STAND_IN_FOR.lock().unwrap();
    found.retain(|(k, _)| *k != key);
    found.push((key, uri.to_owned()));
    let over = found.len().saturating_sub(500);
    found.drain(..over);
}

/// When a song's own video gives nothing (YouTube wants a sign-in for it, or it was
/// taken down), the same song from another upload, found as a Spotify song's would be:
/// another YouTube upload, or SoundCloud's while YouTube is refusing this computer.
/// It is banked as the song's, so it starts at once next time; `.id` says which it was.
/// Whether one stood in.
fn stand_in(job: &Cache, source: &Source) -> bool {
    // What was tried already: the upload itself, or the two best fits of a song matched
    // by search (a Spotify song's, see `download`). One chosen by hand is the
    // listener's: nothing stands in for it unasked (Wrong version? picks another).
    let (mut tried, query, secs, mark): (Vec<String>, &String, u32, Mark) = match source {
        Source::Video(id, Some((query, secs))) => (vec![id.clone()], query, *secs, Mark::Unknown),
        Source::Match(_, _, key, _) if bank().join(clean(key)).with_extension("pick").exists() => return false,
        Source::Match(query, secs, key, mark) => (if refused() { Vec::new() } else { ranked(query, *secs, *mark, key, true).into_iter().take(2).collect() }, query, *secs, *mark),
        _ => return false,
    };
    if job.cancel.load(Ordering::Relaxed) || tried.first().is_some_and(|id| id.starts_with("soundcloud:")) && matches!(source, Source::Video(..)) {
        return false;
    }
    // Nor anything asked for the song already (an upload swapped in, each fit tried),
    // nor an upload YouTube said is gone: each is asked once.
    tried.extend(chosen(&key_of(source)));
    tried.extend(job.asked.lock().unwrap().iter().cloned());
    let fresh = |other: &String| !tried.contains(other) && !gone_now(other);
    // Another YouTube upload of the song first, then SoundCloud's when those won't
    // give it either (or YouTube refuses this computer: not even a search is asked of
    // it then). Two of each at most, so a song that is nowhere costs little.
    let first_why = job.why.lock().unwrap().clone();
    // While YouTube limits noobify, SoundCloud's upload that is the very song stands in
    // (one `standin` found already first, without asking again), else the closest
    // full-length take SoundCloud has, said so; three at most, the next tried when one
    // won't send. Asked at once, never behind the lookups made in the background.
    let limited = refused();
    let mut take = None;
    let first: Vec<String> = if limited {
        STAND_IN_FOR.lock().unwrap().iter().find(|(k, _)| *k == key_of(source)).map(|(_, uri)| uri.clone()).into_iter().collect()
    } else {
        searched(query, secs, mark).into_iter().filter(|other| fresh(other)).take(2).collect()
    };
    let mut asked_sound = false;
    let mut others = first.into_iter();
    let mut asked: Vec<String> = Vec::new();
    loop {
        let other = match others.next() {
            Some(other) => other,
            None if !asked_sound => {
                asked_sound = true;
                let (sounds, many) = if limited {
                    let found = crate::standin::sound_stand_ins_now(&wanted_song(source, query, secs));
                    take = found.take;
                    (found.studio, 3)
                } else {
                    let (artist, title) = query.split_once(" - ").unwrap_or(("", query));
                    (sound_fits(query, artist, title, secs).into_iter().map(|(_, uri)| uri).collect(), 2)
                };
                others = sounds.into_iter().filter(|uri| fresh(uri) && !asked.contains(uri)).take(many).collect::<Vec<_>>().into_iter();
                continue;
            }
            None => break,
        };
        asked.push(other.clone());
        if job.cancel.load(Ordering::Relaxed) {
            return false;
        }
        // (Nothing is asked of a service whose breaker is open, to stand in either.)
        if provider_of(&Source::Video(other.clone(), None)).is_some_and(crate::resilience::down) {
            continue;
        }
        crate::trace(&format!("audio: {} gave nothing; {other} stands in for {query}", tried.first().map_or("YouTube", String::as_str)));
        let other_source = Source::Video(other.clone(), None);
        fill(job, &other_source, true);
        // (The thorough way is YouTube's: SoundCloud's upload is asked once.)
        if job.bytes.load(Ordering::Relaxed) == 0 && !job.cancel.load(Ordering::Relaxed) && !from_sound(&other_source) && !held_off(&other_source) && !gated(&other_source) {
            fill(job, &other_source, false);
        }
        if job.bytes.load(Ordering::Relaxed) > 0 {
            let _ = crate::config::save(bank().join(key_of(source)).with_extension("id"), &other);
            return true;
        }
    }
    // (What the song's own upload said, where it said anything, is the most telling;
    // while YouTube refuses, what SoundCloud said: limiting noobify too, or no copy; or
    // that all it has are other takes of it, the closest of which is offered.)
    if let Some(take) = take.filter(|t| refused() && fresh(&t.uri)) {
        crate::trace(&format!("audio: SoundCloud only has other takes of {query}; {} is offered", take.uri));
        offer_take(&key_of(source), Take { uri: take.uri, title: take.title, uploader: take.uploader });
        *job.why.lock().unwrap() = ONLY_TAKES.into();
        return false;
    }
    *job.why.lock().unwrap() = if refused() && crate::limits::SOUNDCLOUD.limited() {
        format!("{}. {}", crate::limits::words("YouTube", minutes_left()), crate::limits::words("SoundCloud", crate::limits::SOUNDCLOUD.minutes()))
    } else if refused() {
        NO_SOUND_COPY.into()
    } else if first_why.is_empty() {
        "Neither this upload nor any other of the song, on YouTube or SoundCloud, would give it".into()
    } else {
        format!("{first_why}, and no other upload of the song, on YouTube or SoundCloud, would give it")
    };
    false
}

/// Said when SoundCloud has no free copy of the record, only other takes of it: the
/// closest is offered (see `take_offered`), never played by itself.
pub const ONLY_TAKES: &str = concat!("YouTube is limiting ", crate::os::this_pc!(), "; SoundCloud only has edits/remixes for this track");

/// Said of a song that can't play while YouTube limits noobify and SoundCloud has no
/// copy of it that plays (only Go+ previews, or nothing that is the song at all).
pub const NO_SOUND_COPY: &str = "No playable copy found on SoundCloud while YouTube is limited";

/// What a song to stand in for is, from what `source` says of it: "artist - title", as
/// `source_for` put it. (A match's words are the record's own; a video's title may
/// still say "Artist - Song (Official Video)", read as a video's is.)
fn wanted_song(source: &Source, query: &str, secs: u32) -> Track {
    // (An artist's own channel, made by YouTube, is called "Artist - Topic".)
    let query = query.replacen(" - Topic - ", " - ", 1);
    let (artist, name) = query.split_once(" - ").unwrap_or(("", &query));
    let uri = if matches!(source, Source::Match(..)) { "" } else { "youtube:" };
    Track { uri: uri.into(), name: name.to_owned(), artists: artist.to_owned(), duration_ms: secs * 1000, ..Default::default() }
}

/// What the player has to tell the listener of a song that is playing (see `notice`),
/// for the window to say once.
static NOTICES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

pub(crate) fn notice(words: &'static str) {
    let mut all = NOTICES.lock().unwrap();
    if !all.contains(&words) {
        all.push(words);
    }
    #[cfg(feature = "e2e")]
    crate::ratelimit_e2e::noticed(words);
}

/// What there is to tell the listener, once each (see `notice`).
pub fn notices() -> Vec<&'static str> {
    std::mem::take(&mut *NOTICES.lock().unwrap())
}

/// Whether playing `source` asks YouTube, and so may wait on noobify's pace: never for
/// a file on this PC, a SoundCloud upload or a song already in the bank.
fn asks_youtube(source: &Source) -> bool {
    match source {
        Source::File(_) => false,
        Source::Video(id, _) if is_sound(id) => false,
        _ => !in_bank(source),
    }
}

/// Whether this song's audio is all in the bank already.
fn in_bank(source: &Source) -> bool {
    bank().join(key_of(source)).with_extension("ok").exists() && here_now(&key_of(source))
}

/// Every song asked of YouTube, for the tests.
#[cfg(test)]
pub(crate) static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The queue's next songs to fetch ahead (see `ahead`), by key.
static AHEAD: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Fetches the queue's next songs into the bank, in place of the ones asked for
/// before: a song that is no longer coming up (skipped past, or the queue changed) is
/// not fetched after all, and its download stops if it had started. `now` is the song
/// starting, which is kept if it was being fetched ahead.
///
/// In Smart Play-First this may go past background work's twenty an hour, strictly
/// inside the hour's sixty minus the twenty kept for clicks and songs playing; in
/// Strict Play-Only nothing is fetched in advance.
pub fn ahead(now: Option<&Source>, sources: Vec<Source>) {
    *AHEAD.lock().unwrap() = now.into_iter().chain(&sources).map(key_of).collect();
    if crate::playfirst::mode() == crate::playfirst::Mode::Strict {
        return;
    }
    for source in sources {
        bank_ahead(source);
    }
}

/// The song playing is nearly over and this one comes next: fetched now if it isn't
/// here or coming, inside the hour's sixty minus the twenty kept for clicks and songs
/// playing; never in Strict Play-Only. (Said again and again; asked for once.)
pub fn next_up(source: Source) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let key = key_of(&source);
    if crate::playfirst::mode() == crate::playfirst::Mode::Strict || std::mem::replace(&mut *LAST.lock().unwrap(), key.clone()) == key || !asks_youtube(&source) {
        return;
    }
    let mut ahead = AHEAD.lock().unwrap();
    if !ahead.contains(&key) {
        ahead.push(key);
    }
    drop(ahead);
    bank_ahead(source);
}

/// Whether the song with this key is among those wanted ahead now (see `ahead`).
#[cfg(test)]
pub(crate) fn fetched_ahead(key: &str) -> bool {
    AHEAD.lock().unwrap().iter().any(|k| k == key)
}

/// Fetches the next song into the bank for Auto (DJ)'s seam into it (see
/// `player::Engine::auto_prepare`), unless it is fetched ahead already (`ahead`: then
/// nothing more is asked of YouTube for it). It alone: nothing else is fetched. In
/// Smart Play-First this may go past background work's twenty an hour, strictly inside
/// the hour's sixty minus the twenty kept for clicks and songs playing; in Strict
/// Play-Only nothing is fetched in advance.
pub fn prebank(source: Source) {
    if crate::playfirst::mode() == crate::playfirst::Mode::Strict {
        return;
    }
    let key = key_of(&source);
    {
        let mut ahead = AHEAD.lock().unwrap();
        if ahead.contains(&key) {
            return;
        }
        ahead.push(key);
    }
    bank_ahead(source);
}

/// Where the audio of `source` is on this computer, all of it: a file of its own, or
/// its copy in the bank.
pub(crate) fn here_path(source: &Source) -> Option<std::path::PathBuf> {
    match source {
        Source::File(path) => path.exists().then(|| path.clone()),
        _ if is_here(source) => Some(bank().join(format!("{}.audio", key_of(source)))),
        _ => None,
    }
}

/// Takes one of the hour's checks above the reserve kept for songs being played
/// (`CHECKS_KEPT_FOR_SONGS`), and counts it against background work's twenty: Auto DJ
/// and the queue's next songs may go past twenty in Smart mode, never past forty
/// (leaving the last twenty of sixty for clicks and songs whose turn has come).
fn take_ahead(key: &str) -> bool {
    if player_check(CHECKS_KEPT_FOR_SONGS).is_none() {
        return false;
    }
    crate::playfirst::count(key);
    true
}

/// One of the queue's next songs fetched into the bank while it is still wanted there
/// (see `ahead`).
fn bank_ahead(source: Source) {
    {
        let key = key_of(&source);
        let wanted = move || AHEAD.lock().unwrap().contains(&key);
        crate::jobs::fetch(crate::jobs::Pri::Soon, move || {
            if !wanted() {
                return;
            }
            // Skipping through fast, the songs to come wait until the listener settles
            // (the list changes on each skip, and those no longer coming aren't asked).
            // While YouTube refuses this computer nothing is asked of it: SoundCloud's
            // stand-in is got ready instead (see `ensure`), which the pace, YouTube's,
            // has no say in. (Held back on it, the next song had none ready, and started
            // late or not at all.)
            // (A file on this PC, or a song already in the bank, asks YouTube nothing:
            // its pace has no say in them.)
            let asks = asks_youtube(&source);
            for _ in 0..40 {
                if !asks || pace() == Pace::Calm || held_off(&source) || !wanted() || crate::playfirst::mode() == crate::playfirst::Mode::Strict {
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if !wanted() || crate::playfirst::mode() == crate::playfirst::Mode::Strict || (asks && pace() == Pace::Hot && !held_off(&source)) {
                return;
            }
            // (Below: one coming already, for the download line say, is joined, not asked again.)
            // A stand-in kept while YouTube refused: YouTube's is fetched in its place.
            drop_stand_in(&source, false);
            loop {
                if crate::playfirst::mode() == crate::playfirst::Mode::Strict {
                    return;
                }
                if asks && !held_off(&source) && running(&key_of(&source)).is_none() && !take_ahead(&key_of(&source)) {
                    crate::trace("audio: enough got ready for this hour; the next song comes when its turn arrives");
                    return;
                }
                let cache = ensure(source.clone());
                let mut first = None;
                while !cache.done.load(Ordering::Relaxed) && wanted() {
                    let here = cache.bytes.load(Ordering::Relaxed);
                    let since = *first.get_or_insert_with(|| (std::time::Instant::now(), here));
                    if here == 0 {
                        first = None;
                    }
                    if background_gated() && crate::jobs::foreground_loading() && !cache.playing.load(Ordering::Relaxed) && drops_for_a_click(here, since.0.elapsed()) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                // A song was clicked while this one was still being worked out, or had
                // barely begun on a slow line: dropped for it, and begun again once that
                // one is well on its way.
                let again = !cache.done.load(Ordering::Relaxed) && wanted();
                let_go(cache);
                if !again {
                    return;
                }
                crate::jobs::wait_turn(crate::jobs::Pri::Soon);
                let began = std::time::Instant::now();
                while wanted() && line_taken() && began.elapsed() < BACKGROUND_PATIENCE {
                    std::thread::sleep(Duration::from_millis(100));
                }
                if !wanted() {
                    return;
                }
            }
        });
    }
}

/// Wants these in the bank: they come in by themselves, gently, behind what the
/// listener is waiting for (see `downloads`). `Soon` ahead of the rest (a page
/// downloaded just now, a song just liked), `Idle` after them.
pub fn preload(pri: crate::jobs::Pri, sources: Vec<Source>) {
    crate::downloads::want(pri == crate::jobs::Pri::Soon, sources);
}

/// How a song wanted in the bank came out (see `bring`).
pub enum Brought {
    /// It was here already.
    Here,
    /// It came in.
    Got,
    /// It couldn't be had, for this reason: nothing it came from would give it.
    Failed(String),
    /// Not asked for, or not had, for what is no fault of the song's: YouTube limiting
    /// noobify, the internet gone, the drive full. It waits.
    Waiting,
    /// Let go of partway (another version was picked, or it took far too long).
    Stopped,
}

/// The longest a song wanted in the bank is waited for. Every way it comes is cut off
/// long before this when it stops sending (see `fill`); this is only so that nothing,
/// ever, keeps the songs after it waiting.
const LONGEST: Duration = Duration::from_secs(20 * 60);

/// Fetches one song wanted in the bank, from YouTube or, when YouTube's uploads won't
/// give it, another upload or SoundCloud's (see `ensure`), and says how that went.
///
/// While YouTube limits noobify nothing is asked of it: a song that would come from it
/// is had from SoundCloud only where its upload there is plainly the release itself
/// (see `standin::same_release`), kept as a stand-in until YouTube's copy takes its
/// place (`swap_in`); else it waits. A download under way when the limit starts is let
/// go of, what had come thrown away, and nothing noted against the song.
pub fn bring(source: Source) -> Brought {
    static NEVER: AtomicBool = AtomicBool::new(false);
    bring_cancellable(source, &NEVER)
}

/// Like `bring`, but also stops cleanly if `cancel` is set while waiting for the audio
/// to arrive (e.g. a playlist folder export cancelled by the listener).
pub fn bring_cancellable(source: Source, cancel: &AtomicBool) -> Brought {
    if cancel.load(Ordering::Relaxed) {
        return Brought::Stopped;
    }
    let key = key_of(&source);
    if is_stand_in(&key) {
        keep_stand_in(&key);
        return if refused() { Brought::Here } else { swap_in(source) };
    }
    if is_here(&source) {
        return Brought::Here;
    }
    let youtube = from_youtube(&source);
    let limited = youtube && refused();
    if limited && !can_stand_in(&source) || held_off(&source) && !limited {
        return Brought::Waiting;
    }
    // Never fills the drive: a download stops at what's left for everything else.
    if crate::bank_place::paused_why().is_none() && !bank_has_room() {
        crate::bank::STOPPED.store(true, Ordering::Relaxed);
        return Brought::Waiting;
    }
    let cache = ensure(source);
    let begun = std::time::Instant::now();
    while !cache.done.load(Ordering::Relaxed) {
        if cancel.load(Ordering::Relaxed) {
            let_go(cache);
            return Brought::Stopped;
        }
        // Paused by the listener: let go of at once (a song playing that wants it
        // keeps it coming), and asked for again on resuming.
        if crate::downloads::paused() {
            let_go(cache);
            return Brought::Stopped;
        }
        // YouTube started limiting noobify meanwhile: let go of the same way, and the
        // song waits, as it is no fault of its own.
        if youtube && !limited && refused() {
            crate::trace(&format!("audio: {key} let go of; YouTube is limiting noobify"));
            let_go(cache);
            return Brought::Waiting;
        }
        if begun.elapsed() > LONGEST {
            crate::trace(&format!("audio: {key} took over {} min to come; let go of", LONGEST.as_secs() / 60));
            // (Stopped only if nothing else, a song playing, wants it.)
            let_go(cache);
            return Brought::Stopped;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if own_audio(&key) {
        return Brought::Got;
    }
    if is_stand_in(&key) {
        keep_stand_in(&key);
        return Brought::Got;
    }
    if cache.cancel.load(Ordering::Relaxed) {
        return Brought::Stopped;
    }
    // (Decided now: YouTube may have started refusing, or the internet gone, partway.)
    if refused() || !crate::net::up() || cache.offline.load(Ordering::Relaxed) {
        return Brought::Waiting;
    }
    let why = cache.why.lock().unwrap().clone();
    Brought::Failed(if why.is_empty() { format!("Nothing came from {} for this song", if youtube { "YouTube" } else { "SoundCloud" }) } else { why })
}

/// Whether a song's audio is asked of YouTube (not SoundCloud's own track).
pub(crate) fn from_youtube(source: &Source) -> bool {
    !matches!(source, Source::File(_)) && std::ptr::eq(service_of(source), &crate::limits::YOUTUBE_MEDIA)
}

/// Whether a song can have a stand-in looked for on SoundCloud while YouTube limits
/// noobify: it says which song it is, and SoundCloud is answering.
pub(crate) fn can_stand_in(source: &Source) -> bool {
    let named = match source {
        Source::Video(id, Some(_)) => !id.starts_with("soundcloud:"),
        // (One whose version was picked by hand is the listener's: nothing stands in.)
        Source::Match(_, _, key, _) => !bank().join(clean(key)).with_extension("pick").exists(),
        _ => false,
    };
    named && !crate::limits::SOUNDCLOUD.limited()
}

/// Whether this song's own audio is in the bank, and isn't marked to be matched
/// afresh (see `recheck`).
pub(crate) fn is_here(source: &Source) -> bool {
    let key = key_of(source);
    own_audio(&key) && !bank().join(format!("{key}.stale")).exists()
}

/// The song playing, by key.
pub(crate) fn playing_key() -> Option<String> {
    PLAYING.lock().unwrap().clone()
}

/// A song wanted in the bank, in words: its artist and title where known.
pub(crate) fn words(source: &Source) -> String {
    match source {
        Source::Video(_, Some((query, _))) | Source::Match(query, ..) => query.clone(),
        Source::Video(id, None) => id.clone(),
        Source::File(path) => path.to_string_lossy().into_owned(),
    }
}

/// Whether what yt-dlp said means this PC couldn't reach the internet at all.
fn offline_error(said: &str) -> bool {
    crate::net::offline_words(said)
}

/// How long yt-dlp has to send the first of a song before it is stopped and the next
/// way tried: the quick way answers in about 2.5 s, the thorough one in about 8.5 s.
#[cfg(not(test))]
const FIRST_BYTES: [Duration; 2] = [Duration::from_secs(15), Duration::from_secs(25)];
#[cfg(test)]
const FIRST_BYTES: [Duration; 2] = [Duration::from_millis(1500), Duration::from_millis(1500)];
/// How long a download under way may send nothing more before it is taken as stalled.
#[cfg(not(test))]
const STALLED: Duration = Duration::from_secs(20);
#[cfg(test)]
const STALLED: Duration = Duration::from_millis(1500);

/// In tests, a command line run in place of yt-dlp's download (see `fill`'s tests).
#[cfg(test)]
pub(crate) static FAKE_DOWNLOAD: Mutex<Option<String>> = Mutex::new(None);

/// In tests, the fake download for each page (any page whose address holds the words
/// given), ahead of `FAKE_DOWNLOAD`; and each page so asked for, in order.
#[cfg(test)]
pub(crate) static FAKE_PAGES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
#[cfg(test)]
pub(crate) static FAKE_ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A fake download for a trial's tests, the same line for `sh` and `cmd`: its steps
/// ("wait 2": two seconds) joined so each waits for the one before.
#[cfg(test)]
pub(crate) fn slowly(steps: &[&str]) -> String {
    let step = |step: &&str| match step.strip_prefix("wait ") {
        Some(secs) if cfg!(windows) => format!("ping -n {} 127.0.0.1 >nul", secs.parse::<u32>().unwrap() + 1),
        Some(secs) => format!("sleep {secs}"),
        None => (*step).to_owned(),
    };
    steps.iter().map(step).collect::<Vec<_>>().join(" && ")
}

/// In tests, the guard's waits (`FIRST_BYTES`, `STALLED`) for the fake download, in
/// place of the usual: a test that is about the guard not stopping a download gives it
/// longer than a busy PC can take to start one, so its answer never hangs on how long
/// that took (see `fill`'s tests).
#[cfg(test)]
pub(crate) static GUARD_WAITS: Mutex<Option<(Duration, Duration)>> = Mutex::new(None);

/// How long the guard waits for the first bytes, and for more once some came.
fn guard_waits(quick: bool) -> (Duration, Duration) {
    #[cfg(test)]
    if let Some(waits) = *GUARD_WAITS.lock().unwrap() {
        return waits;
    }
    (FIRST_BYTES[usize::from(!quick)], STALLED)
}

/// How long a download only the bank wants waits for its place (see
/// `jobs::background_slot`) before it starts anyway, a song left loading meanwhile:
/// the player gives up on that one at its limit.
const BACKGROUND_PATIENCE: Duration = Duration::from_secs(60);

/// Whether downloads only the bank wants wait for their place (see `fill_by`). Not in
/// unit tests, whose downloads all run side by side, unless a test asks for it.
static BACKGROUND_GATE: AtomicBool = AtomicBool::new(!cfg!(test));

fn background_gated() -> bool {
    BACKGROUND_GATE.load(Ordering::Relaxed)
}

/// The longest a download only the bank wants makes room for a song being played:
/// held much longer, the service would hang up on it.
const GIVES_WAY_MOST: Duration = Duration::from_secs(20);
/// How much of the song being played is to be here before others go on beside it:
/// about a minute of it.
const HEAD_START: u64 = 1024 * 1024;

/// Whether the line is the song being played's alone: it is getting ready to be heard,
/// or only a little of it is here yet.
fn line_taken() -> bool {
    crate::jobs::foreground_loading() || ACTIVE.lock().unwrap().iter().any(|(_, c)| c.playing.load(Ordering::Relaxed) && !c.done.load(Ordering::Relaxed) && !c.cancel.load(Ordering::Relaxed) && c.bytes.load(Ordering::Relaxed) < HEAD_START)
}

/// Whether a song got ready for the queue is dropped for one clicked, `here` of it come
/// in `took`, rather than only held back (`give_way`). What is under way between its
/// sender and here still arrives when nothing reads it, a few hundred KB: nothing on a
/// quick line, seconds on a slow one. One with much of it here is kept all the same.
fn drops_for_a_click(here: u64, took: Duration) -> bool {
    const SLOW: f64 = 200.0 * 1024.0;
    here == 0 || here < HEAD_START && (here as f64) < SLOW * took.as_secs_f64().max(0.5)
}

/// Called between two reads of a download: one only the bank wants reads no further
/// while a song being played needs the line, so its sender waits too. `held` says so
/// meanwhile, for what watches over it.
fn give_way(cache: &Cache, held: &AtomicBool) {
    let began = std::time::Instant::now();
    while background_gated() && !cache.playing.load(Ordering::Relaxed) && !cache.cancel.load(Ordering::Relaxed) && began.elapsed() < GIVES_WAY_MOST && line_taken() {
        held.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(50));
    }
    held.store(false, Ordering::Relaxed);
}

/// How often what watches over a download looks: a download that ends, or is let go of,
/// is over only once its watcher has seen it.
const WATCHES: Duration = Duration::from_millis(25);

fn fill(cache: &Cache, source: &Source, quick: bool) {
    fill_by(cache, source, quick, &mut Vec::new());
}

/// Said of a song that came but couldn't be written into the bank.
pub const WONT_WRITE: &str = "This song couldn't be saved to the song bank: its drive is full or can't be written to";

/// What came for `cache` couldn't be written into the bank: said so, as this PC's
/// doing (see `Cache::disk`), whatever is said of the service after.
fn wont_write(cache: &Cache) {
    cache.disk.store(true, Ordering::Relaxed);
    *cache.why.lock().unwrap() = WONT_WRITE.into();
    *cache.fault.lock().unwrap() = Some(crate::resilience::Failure::OWN);
}

/// In tests, the bank's drive taking nothing more for the song whose file's name
/// holds these words (see `fill_by`).
#[cfg(test)]
pub(crate) static FAKE_DISK_FULL: Mutex<Option<String>> = Mutex::new(None);

fn disk_refuses(_path: &std::path::Path) -> bool {
    #[cfg(test)]
    return FAKE_DISK_FULL.lock().unwrap().as_ref().is_some_and(|words| _path.to_string_lossy().contains(words.as_str()));
    #[cfg(not(test))]
    false
}

#[cfg(test)]
thread_local! {
    /// In tests, the bank having no room for another song, for the test's own thread
    /// (see `bank_has_room`).
    pub(crate) static FAKE_NO_ROOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether a song can be fetched into the bank now: its drive is there, it isn't
/// being moved, and what is left on it is more than is kept for everything else.
/// Asked before anything is asked of a service for the bank (`bring_cancellable`,
/// `player::Engine::trial_ahead`): a download that can't be kept costs a request, and
/// a trial one of the hour's checks, for nothing.
pub(crate) fn bank_has_room() -> bool {
    #[cfg(test)]
    if FAKE_NO_ROOM.with(|no| no.get()) {
        return false;
    }
    crate::bank_place::paused_why().is_none() && !crate::bank::free().is_some_and(|f| f < crate::bank::reserve() + 200_000_000)
}

/// A song's file in the bank as it is written: made with its first bytes, and no sooner.
/// A download still searching (which can't be cut short) has nothing open: on Windows
/// a file deleted while open keeps its name until it is closed, and the version chosen
/// in its place couldn't make its own.
struct Sound<'a> {
    of: &'a Cache,
    file: Option<std::fs::File>,
}

impl<'a> Sound<'a> {
    fn new(of: &'a Cache) -> Self {
        Self { of, file: None }
    }
}

impl std::io::Write for Sound<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let file = match &mut self.file {
            Some(file) => file,
            // (Let go of: the file is another download's by now.)
            None if self.of.cancel.load(Ordering::Relaxed) => return Err(std::io::ErrorKind::BrokenPipe.into()),
            none => none.insert(std::fs::File::create(&self.of.path)?),
        };
        file.write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.as_mut().map_or(Ok(()), std::io::Write::flush)
    }
}

/// `fill`. `sounds`: the SoundCloud uploads asked for this song already (see
/// `download`). The service that sent the song, if it came.
fn fill_by(cache: &Cache, source: &Source, quick: bool, sounds: &mut Vec<String>) -> Option<&'static crate::limits::Limiter> {
    use std::io::Write;
    if cache.cancel.load(Ordering::Relaxed) {
        return None;
    }
    // (Nowhere to write it: said before a service is asked for it.)
    if !cache.path.parent().is_some_and(|dir| dir.is_dir()) {
        wont_write(cache);
        return None;
    }
    let mut file = Sound::new(cache);
    crate::trace(&format!("audio: asking {}", service_of(source).name));
    // (The e2e rate-limit stress test's own songs, as its services would send them.)
    #[cfg(feature = "e2e")]
    if let Some(sent) = crate::ratelimit_e2e::fill(source, &mut file, &cache.bytes) {
        cache.whole.store(sent.is_some(), Ordering::Relaxed);
        return sent;
    }
    #[cfg(test)]
    ASKED.lock().unwrap().push(key_of(source));
    // Where its sound is known already (see `playfirst`): read from there at once.
    if quick && !cache.trial.load(Ordering::Relaxed) {
        if let Some(sent) = address::fetch(cache, source, &mut file) {
            return Some(sent);
        }
        if cache.disk.load(Ordering::Relaxed) {
            return None;
        }
    }
    // (The thorough way in place of a quick one that is being turned away.)
    let quick = quick && !(from_youtube(source) && (quick::off() || cache.quick_refused.load(Ordering::Relaxed)));
    let mut from = None;
    // (The fit asked the first time round: see `download`.)
    let mut first: Option<String> = None;
    // (Each go once; a SoundCloud go whose pieces wouldn't come, once more: `again`.)
    let (mut goes, mut again, mut asked_again) = ([true, false].into_iter(), None, false);
    while let Some(strict) = again.take().or_else(|| goes.next()) {
        if cache.cancel.load(Ordering::Relaxed) {
            return None;
        }
        // A download only the bank wants starts no yt-dlp while a song is getting ready
        // to be heard, and only a few run at once (see `jobs::background_slot`). The
        // song being played never waits here, nor one it joined meanwhile.
        // (Nor a breaker's trial: it is the song heard next, and its token is held.)
        let _slot = match background_gated() && !cache.playing.load(Ordering::Relaxed) && !cache.trial.load(Ordering::Relaxed) {
            true => {
                let slot = crate::jobs::background_slot(&|| cache.cancel.load(Ordering::Relaxed) || cache.playing.load(Ordering::Relaxed), BACKGROUND_PATIENCE);
                if cache.cancel.load(Ordering::Relaxed) {
                    return None;
                }
                slot
            }
            false => None,
        };
        // (No try for the song being played that couldn't end before it is given up on.)
        if !time_for_a_try(cache) {
            break;
        }
        let id_note = (cache.path.extension().is_some_and(|x| x == "swap")).then(|| cache.path.with_extension("swapid"));
        let (mut child, pass, of, asked) = match download(source, strict, quick, id_note.as_deref(), sounds, first.as_deref(), &|| cache.cancel.load(Ordering::Relaxed)) {
            Ok(got) => got,
            // (SoundCloud's upload, not asked again or not asked now: the next best fit.)
            Err(NotAsked::Passed) if strict => continue,
            Err(NotAsked::Passed) => break,
            Err(NotAsked::Why(why)) => {
                // (Offline, said so: the song isn't at fault, see `net`.)
                if !crate::net::up() {
                    cache.offline.store(true, Ordering::Relaxed);
                    let mut was = cache.why.lock().unwrap();
                    if was.is_empty() {
                        *was = why;
                    }
                }
                break;
            }
        };
        // The service asked this time: the song's own, or SoundCloud for its upload
        // fitting a song matched by search. What follows is said of it, and held
        // against it alone.
        let (service, sound) = (of.name, std::ptr::eq(of, &crate::limits::SOUNDCLOUD));
        from = Some(of);
        if strict {
            first = asked.clone();
        }
        if let Some(upload) = asked.as_ref() {
            let mut all = cache.asked.lock().unwrap();
            if !all.contains(upload) {
                all.push(upload.clone());
            }
        }
        let Some(mut out) = child.stdout.take() else { break };
        // What it has to say for itself, read alongside so it never blocks on a full pipe.
        // (Waited for only a moment once it's done: anything it started may keep the
        // pipe open after it has gone.)
        let said = child.stderr.take().map(|mut err| {
            let (tx, rx) = std::sync::mpsc::channel();
            crate::pool::spawn(move || {
                // (Not always UTF-8: Windows consoles have their own encodings.)
                let text = crate::procs::read_most(&mut err, 1 << 20);
                let _ = tx.send(String::from_utf8_lossy(&text).into_owned());
            });
            rx
        });
        *cache.proc.lock().unwrap() = Some(child);
        let stop = || {
            if let Some(child) = cache.proc.lock().unwrap().as_mut() {
                crate::procs::kill(child);
            }
        };
        // (Let go of as it started: there was none noted down yet for `let_go` to end.)
        if cache.cancel.load(Ordering::Relaxed) {
            stop();
        }
        let (over, cut) = (AtomicBool::new(false), AtomicBool::new(false));
        // Reading held back for a song being played (see `give_way`).
        let held = AtomicBool::new(false);
        let ended = crate::pool::scope(|scope| {
            // Stands guard: a yt-dlp that sends nothing in time, or stops sending partway,
            // is stopped, rather than waited on for good (YouTube now and then holds a
            // download open without sending anything).
            scope.spawn(|| {
                let (first, stalled) = guard_waits(quick);
                // (For the song being played, no longer than it has left: see `time_left`.)
                let first = time_left(cache).map_or(first, |left| first.min(left));
                let (mut seen, mut since) = (cache.bytes.load(Ordering::Relaxed), std::time::Instant::now());
                while !over.load(Ordering::Relaxed) {
                    std::thread::sleep(WATCHES);
                    let now = cache.bytes.load(Ordering::Relaxed);
                    if now != seen || held.load(Ordering::Relaxed) {
                        (seen, since) = (now, std::time::Instant::now());
                    }
                    if since.elapsed() > if now == 0 { first } else { stalled } {
                        crate::trace(&format!("audio: yt-dlp sent nothing for {} s; stopped", since.elapsed().as_secs()));
                        cut.store(true, Ordering::Relaxed);
                        stop();
                        return;
                    }
                    // This PC went offline (see `net`): nothing more is coming. What came
                    // plays, and the rest waits for the internet: no song's failure.
                    if !crate::net::up() && since.elapsed() > Duration::from_secs(2) {
                        crate::trace("audio: offline; the download waits for the internet");
                        cache.offline.store(true, Ordering::Relaxed);
                        cut.store(true, Ordering::Relaxed);
                        stop();
                        return;
                    }
                }
            });
            let mut chunk = [0u8; 32 * 1024];
            loop {
                match out.read(&mut chunk) {
                    Ok(n) if n > 0 && !cache.cancel.load(Ordering::Relaxed) => {
                        // (The bank's drive full or gone: stopped, and said as this
                        // PC's doing. The service sent what it was asked for.)
                        if disk_refuses(&cache.path) || file.write_all(&chunk[..n]).is_err() {
                            wont_write(cache);
                            break;
                        }
                        let _ = file.flush();
                        if cache.bytes.fetch_add(n as u64, Ordering::Relaxed) == 0 {
                            crate::trace("audio: first bytes arrived");
                        }
                        give_way(cache, &held);
                    }
                    _ => break,
                }
            }
            if cache.cancel.load(Ordering::Relaxed) || cache.disk.load(Ordering::Relaxed) {
                stop();
            }
            // Its end: whether it finished its work (the song came whole) or stopped
            // short. (Waited for under the same guard, should it hang on its way out.)
            let ended = loop {
                match cache.proc.lock().unwrap().as_mut().map(|c| c.try_wait()) {
                    Some(Ok(None)) => {}
                    Some(Ok(Some(status))) => break status.success(),
                    _ => break false,
                }
                std::thread::sleep(Duration::from_millis(30));
            };
            over.store(true, Ordering::Relaxed);
            ended
        });
        if let Some(mut child) = cache.proc.lock().unwrap().take() {
            crate::procs::kill(&mut child);
            let _ = child.wait();
        }
        if ended && !cut.load(Ordering::Relaxed) && !cache.cancel.load(Ordering::Relaxed) && !cache.disk.load(Ordering::Relaxed) && cache.bytes.load(Ordering::Relaxed) > 0 {
            cache.whole.store(true, Ordering::Relaxed);
            if quick && !sound {
                quick::succeeded();
            }
            if !sound {
                crate::limits::flight::came(crate::limits::flight::Outcome::Came);
            }
        }
        if cache.disk.load(Ordering::Relaxed) {
            break;
        }
        let said = said.and_then(|rx| rx.recv_timeout(Duration::from_secs(2)).ok()).unwrap_or_default();
        if cut.load(Ordering::Relaxed) && cache.bytes.load(Ordering::Relaxed) == 0 && cache.why.lock().unwrap().is_empty() && !cache.disk.load(Ordering::Relaxed) {
            *cache.why.lock().unwrap() = format!("{service} didn't send this song in time");
            note_fault(cache, of, if cache.offline.load(Ordering::Relaxed) { crate::resilience::Fault::Offline } else { crate::resilience::Fault::Passing });
        }
        let asked_upload = asked.clone();
        let mut quick_forbidden = false;
        if cache.bytes.load(Ordering::Relaxed) == 0 {
            // Every error line it said, not its last alone: the last often says only
            // that it gave up, and the one before why.
            let lines = error_lines(&said);
            if let Some((fault, telling)) = judged(&lines, sound) {
                let error = *lines.last().unwrap_or(&telling);
                note_fault(cache, of, fault);
                if !sound {
                    use crate::limits::flight::{Outcome, came};
                    came(if quick::forbidden(&lines) { Outcome::Forbidden } else { Outcome::Failed });
                }
                if quick && !sound && quick::forbidden(&lines) {
                    quick_forbidden = true;
                    quick::turned_away();
                }
                // One line of it kept on this PC: the service, what was asked of it, and
                // what it said (see `plain`).
                let kept = format!("{service} {}: {}", asked_upload.as_deref().unwrap_or("a search"), lines.iter().map(|l| plain(l)).collect::<Vec<_>>().join(" | "));
                crate::trace(&format!("audio: {kept}"));
                let _ = crate::config::save(config::dir().join("last-failure.txt"), &kept);
                if let (Source::Video(id, _) | Source::Match(id, ..), true) = (source, !sound && error.contains("[youtube]")) {
                    // Gone for this computer (taken down, private, an age check, blocked here,
                    // for members): not asked again this session, the next fit or another
                    // upload in its place (see `download`, `gated`). Only the upload asked
                    // is: YouTube said nothing of the one a listener swapped it for, nor
                    // is a match's own id (the words searched) a video's.
                    if gone_for_good(error) {
                        if let Some(asked) = asked {
                            mark_gone(&asked);
                        }
                    }
                    saw_error(&pass, id, error);
                } else if matches!(if sound { refused_in(&lines) } else { refusal_of(error) }, Some(crate::limits::Why::TooMany)) {
                    // (SoundCloud's, by its own pass: its gate closes, never YouTube's.
                    // Said of one of its pieces too: see `refused_in`.)
                    pass.refused(None);
                }
                // A SoundCloud track that turned out to be locked is not put forward again.
                if let (Source::Video(id, _), true) = (source, error.contains("DRM") || error.contains("Requested format")) {
                    if let Some(id) = id.strip_prefix("soundcloud:") {
                        note_sound(&[(id.to_owned(), false)]);
                    }
                }
                if offline_error(error) {
                    cache.offline.store(true, Ordering::Relaxed);
                    crate::net::failed(service, crate::net::Failure::Unreachable);
                }
                // (Said offline only when `net` says so: a service that can't be reached
                // from a PC that is online is the service not answering.)
                *cache.why.lock().unwrap() = if offline_error(error) && crate::net::up() {
                    format!("{service} couldn't be reached")
                } else if fault == crate::resilience::Fault::Passing && sound && pieces_failed(&lines) {
                    SOUND_PIECES_FAILED.into()
                } else {
                    reason_for(telling, sound)
                };
                // Its pieces wouldn't come, and none of it did: asked once more after a
                // moment, the playlist fetched afresh (its addresses are signed, and
                // go stale). Never after a limit, which asking again only keeps going;
                // and one failure to the breakers however it ends (see `note_fault`).
                cache.again.store(fault == crate::resilience::Fault::Passing && sound && pieces_failed(&lines), Ordering::Relaxed);
            }
            // (A breaker's trial is asked once: see `Cache::trial`.)
            if cache.again.swap(false, Ordering::Relaxed) && !asked_again && !cache.trial.load(Ordering::Relaxed) && !cache.cancel.load(Ordering::Relaxed) && !held_off(source) && time_for_a_try(cache) {
                asked_again = true;
                crate::trace("audio: SoundCloud's pieces wouldn't come; asked once more with a fresh playlist");
                if let Some(upload) = asked_upload.as_ref() {
                    sounds.retain(|s| s != upload);
                }
                std::thread::sleep(again_pause());
                again = Some(strict);
                continue;
            }
            if held_off(source) {
                break;
            }
        }
        // (Forbidden the quick way: the same upload the thorough way next, not another one.)
        if quick && (quick_forbidden || quick::off()) && cache.bytes.load(Ordering::Relaxed) == 0 {
            break;
        }
        // Nothing of the right length was found: take the top result instead.
        let retry = second_go(strict, matches!(source, Source::Match(..)), cache.bytes.load(Ordering::Relaxed) > 0, chosen(&key_of(source)).is_some());
        if !retry || cache.trial.load(Ordering::Relaxed) {
            break;
        }
    }
    from.filter(|_| cache.bytes.load(Ordering::Relaxed) > 0)
}

/// Whether a file is MP4 in pieces (its header declares fragments, `mvex`, or they
/// have begun, `moof`), as SoundCloud's audio is. Read from the file's own start, which
/// is there before any note about where it came from.
fn fragmented(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = Vec::with_capacity(64 * 1024);
    let read = std::fs::File::open(path).and_then(|f| f.take(64 * 1024).read_to_end(&mut head));
    read.is_ok() && head.get(4..8) == Some(b"ftyp") && head.windows(4).any(|w| w == b"mvex" || w == b"moof")
}

#[cfg(test)]
mod pace_tests {
    /// Home checking 200 videos, and searches, leave the pace calm: only songs being
    /// started make it busy, and stop music videos and captions when hot.
    #[test]
    fn only_songs_started_set_the_pace() {
        for _ in 0..200 {
            super::asked("music");
        }
        for _ in 0..30 {
            super::asked("api");
            super::asked("kind");
            // (yt-dlp's searches and lists, as `dump` counts them: lookups.)
            super::asked("search");
        }
        assert_eq!(super::pace(), super::Pace::Calm);
        for _ in 0..23 {
            super::asked("page");
            super::asked("audio");
        }
        assert_eq!(super::pace(), super::Pace::Hot);
    }

    /// A link opened asks for one video's page (part of starting a song), or, for a
    /// list, a lookup as a search is.
    #[test]
    fn a_link_is_asked_as_a_page_or_a_list() {
        use super::link_kind;
        assert_eq!(link_kind("https://www.youtube.com/watch?v=jzOVuUQxuWE"), "page");
        assert_eq!(link_kind("https://youtu.be/jzOVuUQxuWE"), "page");
        assert_eq!(link_kind("https://www.youtube.com/playlist?list=PL123"), "search");
        assert_eq!(link_kind("https://www.youtube.com/watch?v=jzOVuUQxuWE&list=RDjzOVuUQxuWE"), "search");
        assert_eq!(link_kind("https://www.youtube.com/@SomeArtist"), "search");
    }

    /// Lookups have a pace of their own, well above what listening comes to.
    #[test]
    fn lookups_set_a_pace_of_their_own() {
        use super::{Pace, lookup_pace_of};
        assert_eq!([lookup_pace_of(0), lookup_pace_of(60), lookup_pace_of(119)], [Pace::Calm; 3]);
        assert_eq!([lookup_pace_of(120), lookup_pace_of(199), lookup_pace_of(200)], [Pace::Busy, Pace::Busy, Pace::Hot]);
    }
}

#[cfg(test)]
mod fragmented_tests {
    /// SoundCloud's MP4 in pieces is told apart from a whole MP4 and from WebM by its
    /// first bytes alone (an MP4 in pieces waited for ever unless read as a stream).
    #[test]
    fn mp4_in_pieces_is_known_by_its_first_bytes() {
        let dir = std::env::temp_dir().join(format!("nb-frag-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let p = dir.join(name);
            std::fs::write(&p, bytes).unwrap();
            p
        };
        let ftyp = b"\0\0\0\x1cftypiso5\0\0\x02\0iso5iso6mp41";
        let pieces = file("pieces", &[&ftyp[..], b"\0\0\x03\x37moov....mvex...."].concat());
        let whole = file("whole", &[&ftyp[..], b"\0\0\x03\x37moov....trak....mdat"].concat());
        let webm = file("webm", b"\x1a\x45\xdf\xa3....moof is only words here");
        assert!(super::fragmented(&pieces));
        assert!(!super::fragmented(&whole));
        assert!(!super::fragmented(&webm));
        assert!(!super::fragmented(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// ffmpeg decoding the cached file to raw samples from `from_ms`. While the file is
/// still growing, `following` makes it wait for more data instead of stopping.
fn decoder(path: &std::path::Path, from_ms: u32, following: bool, rate: u32) -> Result<Child, String> {
    #[cfg(test)]
    if HUNG_DECODER.with(std::cell::Cell::get) {
        // Single-process silent hanger (writes 0 bytes for 30 s, dies immediately on kill).
        return tool("ffmpeg")
            .args(["-loglevel", "quiet", "-re", "-f", "lavfi", "-i", "anullsrc=r=48000", "-t", "30", "-f", "null", "-"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| concat!("Playing a song needs ffmpeg, which was not found on ", crate::os::this_pc!()).to_owned());
    }
    let at = format!("{:.3}", from_ms as f64 / 1000.0);
    let mut cmd = tool("ffmpeg");
    cmd.args(["-loglevel", "error"]);
    if following {
        cmd.args(["-follow", "1"]);
        // SoundCloud's audio comes in pieces (fragmented MP4). ffmpeg looks for such a
        // file's index at its end, which a file that is still growing never reaches, so
        // it would wait for ever; read as a plain stream it starts at once.
        // Told by the file itself: a song standing in from SoundCloud while YouTube
        // refuses starts playing before its note (`.id`) is written, and waited for ever.
        if fragmented(path) {
            cmd.args(["-seekable", "0"]);
        }
    }
    cmd.args(["-ss", &at, "-i"]).arg(path);
    // Straight to the speakers' own rate, so the sound is resampled once at most (and
    // not at all for the usual 48 kHz audio on 48 kHz speakers), with the high-quality
    // SoX resampler when this ffmpeg has it.
    static SOXR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let soxr = *SOXR.get_or_init(|| tool("ffmpeg").args(["-hide_banner", "-buildconf"]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--enable-libsoxr")));
    // Without soxr, ffmpeg's own at its careful settings (a longer filter, finer
    // steps, the pass band out to 21.7 kHz) rather than its quick defaults.
    let resample = if soxr { format!("aresample={rate}:resampler=soxr:precision=28") } else { format!("aresample={rate}:filter_size=128:phase_shift=14:cutoff=0.985") };
    let level = levelling();
    if level != crate::config::Level::Off {
        // Every song at the same perceived loudness (`NORMAL` or `LOUDNESS`). A song is turned up
        // or down as a whole, which leaves its own louds and quiets as they were made.
        // One not measured yet (its first play, while it arrives) gets what most
        // songs need, and the exact amount from then on. (This used ffmpeg's loudnorm,
        // which levels as it goes by squeezing the music's dynamics: audibly flatter.)
        // (Normal's guess is as much under Loud's as its loudness is: 3 dB.)
        let loud = level == crate::config::Level::Loud;
        let db = gain(path, level).unwrap_or_else(|| {
            if path.with_extension("ok").exists() {
                let path = path.to_owned();
                crate::pool::spawn(move || measure(&path));
            }
            if loud { -2.0 } else { -5.0 }
        });
        if loud {
            cmd.args(["-af", &format!("volume={db:.2}dB,{LIMITER},{resample}")]);
        } else {
            cmd.args(["-af", &format!("volume={db:.2}dB,{resample}")]);
        }
    } else {
        cmd.args(["-af", &resample]);
    }
    cmd.args(["-vn", "-f", "f32le", "-ar", &rate.to_string(), "-ac", "2", "pipe:1"]);
    cmd.stdout(Stdio::piped()).stderr(debug_output()).spawn().map_err(|_| concat!("Playing a song needs ffmpeg, which was not found on ", crate::os::this_pc!()).to_owned())
}

/// `volume` holds the bits of an `f32` between 0 and 1.
/// Lets go of SoundCloud's audio standing in for a song while YouTube refused this
/// computer, once it answers again, so the song is matched as it should be. As the
/// song starts (`starting`, in `play`), or ahead of it; never the song playing, which
/// may be playing from that very file.
fn drop_stand_in(source: &Source, starting: bool) {
    let key = key_of(source);
    let playing = !starting && PLAYING.lock().unwrap().as_deref() == Some(key.as_str());
    let Some(kept) = temps(|t| t.get(&key).copied()) else { return };
    // (Nor one coming in, or with another copy coming in beside it: see `swap_in`.)
    if refused() || playing || busy().contains(&key) {
        return;
    }
    // A kept one stays until YouTube's copy is here (see `swap_in`): then that plays.
    if kept {
        swapped(&key);
    } else {
        forget_stand_in(&key);
    }
}

/// The audio for `key` is the song's own: no mark of a stand-in stays beside it.
fn unmark_stand_in(key: &str) {
    let _ = std::fs::remove_file(bank().join(format!("{key}.temp")));
    temps(|t| t.remove(key));
}

/// Throws away the stand-in kept for `key` while YouTube limited noobify.
fn forget_stand_in(key: &str) {
    let path = bank().join(format!("{key}.audio"));
    // Only audio marked on disk as a stand-in: what is remembered may be out of date.
    if !path.with_extension("temp").exists() {
        temps(|t| t.remove(key));
        return;
    }
    // A whole copy waiting beside it (a version chosen by hand, say) takes its place
    // instead: the song is never left with nothing.
    if swapped(key) {
        return;
    }
    // (The audio first: while it is being played it can't be, and the notes stay with it.)
    if path.exists() && std::fs::remove_file(&path).is_err() {
        return;
    }
    for ext in ["ok", "id", "loud", "temp", "swap", "swapid", "swapok"] {
        let _ = std::fs::remove_file(path.with_extension(ext));
    }
    banked(|set| set.remove(key));
    temps(|t| t.remove(key));
    crate::trace(&format!("audio: the stand-in for {key} let go of; YouTube's comes instead"));
}

/// Lets go of every stand-in kept while YouTube limited noobify that nothing plays or
/// fetches now (for the bank's tidying, once YouTube answers again).
pub(crate) fn tidy_stand_ins() {
    if refused() {
        return;
    }
    let playing = PLAYING.lock().unwrap().clone();
    let (kept, not): (Vec<(String, bool)>, Vec<(String, bool)>) = temps(|t| t.iter().map(|(k, kept)| (k.clone(), *kept)).collect::<Vec<_>>()).into_iter().partition(|(_, kept)| *kept);
    for key in stand_ins_to_let_go(not.into_iter().map(|(k, _)| k).collect(), playing.as_deref(), &busy()) {
        forget_stand_in(&key);
    }
    // (Kept ones whose YouTube copy came while they played take it now.)
    for key in stand_ins_to_let_go(kept.into_iter().map(|(k, _)| k).collect(), playing.as_deref(), &busy()) {
        swapped(&key);
    }
}

/// The copies of songs coming in beside their audio to take its place (see
/// `swap_in`), by key, each with what lets go of it (another version was chosen).
static SWAPPING: Mutex<Vec<(String, Arc<AtomicBool>)>> = Mutex::new(Vec::new());

/// Lets go of the copy of `key` coming in beside its audio, if one is, and waits
/// (a few seconds at most) until it has cleared out. False if it still hasn't.
fn stop_swap(key: &str) -> bool {
    for (_, stop) in SWAPPING.lock().unwrap().iter().filter(|(k, _)| k == key) {
        stop.store(true, Ordering::Relaxed);
    }
    for _ in 0..250 {
        if !SWAPPING.lock().unwrap().iter().any(|(k, _)| k == key) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Puts YouTube's copy of a song in its stand-in's place, if it has all come and the
/// stand-in isn't being played: the audio in one step (a rename over it), then its
/// notes, and the stand-in's go. True once the song is YouTube's again.
fn swapped(key: &str) -> bool {
    if !swap_files(&bank(), key) {
        return false;
    }
    temps(|t| t.remove(key));
    banked(|set| set.insert(key.to_owned()));
    // (The tests' audio is a line of text: nothing to measure.)
    if !cfg!(test) {
        measure(&bank().join(format!("{key}.audio")));
    }
    crate::trace(&format!("audio: YouTube's copy of {key} took its stand-in's place"));
    true
}

/// The files of a swap (see `swapped`): YouTube's copy (`.swap`, whole once `.swapok`
/// is beside it, with the upload it came from in `.swapid`) in place of the stand-in's
/// audio, and the stand-in's notes gone. False, and nothing changed, while the copy
/// isn't whole or the stand-in's audio is open (a song playing it).
fn swap_files(dir: &std::path::Path, key: &str) -> bool {
    let base = dir.join(key);
    let (copy, whole) = (base.with_extension("swap"), base.with_extension("swapok"));
    if !whole.exists() || !copy.exists() {
        return false;
    }
    // (Listed as the app's before it is the bank's song: see `origin`. Not listed, it
    // is not swapped in, and is tried again later.)
    if crate::origin::note_file(&copy).is_err() {
        return false;
    }
    // (Over the stand-in in one step: what is here is always a whole song.)
    if std::fs::rename(&copy, base.with_extension("audio")).is_err() {
        return false;
    }
    let _ = std::fs::remove_file(base.with_extension("loud"));
    if std::fs::rename(base.with_extension("swapid"), base.with_extension("id")).is_err() {
        let _ = std::fs::remove_file(base.with_extension("id"));
    }
    let _ = crate::config::save(base.with_extension("ok"), b"");
    // (What was worked out from the old upload goes with it: its music video's note,
    // kept under the old upload's id, and the old audio's tempo, key and map.)
    for ext in ["swapok", "temp", "video", "info", "map"] {
        let _ = std::fs::remove_file(base.with_extension(ext));
    }
    true
}

/// Brings in YouTube's own copy of a song that is here as a stand-in, once YouTube
/// answers again: quietly, beside the stand-in (which plays meanwhile), through the gate
/// as any download, and put in its place once whole (`swapped`), or, while the
/// stand-in is being played, the next time the song starts.
pub fn swap_in(source: Source) -> Brought {
    swap_in_as(source, None)
}

/// A song's place in `SWAPPING`, given up when dropped: once its copy's files are all
/// written, moved or gone, so that the next one's are never taken for them.
struct Swapping<'a>(&'a str);

impl Drop for Swapping<'_> {
    fn drop(&mut self) {
        crate::lock(&SWAPPING).retain(|(k, _)| k != self.0);
    }
}

/// `swap_in`; `picked`: the listener chose this version just now and waits for it, so it
/// comes as the song being played does, never behind the downloads made for the bank.
fn swap_in_as(source: Source, picked: Option<&Pick>) -> Brought {
    let key = key_of(&source);
    // (A version picked on SoundCloud is SoundCloud's to send: it comes all the same.)
    let youtube = from_youtube(&source);
    if youtube && refused() {
        return Brought::Waiting;
    }
    let base = bank().join(&key);
    let mut _place = None;
    if !base.with_extension("swapok").exists() {
        let stop = Arc::new(AtomicBool::new(false));
        {
            // One copy of a song at a time: two would write the same file.
            let mut swapping = SWAPPING.lock().unwrap();
            // (Nor one of a version another was chosen after: that one's comes.)
            if swapping.iter().any(|(k, _)| *k == key) || picked.is_some_and(|p| !p.is_last()) {
                return Brought::Waiting;
            }
            swapping.push((key.clone(), stop.clone()));
        }
        _place = Some(Swapping(&key));
        let job = Cache { path: base.with_extension("swap"), bytes: Default::default(), done: AtomicBool::new(false), why: Default::default(), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), ..Default::default() };
        if picked.is_some() {
            promote(&job, true);
        }
        let over = AtomicBool::new(false);
        crate::pool::scope(|scope| {
            // Paused, YouTube limiting noobify meanwhile, or another version chosen:
            // let go of at once.
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    if crate::downloads::paused() || youtube && refused() || stop.load(Ordering::Relaxed) {
                        job.cancel.store(true, Ordering::Relaxed);
                        if let Some(child) = job.proc.lock().unwrap().as_mut() {
                            crate::procs::kill(child);
                        }
                        return;
                    }
                    std::thread::sleep(WATCHES);
                }
            });
            // (SoundCloud's upload fitting the song is asked once: see `download`.)
            let mut sounds = Vec::new();
            for quick in [true, false] {
                if job.bytes.load(Ordering::Relaxed) == 0 && !job.cancel.load(Ordering::Relaxed) && !gated(&source) {
                    fill_by(&job, &source, quick, &mut sounds);
                }
            }
            over.store(true, Ordering::Relaxed);
        });
        let (bytes, whole) = (job.bytes.load(Ordering::Relaxed), job.whole.load(Ordering::Relaxed));
        if bytes == 0 || !whole || job.cancel.load(Ordering::Relaxed) {
            // Nothing kept of a copy that didn't come whole; the stand-in plays on.
            for ext in ["swap", "swapid"] {
                let _ = std::fs::remove_file(base.with_extension(ext));
            }
            if job.cancel.load(Ordering::Relaxed) || refused() || !crate::net::up() || job.offline.load(Ordering::Relaxed) || bytes > 0 {
                return Brought::Waiting;
            }
            let why = job.why.lock().unwrap().clone();
            return Brought::Failed(if why.is_empty() { "Nothing came from YouTube for this song".to_owned() } else { why });
        }
        let _ = crate::config::save(base.with_extension("swapok"), b"");
    }
    // (Not while a song plays from the old file: it takes this the next time it starts.)
    if !streaming(&key) {
        swapped(&key);
    }
    Brought::Got
}

/// Of the stand-ins kept, those nothing plays or fetches now.
fn stand_ins_to_let_go(mut kept: Vec<String>, playing: Option<&str>, busy: &[String]) -> Vec<String> {
    kept.retain(|key| Some(key.as_str()) != playing && !busy.contains(key));
    kept.sort();
    kept
}

/// A whole copy waiting beside a song's audio (another version chosen by hand, or a
/// new match: see `rematch`) takes its place as the song starts, when nothing plays
/// the old file any more. The song played before (this one, started again) may need a
/// moment to let go of it; one that holds on longer still keeps it for the next start.
fn swap_as_it_starts(key: &str) {
    let base = bank().join(key);
    if !base.with_extension("swapok").exists() || !base.with_extension("swap").exists() {
        return;
    }
    for _ in 0..150 {
        // (Never while another playback still has the file open.)
        if !streaming(key) && swapped(key) {
            let _ = std::fs::remove_file(base.with_extension("stale"));
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The song playing, by key (see `drop_stand_in`).
static PLAYING: Mutex<Option<String>> = Mutex::new(None);

/// The songs being played from their file in the bank this moment, by key, once for
/// each playback (a song started again is held alongside the playback letting go of
/// it). Only while one is, is a whole new copy kept waiting beside the audio (see
/// `swap_in`): `PLAYING` stays the last song started after it has ended, which kept
/// the copy out until another song had played.
static STREAMING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether a song is being played from `key`'s file this moment (see `STREAMING`).
fn streaming(key: &str) -> bool {
    STREAMING.lock().unwrap().iter().any(|k| k == key)
}

/// Holds `key` among the songs being played (see `STREAMING`) until dropped.
struct Streaming(String);

impl Streaming {
    fn hold(key: String) -> Streaming {
        STREAMING.lock().unwrap().push(key.clone());
        Streaming(key)
    }
}

impl Drop for Streaming {
    fn drop(&mut self) {
        let mut streaming = STREAMING.lock().unwrap();
        if let Some(at) = streaming.iter().position(|k| *k == self.0) {
            streaming.remove(at);
        }
    }
}

/// Plays `source`. `hold(ready_for)` says whether the start waits a while longer once
/// the sound has been ready that long (for the song's music video: `video::may_start`).
/// `listener`: they started it themselves (see `ensure_for`), rather than it coming
/// next by itself.
pub fn play(source: Source, listener: bool, volume: Arc<AtomicU32>, hold: impl Fn(Duration) -> bool + Send + 'static, on: impl Fn(Event) + Send + 'static) -> Playback {
    now_playing(&source);
    // When the last song started only a moment ago, the listener is skipping through:
    // one not in the bank yet is asked of YouTube only once they stop on it.
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let skipping = LAST.lock().unwrap().replace(std::time::Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(800));
    start(source, listener, skipping, volume, hold, on, Arc::new(Ctl::default()), None)
}

/// `source` is the song's sound from now on (another of the same song taking over: see
/// `play_staged`), as far as the bank's stand-ins go.
pub fn now_playing(source: &Source) {
    *PLAYING.lock().unwrap() = Some(key_of(source));
    drop_stand_in(source, true);
}

/// Gets `source` ready to take over from the sound of the same song playing now (the
/// record's and its music video's own, one for the other), at `at_ms` on its clock:
/// its audio fetched as any song's is, its decoder started there and its first sound
/// read, all while the other still plays. Said ready by `Event::Paused(at_ms)` (and
/// again after each `seek`, which stages it elsewhere); let go by `pause(false)` once
/// the other is stopped, it is heard at once. Nothing else is held for it: not the
/// music video's first pictures (already showing), nor the bank's idea of the song
/// playing (see `now_playing`) until it takes over.
pub fn play_staged(source: Source, at_ms: u32, volume: Arc<AtomicU32>, on: impl Fn(Event) + Send + 'static) -> Playback {
    let ctl = Ctl { staged: AtomicBool::new(true), paused: AtomicBool::new(true), seek: Mutex::new(Some(at_ms)), ..Default::default() };
    start(source, false, false, volume, |_| false, on, Arc::new(ctl), None)
}

/// Gets the next song (`source`) ready to blend in from its start as the song playing
/// ends (see `player::Engine::crossfade_check`): its decoder started and its first
/// sound read while the other plays on, said ready by `Event::Paused(0)`, and let go by
/// `Playback::crossfade_in`. Not `play`: it is no skip (see `LAST`), and the listener
/// didn't start it. The same song again (Repeat one) plays from the audio the one
/// playing has (`again`, all of it here): nothing is looked for or fetched. A
/// playlist's mix may have it start `at_ms` in (see `transitions`), else from its start.
pub fn play_crossfade(source: Source, at_ms: u32, again: Option<&Playback>, volume: Arc<AtomicU32>, on: impl Fn(Event) + Send + 'static) -> Playback {
    let ctl = Ctl { staged: AtomicBool::new(true), paused: AtomicBool::new(true), seek: Mutex::new(Some(at_ms)), ..Default::default() };
    let reuse = again.and_then(Playback::whole_cache).filter(|c| !takes::is_one(c)).filter(|c| key_of(&source) == c.path.file_stem().and_then(|s| s.to_str()).unwrap_or_default() || matches!(&source, Source::File(p) if *p == c.path));
    start(source, false, false, volume, |_| false, on, Arc::new(ctl), reuse)
}

/// Gets `source` ready to be heard from `at_ms` in a seam's preview (see
/// `player::PlayerHandle::preview_transition`), as `play_staged` does, but on speakers of
/// its own (`output::Lane::Preview`): let go by `Playback::crossfade_in`, it never takes
/// the speakers of the song playing. Said ready by `Event::Paused(at_ms)`.
pub fn play_preview(source: Source, at_ms: u32, volume: Arc<AtomicU32>, on: impl Fn(Event) + Send + 'static) -> Playback {
    let ctl = Ctl { staged: AtomicBool::new(true), paused: AtomicBool::new(true), seek: Mutex::new(Some(at_ms)), lane: crate::output::Lane::Preview, ..Default::default() };
    start(source, false, false, volume, |_| false, on, Arc::new(ctl), None)
}

#[allow(clippy::too_many_arguments)]
fn start(source: Source, listener: bool, skipping: bool, volume: Arc<AtomicU32>, hold: impl Fn(Duration) -> bool + Send + 'static, on: impl Fn(Event) + Send + 'static, ctl: Arc<Ctl>, reuse: Option<Arc<Cache>>) -> Playback {
    let shared = ctl.clone();
    crate::pool::spawn(move || {
        // Everything queued waits until this song has started (and work in the
        // background, between its steps: see `jobs::foreground_loading`).
        // (What is being got ready for this very song is kept going, not dropped for it.)
        address::claim(&key_of(&source));
        let mut waited = crate::jobs::song_waited();
        // A song not on this PC is asked of YouTube once the listener stays on it: at
        // once as usual, a moment after a quick skip, and longer the faster noobify has
        // been asking lately, so songs skipped through cost nothing.
        let settle = match pace() {
            _ if reuse.is_some() => 0,
            Pace::Calm if skipping => 8,
            Pace::Calm => 0,
            Pace::Busy => 30,
            Pace::Hot => 60,
        };
        // (Not while YouTube refuses this computer: it isn't asked, the song comes from
        // SoundCloud.)
        // (Nor one whose sound is known already: reading it is no question to work out.)
        if settle > 0 && !refused() && asks_youtube(&source) && !address::ready(&source) {
            for _ in 0..settle {
                std::thread::sleep(Duration::from_millis(50));
                if shared.stop.load(Ordering::Relaxed) {
                    return;
                }
            }
        }
        #[cfg(feature = "e2e")]
        if let Source::File(path) = &source {
            crate::e2e::fetching(path, &shared.stop);
        }
        let key = key_of(&source);
        let provider = provider_of(&source);
        // (Not while it plays already, as the song blending into itself on Repeat one
        // does: the copy waits for the next start, rather than this for it.)
        if reuse.is_none() && !streaming(&key) {
            swap_as_it_starts(&key);
        }
        // (From here until it has been let go of, the file is this song's: nothing is
        // swapped in under it.)
        let _streaming = Streaming::hold(key);
        // (The same song again, all of it here: its audio as it is, never fetched.)
        let cache = match reuse {
            Some(cache) => cache,
            None => ensure_for(source, listener, true),
        };
        *shared.cache.lock().unwrap() = Arc::downgrade(&cache);
        if let Err(e) = stream(&cache, &shared, &volume, &hold, &on, &mut waited) {
            // (Not for a song already skipped past: a newer one is on.)
            if !shared.stop.load(Ordering::Relaxed) {
                on(Event::Fault(failure_of(&cache, provider)));
                on(Event::Failed(e));
            }
        }
        let_go(cache);
    });
    Playback(ctl)
}

/// Whose doing it was that the song waiting on `cache` (its service: `provider`)
/// couldn't be played: as noted when nothing came; else, with nothing here, the
/// service's (it sent nothing and said nothing) or, while it limits noobify, its hold;
/// with audio here that wouldn't play, this PC's.
fn failure_of(cache: &Cache, provider: Option<crate::resilience::Provider>) -> crate::resilience::Failure {
    use crate::resilience::{Failure, Fault};
    if cache.offline.load(Ordering::Relaxed) || !crate::net::up() {
        return Failure { provider, fault: Fault::Offline };
    }
    if cache.bytes.load(Ordering::Relaxed) > 0 {
        return Failure::OWN;
    }
    if let Some(noted) = *cache.fault.lock().unwrap() {
        return noted;
    }
    match provider {
        Some(p) if limiter(p).limited() => Failure::of(p, Fault::Refused),
        Some(p) => Failure::of(p, Fault::Passing),
        None => Failure::OWN,
    }
}

/// The service's own gate (see `limits`).
pub(crate) fn limiter(provider: crate::resilience::Provider) -> &'static crate::limits::Limiter {
    match provider {
        crate::resilience::Provider::YouTube => &crate::limits::YOUTUBE_MEDIA,
        crate::resilience::Provider::SoundCloud => &crate::limits::SOUNDCLOUD,
    }
}

/// The speakers' rate a staged sound is got ready at (see `play_staged`), at `rate`
/// (None: no speakers to ask); None for a sound not staged. Staged with no speakers to
/// ask, it fails (so the player lets it go and the song playing plays on), rather than
/// taking the speakers over before it is let go.
fn staged_rate(staged: bool, rate: Option<u32>) -> Result<Option<u32>, String> {
    match (staged, rate) {
        (false, _) => Ok(None),
        (true, Some(rate)) => Ok(Some(rate)),
        (true, None) => Err("no speakers to get the sound to switch to ready for".into()),
    }
}

/// Whether a sound staged at `at_ms` waits for the rest of its file (`done`: all of it
/// has come): from its start it can follow the file as it grows, from further on it
/// can't (see `stream`).
fn staged_waits(at_ms: u32, done: bool) -> bool {
    at_ms > 0 && !done
}

/// What's said of a whole file that the decoder got no sound out of.
const UNREADABLE: &str = "This song's file couldn't be read as audio";

/// Whether a decoder that came to its end gave nothing at all of a song asked from its
/// start (`from_ms`, and the `frames` it gave): the file can't be read as audio. (One
/// asked from further on that gives nothing was only asked past its end.)
fn unreadable(from_ms: u32, frames: u64) -> bool {
    from_ms == 0 && frames == 0
}

/// The decoder's sound (`bytes`: 32-bit floats, as ffmpeg writes them) as samples. One
/// that isn't a number (a damaged file's) is silence: let through, it stays in every
/// filter it passes (a blend's, the equaliser's), and nothing after it is heard.
pub(crate) fn pcm_samples(bytes: &[u8], samples: &mut [f32]) {
    for (sample, b) in samples.iter_mut().zip(bytes.chunks_exact(4)) {
        let x = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        *sample = if x.is_finite() { x } else { 0.0 };
    }
}

/// Reads the decoder's sound into `buf` until it is full or there is no more (its
/// end, or the decoder stopped): how many bytes came. (Not `read_exact`, which gives
/// nothing of a last block that isn't full: up to 2047 frames of a song's end, and all
/// of a sound shorter than one block.)
#[cfg(test)]
fn read_block(pcm: &mut impl Read, buf: &mut [u8]) -> usize {
    read_block_counted(pcm, buf, None)
}

fn read_block_counted(pcm: &mut impl Read, buf: &mut [u8], reads: Option<&std::sync::atomic::AtomicU64>) -> usize {
    let mut got = 0;
    while got < buf.len() {
        match pcm.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => {
                got += n;
                if let Some(reads) = reads {
                    reads.fetch_add(1, Ordering::Relaxed);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    got
}

/// The song's decoder (`Ctl::decoder`) stopped and waited for as this is dropped:
/// however its playing ends (an error or a panic too), no ffmpeg is left running, nor
/// one ended and never waited for (which the system keeps for as long as this runs).
struct Reaped<'a>(&'a Ctl);

impl Drop for Reaped<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.decoder.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Where the index of a song still arriving ends, as the start of its file says it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Index {
    /// After this many bytes, whether they are here yet or not.
    Ends(u64),
    /// What says so hasn't come yet.
    Coming,
    /// It can't be told (at the file's end, damaged, or a kind not known here).
    Untold,
}

/// Reads where a song's index ends. WebM and Ogg need only their first few KB. An MP4's
/// (M4A) holds where each moment of the song is, 42 to 63 KB for four to six minutes,
/// and ffmpeg gives up on one that isn't whole.
fn index_of(path: &std::path::Path) -> Index {
    use std::io::{Seek, SeekFrom};
    /// No index is this big, nor this far in: a file that says so isn't believed.
    const FAR: u64 = 8 * 1024 * 1024;
    let Ok(mut file) = std::fs::File::open(path) else { return Index::Untold };
    let mut at = 0u64;
    loop {
        // A box: its size (32 bits; 1: 64 bits after the name; 0: to the file's end), its name.
        let mut head = [0u8; 16];
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut head).is_err() {
            return Index::Coming;
        }
        if at == 0 && (head.starts_with(b"\x1a\x45\xdf\xa3") || head.starts_with(b"OggS")) {
            return Index::Ends(0);
        }
        let name = &head[4..8];
        let size = match u32::from_be_bytes([head[0], head[1], head[2], head[3]]) {
            1 => u64::from_be_bytes([head[8], head[9], head[10], head[11], head[12], head[13], head[14], head[15]]),
            n => u64::from(n),
        };
        if at == 0 && name != b"ftyp" || matches!(name, b"mdat" | b"moof") || size < 8 || size > FAR || at > FAR {
            return Index::Untold;
        }
        at += size;
        if name == b"moov" {
            return Index::Ends(at);
        }
    }
}

/// Whether a song still arriving can begin, asked again as more of it comes.
#[derive(Default)]
struct Start {
    /// Its first bytes: when they were seen, and how many.
    since: Option<(std::time::Instant, u64)>,
    index: Option<Index>,
}

impl Start {
    /// With `here` bytes of it in `path`: its index and a few seconds, so a slow line
    /// rarely runs dry; or its index and a second or two when it has come well ahead of
    /// being played (about 20 KB a second).
    fn enough(&mut self, path: &std::path::Path, here: u64) -> bool {
        if here == 0 {
            return false;
        }
        const AHEAD_OF_PLAYING: f64 = 50.0 * 1024.0;
        let since = self.since.get_or_insert_with(|| (std::time::Instant::now(), here));
        let (took, came) = (since.0.elapsed().as_secs_f64(), here.saturating_sub(since.1));
        if matches!(self.index, None | Some(Index::Coming)) {
            self.index = Some(index_of(path));
        }
        let (least, sure) = match self.index {
            Some(Index::Ends(at)) => ((at + 16 * 1024).max(32 * 1024), (at + 32 * 1024).max(96 * 1024)),
            Some(Index::Untold) => (96 * 1024, 96 * 1024),
            _ => return false,
        };
        here >= sure || here >= least && took >= 0.15 && came as f64 / took >= AHEAD_OF_PLAYING
    }
}

/// How long a decoder on a completed file (`!following`) may stay silent without making
/// any read progress before it is stopped as unreadable rather than waited on forever.
const DECODER_WAIT: Duration = Duration::from_secs(25);

#[cfg(test)]
thread_local! {
    /// A shorter decoder wait for tests of a stuck decoder on a complete file.
    static DECODER_WAIT_HERE: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
    /// Spawns a silent hanging ffmpeg in place of decoding (for watchdog tests).
    static HUNG_DECODER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn decoder_wait() -> Duration {
    #[cfg(test)]
    if let Some(limit) = DECODER_WAIT_HERE.with(std::cell::Cell::get) {
        return limit;
    }
    DECODER_WAIT
}

/// After a decoder begun with `had` bytes of a song still arriving gave up on it (what
/// is here can't be read yet: an index not whole, say): waits for twice as much of it,
/// or all, to try again from where it was. The download is fine, so it is never thrown
/// away for that. Sooner when `interrupted`.
fn wait_for_more(cache: &Cache, had: u64, interrupted: &dyn Fn() -> bool) {
    crate::trace(&format!("audio: {} KB of it couldn't be read on from; waiting for more", cache.bytes.load(Ordering::Relaxed) / 1024));
    while !cache.done.load(Ordering::Relaxed) && cache.bytes.load(Ordering::Relaxed) < had.saturating_mul(2) && !interrupted() {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Marks a thread as blocked inside `read_block` until dropped, so `watch_decoder` only
/// counts time spent waiting on the decoder (never time spent paused or draining).
struct Reading<'a>(&'a AtomicBool);
impl<'a> Reading<'a> {
    fn begin(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Relaxed);
        Self(flag)
    }
}
impl Drop for Reading<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn read_guarded(reading: &AtomicBool, reads: &std::sync::atomic::AtomicU64, pcm: &mut impl Read, buf: &mut [u8]) -> usize {
    let _reading = Reading::begin(reading);
    read_block_counted(pcm, buf, Some(reads))
}

/// Watches a running decoder until `over` is set: stops it once a `following` file has
/// finished downloading (so a decoder that knows the real end takes over: `-follow 1`
/// can otherwise sit past EOF forever), on a stop or seek that raced the decoder's
/// start, or — when not following an active download (`!following`) — when a read stays
/// silent for `limit` without `reads` advancing. While `following` an active download
/// (`!cache.done`), the download's own guards own network stalls so recovering stalls or
/// pausing on a dry read never kill a healthy song with a false unreadable error.
fn watch_decoder(
    cache: &Cache,
    ctl: &Ctl,
    following: bool,
    limit: Duration,
    over: &AtomicBool,
    reading: &AtomicBool,
    reads: &std::sync::atomic::AtomicU64,
    timed_out: &AtomicBool,
) {
    let mut since: Option<(u64, std::time::Instant)> = None;
    while !over.load(Ordering::Relaxed) {
        if (following && cache.done.load(Ordering::Relaxed)) || ctl.stop.load(Ordering::SeqCst) || ctl.seek.lock().unwrap().is_some() {
            ctl.interrupt();
            return;
        }
        if !following && reading.load(Ordering::Relaxed) && !ctl.paused.load(Ordering::Relaxed) {
            let seen = reads.load(Ordering::Relaxed);
            match &mut since {
                Some((last, quiet)) if *last == seen => {
                    if quiet.elapsed() >= limit {
                        timed_out.store(true, Ordering::Relaxed);
                        ctl.interrupt();
                        return;
                    }
                }
                _ => since = Some((seen, std::time::Instant::now())),
            }
        } else {
            since = None;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// However a decoder's turn ends (an error too), its watcher is let go.
struct Over<'a>(&'a AtomicBool);
impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn stream(cache: &Cache, ctl: &Arc<Ctl>, volume: &Arc<AtomicU32>, hold: &dyn Fn(Duration) -> bool, on: &dyn Fn(Event), waited: &mut crate::jobs::Waited) -> Result<(), String> {
    const FRAMES: usize = 2048;
    // (Bytes a frame: two channels of 32-bit floats.)
    const FRAME: usize = 8;
    let _reaped = Reaped(ctl);
    let stopped = || ctl.stop.load(Ordering::SeqCst);
    let done = || cache.done.load(Ordering::Relaxed);
    // Wait for the start of the file, which holds its index.
    let mut start = Start::default();
    while !done() {
        if start.enough(&cache.path, cache.bytes.load(Ordering::Relaxed)) {
            break;
        }
        if stopped() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    waited.done();
    if cache.bytes.load(Ordering::Relaxed) == 0 {
        let why = cache.why.lock().unwrap().clone();
        return Err(if why.is_empty() { "Could not play this video".into() } else { why });
    }
    // The song's music video, when it is shown, is part of its start: the sound waits
    // for its first pictures, a moment at most.
    let ready = std::time::Instant::now();
    if hold(Duration::ZERO) {
        while hold(ready.elapsed()) {
            if stopped() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        crate::trace(&format!("audio: waited {} ms for the music video's first pictures", ready.elapsed().as_millis()));
    }
    let let_go_decoder = || {
        if let Some(mut child) = ctl.decoder.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    };
    let limit = decoder_wait();
    // Staged to take over from the sound playing (see `play_staged`): its decoder is
    // started where it is to come in and its first sound read now, before it waits for
    // the speakers the other still has, and it says so. Staged elsewhere (a seek), it
    // starts again there. Let go, it is heard as soon as the speakers are its own.
    let mut primed: Option<(u32, u32, bool, std::process::ChildStdout, Vec<u8>)> = None;
    if let Some(rate) = staged_rate(ctl.staged.load(Ordering::Relaxed), crate::output::device_rate())? {
        let mut at = ctl.seek.lock().unwrap().take().unwrap_or(0);
        loop {
            if stopped() {
                let_go_decoder();
                return Ok(());
            }
            // Staged further on in a file still arriving: once it has all come. (A
            // decoder asked past what has arrived finds its end at once, and the
            // switch would fail.) The player stages it again if the song has moved on.
            while staged_waits(at, done()) {
                if stopped() {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
                if let Some(ms) = ctl.seek.lock().unwrap().take() {
                    at = ms;
                }
            }
            let following = !done();
            let had = cache.bytes.load(Ordering::Relaxed);
            let mut child = decoder(&cache.path, at, following, rate)?;
            let pcm = child.stdout.take();
            *ctl.decoder.lock().unwrap() = Some(child);
            let mut pcm = pcm.ok_or("ffmpeg gave no output")?;
            let mut first = vec![0u8; FRAMES * FRAME];
            let (over, reading, reads, timed_out) = (AtomicBool::new(false), AtomicBool::new(false), std::sync::atomic::AtomicU64::new(0), AtomicBool::new(false));
            let got = crate::pool::scope(|scope| {
                let _over = Over(&over);
                scope.spawn(|| watch_decoder(cache, ctl, following, limit, &over, &reading, &reads, &timed_out));
                read_guarded(&reading, &reads, &mut pcm, &mut first)
            });
            first.truncate(got);
            let read = got >= FRAME;
            if let Some(ms) = ctl.seek.lock().unwrap().take() {
                let_go_decoder();
                at = ms;
                continue;
            }
            if stopped() {
                let_go_decoder();
                return Ok(());
            }
            if timed_out.load(Ordering::Relaxed) {
                let_go_decoder();
                return Err("the sound to switch to couldn't be read".into());
            }
            if following && !read {
                let_go_decoder();
                wait_for_more(cache, had, &|| stopped() || ctl.seek.lock().unwrap().is_some());
                continue;
            }
            if !read {
                let_go_decoder();
                // Said failed, so the player lets it go and the sound playing plays on
                // (rather than this waiting for speakers it would never be let go to).
                return Err("the sound to switch to couldn't be read".into());
            }
            on(Event::Paused(at));
            while !ctl.released.load(Ordering::SeqCst) && !stopped() && ctl.seek.lock().unwrap().is_none() {
                std::thread::sleep(Duration::from_millis(5));
            }
            if let Some(ms) = ctl.seek.lock().unwrap().take() {
                let_go_decoder();
                at = ms;
                continue;
            }
            if stopped() {
                let_go_decoder();
                return Ok(());
            }
            primed = Some((at, rate, following, pcm, first));
            break;
        }
    }
    if stopped() {
        return Ok(());
    }
    // The speakers are shared by every song (see `output::Deck`): this one takes them
    // over, blending in over the song playing when let go to (`Playback::crossfade_in`),
    // else at once; the one before it, if still there, is let go of.
    let fade = ctl.fade.lock().unwrap().take();
    // (Let go of meanwhile, it never takes them from the song after it.)
    let Some(mut out) = crate::output::Deck::claim(ctl.lane, volume, fade, &ctl.stop)? else {
        let_go_decoder();
        return Ok(());
    };
    crate::trace(&format!("speakers at {} Hz{}", out.rate, fade.map(|f| format!(", blending in over {:.1} s", f.fade_secs)).unwrap_or_default()));
    let (mut from_ms, mut dry_told) = (primed.as_ref().map_or(0, |p| p.0), out.dry_ms());
    // (The real length, said once: see `Event::Length`.)
    let mut length_said = false;
    loop {
        let rate = out.rate as u64;
        let mut bytes = [0u8; FRAMES * FRAME];
        let had = cache.bytes.load(Ordering::Relaxed);
        // The first sound, read while the song is held before it (see below), or while
        // it was staged (above: its decoder carries on, at the speakers' rate).
        let (following, mut pcm, mut read_ahead) = match primed.take().filter(|p| p.0 == from_ms && p.1 == out.rate) {
            Some((_, _, following, pcm, first)) => {
                bytes[..first.len()].copy_from_slice(&first);
                (following, pcm, Some(first.len()))
            }
            None => {
                let_go_decoder();
                let following = !done();
                let mut child = decoder(&cache.path, from_ms, following, out.rate)?;
                let pcm = child.stdout.take();
                *ctl.decoder.lock().unwrap() = Some(child);
                (following, pcm.ok_or("ffmpeg gave no output")?, None)
            }
        };
        let (mut frames, mut announced, mut paused) = (0u64, false, false);
        // (Where it writes from, so where it is is known to the frame: a blend into the
        // next song begins on the very frame planned, see `TransitionSpec::at_ms`.)
        out.origin(from_ms);
        let mut told: Option<(u32, std::time::Instant)> = None;
        let mut samples = [0f32; FRAMES * 2];
        // (Paused, as a staged sound let go while the listener paused, it stays so.)
        out.pause(ctl.paused.load(Ordering::Relaxed));
        // A decoder that waits for more of the file may sit in a read that never
        // returns (nothing it can decode yet), where the check for the whole file
        // having arrived is never reached: once it has, the waiting one is stopped,
        // and its read ends, so a decoder that knows the real end takes over. A decoder
        // that stays silent past `limit` with no new bytes arriving is stopped too.
        let (over, reading, reads, timed_out) = (AtomicBool::new(false), AtomicBool::new(false), std::sync::atomic::AtomicU64::new(0), AtomicBool::new(false));
        let next = crate::pool::scope(|scope| -> Result<Option<u32>, String> {
        let _over = Over(&over);
        scope.spawn(|| watch_decoder(cache, ctl, following, limit, &over, &reading, &reads, &timed_out));
        let next = loop {
            // Where the listener is: what was decoded, less what is still queued.
            // (Right after a decoder is swapped in, the queue still holds sound from
            // before `from_ms`, so this can be a little less than `from_ms`.)
            let pos = (from_ms as i64 + (frames as i64 - out.waiting() as i64) * 1000 / rate as i64 - crate::output::DEVICE_DELAY_MS.load(Ordering::Relaxed) as i64).max(0) as u32;
            // The screen's clock runs by itself between reports. Whenever the sound has
            // not kept to it (the download stalled, the PC was busy), it is put right, so
            // lyrics and the music video stay with what is heard.
            if let Some((said, when)) = told.filter(|_| announced && !paused) {
                let expected = said as i64 + when.elapsed().as_millis() as i64;
                let off = pos as i64 - expected;
                if off.abs() > 80 {
                    if off.abs() > 300 {
                        crate::trace(&format!("audio: clock corrected by {off} ms"));
                    }
                    told = Some((pos, std::time::Instant::now()));
                    on(Event::Playing(pos));
                }
            }
            if let Some(ms) = length_to_say(ctl, &mut length_said) {
                on(Event::Length(ms));
            }
            // The sound broke up (what feeds it stalled): said, with where.
            let dry = out.dry_ms();
            if dry > dry_told + 5 {
                crate::trace(&format!("audio: broke up for {} ms at {pos} ms", dry - dry_told));
                dry_told = dry;
            }
            if stopped() {
                break None;
            }
            // Faded out all the way under the next song (or taken over from): over.
            // (Said, so the player lets go of it; it moves nothing on.)
            if out.gone() {
                if out.faded() {
                    on(Event::Ended);
                }
                break None;
            }
            if let Some(ms) = ctl.seek.lock().unwrap().take() {
                out.clear();
                break Some(ms);
            }
            // (Windows sends no stream error when only the default device changes.)
            out.watch();
            if ctl.hurry.swap(false, Ordering::Relaxed) {
                out.hurry();
            }
            if out.broken() {
                // A song fading out as the speakers change is let go of there: the
                // song after it plays on through the new ones.
                if out.faded() {
                    on(Event::Ended);
                    break None;
                }
                // The speakers changed (unplugged, or another device chosen): open
                // the new ones and carry on from the same spot at their rate. Another
                // song having them (the next, armed to take over from this one, or one
                // started since): this one is over, and says so, as one faded out does,
                // so the player lets go of it (never left waiting on a song gone quiet).
                if !out.reopen(volume)? {
                    on(Event::Ended);
                    break None;
                }
                dry_told = out.dry_ms();
                break Some(pos);
            }
            if following && done() {
                // The whole file is here now: carry on from this spot with a decoder
                // that knows where the real end is. What is queued still plays.
                break Some(from_ms + (frames * 1000 / rate) as u32);
            }
            if ctl.paused.load(Ordering::Relaxed) {
                // Held before its first sound (a song a listening party starts together,
                // see `along::hold_start`): the decoder's start, which can take most of a
                // second, is got over with first, so the song starts the moment it is
                // let go. (A read that fails is failed again below, and dealt with there.)
                if !announced && read_ahead.is_none() && !paused {
                    read_ahead = Some(read_guarded(&reading, &reads, &mut pcm, &mut bytes));
                }
                if !paused {
                    paused = true;
                    out.pause(true);
                    on(Event::Paused(pos));
                }
                std::thread::sleep(Duration::from_millis(40));
                continue;
            }
            if paused {
                (paused, announced) = (false, false);
                out.pause(false);
            }
            // (Its last block, not full, is played too, in whole frames: then its end.)
            let whole = read_ahead.take().unwrap_or_else(|| read_guarded(&reading, &reads, &mut pcm, &mut bytes)) / FRAME;
            if timed_out.load(Ordering::Relaxed) && !stopped() {
                return Err(UNREADABLE.into());
            }
            if whole == 0 {
                // Interrupted by a seek or stop, or the audio is over.
                if stopped() {
                    break None;
                }
                if following && ctl.seek.lock().unwrap().is_none() {
                    // Stopped above, the whole file being here, or given up on what has
                    // come so far: on from this spot.
                    if !done() {
                        wait_for_more(cache, had, &|| stopped() || ctl.seek.lock().unwrap().is_some());
                    }
                    break Some(from_ms + (frames * 1000 / rate) as u32);
                }
                if let Some(ms) = ctl.seek.lock().unwrap().take() {
                    out.clear();
                    break Some(ms);
                }
                out.drain(|| stopped() || ctl.seek.lock().unwrap().is_some());
                if stopped() {
                    break None;
                }
                // Faded out under the next song, which has taken its place: over.
                if out.faded() {
                    on(Event::Ended);
                    break None;
                }
                if let Some(ms) = ctl.seek.lock().unwrap().take() {
                    break Some(ms);
                }
                // The end of what came, not of the song: said, rather than moving on as
                // if it had played through. (It isn't kept: played again, it comes whole.)
                if !cache.whole.load(Ordering::Relaxed) {
                    // Offline (see `net`): what came has played, the rest waits for the
                    // internet. After a moment's quiet the music moves on to a song
                    // that plays without it.
                    if cache.offline.load(Ordering::Relaxed) || !crate::net::up() {
                        crate::trace("audio: offline, and what came of this song has played: on in 10 s");
                        let until = std::time::Instant::now() + OFFLINE_QUIET;
                        while std::time::Instant::now() < until && !stopped() && ctl.seek.lock().unwrap().is_none() {
                            std::thread::sleep(Duration::from_millis(50));
                        }
                        if stopped() {
                            break None;
                        }
                        if let Some(ms) = ctl.seek.lock().unwrap().take() {
                            break Some(ms);
                        }
                        on(Event::Cut);
                        break None;
                    }
                    return Err("The download of this song broke off partway. Play it again to get all of it".into());
                }
                // A whole file that gave no sound at all (damaged, protected, or held by
                // another program) didn't play to its end: it failed, and says so. Taken
                // as heard out, it was skipped without a word, and under Repeat one came
                // round again at once, for ever.
                if unreadable(from_ms, frames) {
                    return Err(UNREADABLE.into());
                }
                on(Event::Ended);
                break None;
            }
            if !announced {
                crate::trace("audio: first sound decoded");
                announced = true;
                told = Some((pos, std::time::Instant::now()));
                on(Event::Playing(pos));
            }
            let block = &mut samples[..whole * 2];
            pcm_samples(&bytes[..whole * FRAME], block);
            // Waits for room in the queue; a stop, seek or pause ends the wait.
            let interrupted = || stopped() || ctl.seek.lock().unwrap().is_some() || ctl.paused.load(Ordering::Relaxed);
            if out.write(block, interrupted) {
                frames += whole as u64;
            } else if ctl.paused.load(Ordering::Relaxed) && !stopped() && !out.broken() && ctl.seek.lock().unwrap().is_none() {
                // Paused with this block in hand: it goes in regardless, so nothing is lost.
                out.write(block, || true);
                frames += whole as u64;
            }
        };
        Ok(next)
        })?;
        if let Some(mut child) = ctl.decoder.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        match next {
            Some(ms) => from_ms = ms,
            // (What it still has queued is let go of, faded out: see `Deck`'s drop.)
            None => return Ok(()),
        }
    }
}

#[cfg(test)]
mod decoder_tests {
    use super::*;

    /// A decoder's sound as it comes down a pipe: in pieces of any size, then its end.
    struct Pieces(Vec<Vec<u8>>, bool);

    impl Read for Pieces {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            // (Interrupted once: asked again, as a read should be.)
            if std::mem::take(&mut self.1) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let Some(piece) = self.0.first_mut() else { return Ok(0) };
            let n = piece.len().min(buf.len());
            buf[..n].copy_from_slice(&piece[..n]);
            piece.drain(..n);
            if piece.is_empty() {
                self.0.remove(0);
            }
            Ok(n)
        }
    }

    /// The end of a song is played to its last whole frame: a last block that isn't
    /// full gives what it has (`read_exact` gave none of it: up to 2047 frames lost, and
    /// a sound under one block, 43 ms, failed as unreadable), then nothing, its end.
    #[test]
    fn a_decoders_last_frames_are_read_to_its_end() {
        let frame = |i: usize| [(i as f32).to_le_bytes(), (-(i as f32)).to_le_bytes()].concat();
        // Two blocks of 4 frames and 3 frames more, then 5 bytes of a frame cut off.
        let mut all: Vec<u8> = (0..11).flat_map(frame).collect();
        all.extend([1, 2, 3, 4, 5]);
        let mut pcm = Pieces(all.chunks(7).map(<[u8]>::to_vec).collect(), true);
        let mut heard = Vec::new();
        let mut blocks = Vec::new();
        loop {
            let mut bytes = [0u8; 4 * 8];
            let whole = read_block(&mut pcm, &mut bytes) / 8;
            if whole == 0 {
                break;
            }
            let mut samples = [0f32; 4 * 2];
            pcm_samples(&bytes[..whole * 8], &mut samples[..whole * 2]);
            heard.extend_from_slice(&samples[..whole * 2]);
            blocks.push(whole);
        }
        assert_eq!(blocks, [4, 4, 3]);
        assert_eq!(heard, (0..11).flat_map(|i| [i as f32, -(i as f32)]).collect::<Vec<f32>>());
        // A sound shorter than one block: all of it, not none.
        let mut short = Pieces(vec![frame(7), frame(8)], false);
        let mut bytes = [0u8; 2048 * 8];
        assert_eq!(read_block(&mut short, &mut bytes), 16);
        assert_eq!(read_block(&mut short, &mut bytes), 0);
        // Nothing at all, or less than a frame: no frame.
        assert_eq!(read_block(&mut Pieces(Vec::new(), false), &mut bytes) / 8, 0);
        assert_eq!(read_block(&mut Pieces(vec![vec![0; 7]], false), &mut bytes) / 8, 0);
    }

    /// However a song's playing ends (an error passed up by `?`, a panic), its decoder
    /// is stopped and waited for: none left running, none ended and never let go of.
    #[test]
    fn a_decoder_is_stopped_and_waited_for_however_its_song_ends() {
        // (The child itself, with no shell over it: stopped, a `cmd /C` would leave what
        // it started running its 30 s.)
        #[cfg(windows)]
        fn long() -> Command {
            use std::os::windows::process::CommandExt;
            let mut cmd = Command::new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            cmd
        }
        #[cfg(not(windows))]
        fn long() -> Command {
            crate::procs::quiet_cmd("exec sleep 30")
        }
        let spawn = || long().stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("a child");
        #[cfg(target_os = "linux")]
        let gone = |pid: u32| !std::path::Path::new(&format!("/proc/{pid}")).exists();
        #[cfg(not(target_os = "linux"))]
        let gone = |_: u32| true;
        // An error passed up.
        let ctl = Ctl::default();
        let failing = |ctl: &Ctl| -> Result<(), String> {
            let _reaped = Reaped(ctl);
            let mut child = spawn();
            let pcm = child.stdout.take();
            *ctl.decoder.lock().unwrap() = Some(child);
            let _pcm = pcm.ok_or("no output")?;
            Err::<(), String>("the speakers couldn't be opened".into())?;
            Ok(())
        };
        let began = std::time::Instant::now();
        let child = spawn();
        let pid = child.id();
        *ctl.decoder.lock().unwrap() = Some(child);
        {
            let _reaped = Reaped(&ctl);
        }
        assert!(ctl.decoder.lock().unwrap().is_none() && gone(pid), "left with the song over");
        assert!(failing(&ctl).is_err());
        assert!(ctl.decoder.lock().unwrap().is_none(), "left after an error");
        // A panic.
        let ctl = Arc::new(Ctl::default());
        let theirs = ctl.clone();
        let pid = std::thread::spawn(move || {
            let _reaped = Reaped(&theirs);
            let child = spawn();
            let pid = child.id();
            *theirs.decoder.lock().unwrap() = Some(child);
            std::panic::resume_unwind(Box::new(pid));
        })
        .join()
        .expect_err("it panicked")
        .downcast::<u32>()
        .expect("the child's pid");
        assert!(ctl.decoder.lock().unwrap_or_else(|e| e.into_inner()).is_none() && gone(*pid), "left after a panic");
        // (Stopped, not waited out: none of them ran its 30 s.)
        assert!(began.elapsed() < Duration::from_secs(20));
    }
}

#[cfg(test)]
mod tests {
    /// No upload's file in the bank is named as Windows names a device (`CON`, `NUL.opus`
    /// too), which can be neither written nor deleted, nor as another place's song.
    #[test]
    fn no_song_is_kept_under_a_devices_name() {
        for name in ["CON", "NUL", "AUX", "PRN", "COM1", "LPT9", "con"] {
            for uri in [format!("youtube:{name}"), format!("soundcloud:{name}")] {
                let key = super::bank_key(&uri).unwrap();
                assert!(!key.eq_ignore_ascii_case(name) && (key.starts_with("yt_") || key.starts_with("sc_")), "{uri} is kept as {key}");
            }
        }
        assert_ne!(super::bank_key("youtube:12345678901"), super::bank_key("soundcloud:12345678901"));
    }

    /// The yt-dlp inside a macOS app is never updated in place: the app is signed whole.
    #[test]
    fn a_tools_folder_inside_a_mac_app_is_known() {
        use std::path::Path;
        assert!(super::in_app(Path::new("/Applications/Noobify.app/Contents/Resources/tools")));
        assert!(!super::in_app(Path::new("/opt/noobify/tools")));
        assert!(!super::in_app(Path::new("/Applications/Noobify.app/Contents/MacOS/tools")));
    }

    /// Where the yt-dlp noobify came with can't be changed, one of its own is kept: put
    /// there only once it has updated itself (never before, as a copy of the one it
    /// came with), used while it is the newer of the two by what each says its version
    /// is, and never again once a newer noobify brings a newer one, whichever of the
    /// two files was written later.
    #[test]
    fn a_yt_dlp_of_its_own_is_kept_where_the_one_it_came_with_is_fixed() {
        let dir = crate::store::test_run().join("kept-yt-dlp");
        let _ = std::fs::remove_dir_all(&dir);
        let (came_dir, kept) = (dir.join("came"), dir.join("settings").join("tools"));
        std::fs::create_dir_all(&came_dir).unwrap();
        let came = came_dir.join(super::exe_name("yt-dlp"));
        let to = kept.join(super::exe_name("yt-dlp"));
        let at = |file: &std::path::Path, secs: u64| std::fs::File::options().write(true).open(file).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)).unwrap();
        // (A test starts no yt-dlp: each stand-in holds the version it would say.)
        let version_of = |exe: &std::path::Path| super::version(&std::fs::read_to_string(exe).ok()?);
        let updates_to = |version: &'static str| move |staged: &std::path::Path| std::fs::write(staged, version).is_ok();
        let fails = |staged: &std::path::Path| {
            assert_eq!(std::fs::read_to_string(staged).unwrap(), "2026.01.01", "a copy of the one in use is what updates itself");
            false
        };
        std::fs::write(&came, "2026.01.01").unwrap();
        at(&came, 1_000_000);

        // The update did not go through (offline, GitHub away): nothing is kept, and
        // the one it came with is still the one used. (A copy was put in place first,
        // written today, and took the place of every yt-dlp a later noobify brought.)
        assert!(!super::refreshed(&came, &kept, &version_of, &fails).unwrap());
        assert!(!to.exists() && !super::kept_is_newer(&came, &kept));
        assert!(std::fs::read_dir(&kept).unwrap().next().is_none(), "nothing is left of the attempt");
        // Nothing newer to be had: the same.
        assert!(super::refreshed(&came, &kept, &version_of, &updates_to("2026.01.01")).unwrap());
        assert!(!to.exists() && !super::kept_is_newer(&came, &kept));

        // It updated itself: now it is kept, as its owner's to run, and is the one used.
        assert!(super::refreshed(&came, &kept, &version_of, &updates_to("2026.02.02")).unwrap());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "2026.02.02");
        assert!(super::kept_is_newer(&came, &kept));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&to).unwrap().permissions().mode() & 0o777, 0o755);
        }
        // The next update starts from the kept one, and one that fails leaves it be.
        let fails_from_kept = |staged: &std::path::Path| std::fs::read_to_string(staged).unwrap() != "2026.02.02";
        assert!(!super::refreshed(&came, &kept, &version_of, &fails_from_kept).unwrap());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "2026.02.02");
        assert!(super::kept_is_newer(&came, &kept));
        super::settle_kept(&came, &kept, &|_| panic!("known to be the newer: neither is asked again"));

        // A newer noobify brought a newer one, in a file written long before the kept
        // one was: the kept one is not used from that moment (before anything is asked
        // of either, so offline too), and goes once the two are compared.
        std::fs::write(&came, "2026.03.03").unwrap();
        at(&came, 500_000);
        assert!(std::fs::metadata(&to).unwrap().modified().unwrap() > std::fs::metadata(&came).unwrap().modified().unwrap());
        assert!(!super::kept_is_newer(&came, &kept));
        super::settle_kept(&came, &kept, &version_of);
        assert!(!to.exists() && !kept.join(super::KEPT_NEWER).exists() && !super::kept_is_newer(&came, &kept));

        // A newer noobify brought one that is still older than the kept one (which had
        // updated itself further): the kept one is used again once the two are compared.
        assert!(super::refreshed(&came, &kept, &version_of, &updates_to("2026.05.05.123456")).unwrap());
        std::fs::write(&came, "2026.04.04").unwrap();
        at(&came, 3_000_000);
        assert!(!super::kept_is_newer(&came, &kept));
        super::settle_kept(&came, &kept, &version_of);
        assert!(super::kept_is_newer(&came, &kept));
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "2026.05.05.123456");

        // One kept by a noobify from before this (a copy of the one it came with,
        // nothing said of it): not used, and gone once compared, being no newer.
        std::fs::remove_file(kept.join(super::KEPT_NEWER)).unwrap();
        std::fs::write(&to, "2026.04.04").unwrap();
        assert!(!super::kept_is_newer(&came, &kept));
        super::settle_kept(&came, &kept, &version_of);
        assert!(!to.exists());
        // Nor one that won't say what it is.
        std::fs::write(&to, "not a version").unwrap();
        super::settle_kept(&came, &kept, &version_of);
        assert!(!to.exists());

        // Kept and newer, but no longer marked as a program: not used.
        assert!(super::refreshed(&came, &kept, &version_of, &updates_to("2026.06.06")).unwrap());
        assert!(super::kept_is_newer(&came, &kept));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o644)).unwrap();
            assert!(!super::kept_is_newer(&came, &kept));
            std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(super::kept_is_newer(&came, &kept));
        }
        // The one it came with gone: the one kept is still there to use.
        std::fs::remove_file(&came).unwrap();
        assert!(super::kept_is_newer(&came, &kept));
        super::settle_kept(&came, &kept, &version_of);
        assert!(to.exists());
        // A folder this account can write to is not fixed (its yt-dlp updates where it is).
        assert!(!super::fixed(&came_dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What yt-dlp says its version is, compared as numbers: a nightly is newer than
    /// the release of its day, and anything else it might say is no version.
    #[test]
    fn a_yt_dlp_version_is_compared_as_numbers() {
        let v = |said: &str| super::version(said);
        assert_eq!(v("2026.03.17\n"), Some(vec![2026, 3, 17]));
        assert!(v("2026.10.01") > v("2026.9.30") && v("2026.03.17.232108") > v("2026.03.17") && v("2027.01.01") > v("2026.12.31.999999"));
        for said in ["", "yt-dlp", "2026.03", "2026.03.x", "Usage: yt-dlp [OPTIONS] URL"] {
            assert_eq!(v(said), None, "{said}");
        }
    }

    /// noobify's own yt-dlp is brought up to date only once `net` has been told whether
    /// this start works offline: asked before, it went to GitHub on a start that was to
    /// stay off the internet.
    #[test]
    fn yt_dlp_is_kept_current_only_once_working_offline_is_known() {
        let main = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("main.rs")).unwrap();
        let (asked, told) = (concat!("youtube::keep_", "current();"), concat!("net::start(config::load().work_", "offline);"));
        assert_eq!((main.matches(asked).count(), main.matches(told).count()), (1, 1));
        assert!(main.find(told) < main.find(asked), "main.rs keeps yt-dlp current before net::start");
        let told_at = main.find(told).unwrap();
        assert!(main[told_at..main.find(asked).unwrap()].lines().count() <= 3, "and right after it, in the same place");
    }

    /// A file of a tool's name that is not marked as a program (0644) is not the tool:
    /// it would not start, and it is passed over for the next folder's, which does.
    #[cfg(unix)]
    #[test]
    fn a_tool_that_is_not_marked_as_a_program_is_passed_over() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::store::test_run().join("unmarked-tool");
        let _ = std::fs::remove_dir_all(&dir);
        let (first, second) = (dir.join("kept"), dir.join("came"));
        let mode = |file: &std::path::Path, mode: u32| std::fs::set_permissions(file, std::fs::Permissions::from_mode(mode)).unwrap();
        for d in [&first, &second] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("yt-dlp"), b"#!/bin/sh\n").unwrap();
        }
        mode(&first.join("yt-dlp"), 0o644);
        mode(&second.join("yt-dlp"), 0o755);
        let dirs = [first.clone(), second.clone()];
        assert!(!super::runnable(&first.join("yt-dlp")) && super::runnable(&second.join("yt-dlp")));
        for strict in [false, true] {
            assert_eq!(super::found_in(&dirs, "yt-dlp", strict), Some(second.join("yt-dlp")));
        }
        // Only the unmarked one: none to start (and `has_tool` says so, as it asks this).
        assert_eq!(super::found_in(&dirs[..1], "yt-dlp", true), None);
        // Marked for anyone at all it counts, and a folder of the name never does.
        mode(&first.join("yt-dlp"), 0o700);
        assert_eq!(super::found_in(&dirs, "yt-dlp", false), Some(first.join("yt-dlp")));
        std::fs::create_dir_all(dir.join("folder").join("yt-dlp")).unwrap();
        assert_eq!(super::found_in(&[dir.join("folder")], "yt-dlp", false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn every_name_the_bank_gives_is_known_for_one() {
        let uris = ["youtube:dQw4w9WgXcQ", "youtube:-_aAbBcC123", "youtube:___________", "soundcloud:1", "soundcloud:12345678901234567890", "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "spotify:local:x:y:z:1", "deezer:12345678", "discogs:12345-10"];
        for uri in uris {
            let key = bank_key(uri).unwrap();
            for name in [format!("{key}.audio"), format!("{key}.opus"), format!("{key} (1).M4A"), key.to_uppercase() + ".MP3", format!("{key} - Copy.webm"), key.clone()] {
                assert!(has_bank_name(&name), "{uri}: {name}");
            }
        }
        assert!(has_bank_name("nm-0123456789abcdef.ogg"));
        for own in ["Mira Okoye - Harbour Lights.mp3", "yt_mix.mp3", "sc_intro.wav", "sc_7th heaven.flac", "sc_01 Opening.mp3", "sp-ring.mp3", "yt", "", "y\u{e9}_dQw4w9WgXcQ.mp3", "lo-fi.mp3", "scherzo_12.mp3"] {
            assert!(!has_bank_name(own), "{own}");
        }
    }

    /// The copy swapped into the bank is on the origin list before it is the bank's
    /// song; when it can't be listed, it is not swapped in (and is tried again later).
    #[test]
    fn a_swap_lists_the_copy_before_it_takes_the_songs_place() {
        let _noting = crate::origin::noting_for_test();
        let dir = std::env::temp_dir().join(format!("nb-swap-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("k1");
        let copy = crate::origin::sound(7, 20_000);
        let lay = || {
            std::fs::write(base.with_extension("audio"), b"the stand-in").unwrap();
            std::fs::write(base.with_extension("swap"), &copy).unwrap();
            std::fs::write(base.with_extension("swapok"), b"").unwrap();
        };
        lay();
        crate::origin::unwritable_for_test();
        assert!(!swap_files(&dir, "k1"), "not listed: not swapped in");
        assert_eq!(std::fs::read(base.with_extension("audio")).unwrap(), b"the stand-in");
        crate::origin::filled_for_test();
        assert!(swap_files(&dir, "k1"));
        let ids = crate::origin::ids_of(&base.with_extension("audio")).unwrap();
        assert!(crate::origin::listed(&ids));
        crate::origin::reset_for_test();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A song being played from the bank is busy (never tidied away under it), for as
    /// long as any playback of it holds it: two at once, as a song blends into itself
    /// on Repeat one, hold it till the last lets go.
    #[test]
    fn songs_playing_are_busy_until_the_last_playback_lets_go() {
        let key = "busy-while-blending-test";
        assert!(!busy().iter().any(|k| k == key));
        let first = Streaming::hold(key.into());
        let second = Streaming::hold(key.into());
        assert!(streaming(key) && busy().iter().any(|k| k == key));
        assert_eq!(busy().iter().filter(|k| *k == key).count(), 1, "listed twice");
        drop(first);
        assert!(busy().iter().any(|k| k == key), "let go of while still playing");
        drop(second);
        assert!(!streaming(key) && !busy().iter().any(|k| k == key));
    }

    /// A song playing (two at once, as one blends into the next) is never taken out of
    /// the bank: the delete isn't even run.
    #[test]
    fn a_song_playing_is_never_taken_out_of_the_bank() {
        let key = "unless-busy-while-streaming".to_owned();
        let held = Streaming::hold(key.clone());
        let ran = std::cell::Cell::new(false);
        assert!(!unless_busy(&key, || {
            ran.set(true);
            true
        }));
        assert!(!ran.get(), "deleted while it played");
        drop(held);
        assert!(unless_busy(&key, || true));
    }

    /// A staged sound with no speakers to ask the rate of fails, rather than taking the
    /// speakers over from the song playing before it is let go.
    #[test]
    fn a_staged_sound_with_no_speakers_fails_rather_than_taking_them() {
        assert_eq!(staged_rate(true, None).map_err(|_| ()), Err(()));
        assert_eq!(staged_rate(true, Some(48_000)), Ok(Some(48_000)));
        assert_eq!(staged_rate(false, None), Ok(None));
        assert_eq!(staged_rate(false, Some(48_000)), Ok(None));
    }

    /// A staged sound let go while the listener paused takes the speakers over paused;
    /// let go while playing, playing. (Held, it isn't let go at all.)
    #[test]
    fn a_staged_sound_let_go_while_paused_stays_paused() {
        let p = Playback(Arc::new(Ctl { staged: AtomicBool::new(true), paused: AtomicBool::new(true), ..Default::default() }));
        assert!(!p.0.released.load(Ordering::SeqCst) && p.paused());
        p.crossfade_in(Some(crate::output::TransitionSpec::crossfade(6_000)), true);
        assert!(p.0.released.load(Ordering::SeqCst) && p.paused(), "unpaused as it was let go");
        assert!(p.0.fade.lock().unwrap().is_some());
        p.crossfade_in(None, false);
        assert!(p.0.released.load(Ordering::SeqCst) && !p.paused());
    }

    /// A file whose length can't be read isn't read again (and again, every half a
    /// second until the song ends).
    #[test]
    fn a_file_whose_length_cant_be_read_isnt_read_again() {
        let p = Playback(Arc::new(Ctl::default()));
        p.0.probing.store(true, Ordering::Relaxed);
        p.0.found_length(None);
        assert!(p.unprobable() && p.length_ms() == 0);
        p.probe();
        assert!(p.0.probing.load(Ordering::Relaxed));
        let q = Playback(Arc::new(Ctl::default()));
        q.0.found_length(Some(201_000));
        assert!(!q.unprobable() && q.length_ms() == 201_000);
    }

    /// A song on this computer has its length read where it is; nothing there, none.
    #[test]
    fn a_local_files_length_is_read_where_it_is() {
        let dir = crate::store::test_run().join("source-length");
        std::fs::create_dir_all(&dir).unwrap();
        // A WAV of a second and a half's silence (8 kHz, 8 bit, mono).
        let data = vec![128u8; 12_000];
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let file = dir.join("Some Artist - Some Song.wav");
        std::fs::write(&file, &wav).unwrap();
        assert_eq!(source_length(&Source::File(dir.join("not there.wav"))), None);
        // (Where ffmpeg can't be run, nothing can be read.)
        if tool("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) {
            assert_eq!(source_length(&Source::File(file)), Some(1_500));
        }
    }

    /// The real length is said once it is read (whatever the catalogue says), and only
    /// once; a file whose length couldn't be read says nothing.
    #[test]
    fn a_files_real_length_is_said_once() {
        let ctl = Arc::new(Ctl::default());
        let mut said = false;
        // (Not all here yet: nothing to read, nothing said.)
        assert_eq!(length_to_say(&ctl, &mut said), None);
        assert!(!said && !ctl.probing.load(Ordering::Relaxed));
        ctl.found_length(Some(197_000));
        assert_eq!(length_to_say(&ctl, &mut said), Some(197_000));
        assert_eq!(length_to_say(&ctl, &mut said), None, "said once");
        let gone = Arc::new(Ctl::default());
        gone.found_length(None);
        let mut said = false;
        assert_eq!(length_to_say(&gone, &mut said), None);
        assert!(!said);
    }

    /// A sound staged further on in a file still arriving waits for all of it; from
    /// its start, or with all of it here, it doesn't.
    #[test]
    fn a_staged_sound_further_on_waits_for_its_whole_file() {
        assert!(staged_waits(92_500, false));
        assert!(!staged_waits(92_500, true));
        assert!(!staged_waits(0, false));
        assert!(!staged_waits(0, true));
    }
    /// SoundCloud's answer for a track says whether it is a Go+ preview in several ways
    /// (its policy, a snipped stream only, a full length longer than the one sent): any
    /// of them marks it one. What it says of who put it up is kept.
    #[test]
    fn a_go_plus_preview_is_told_by_any_of_its_signs() {
        let whole = serde_json::json!([{ "snipped": false, "format": { "protocol": "hls" } }]);
        let snipped = serde_json::json!([{ "snipped": true, "format": { "protocol": "hls" } }]);
        let track = |policy: &str, codes: &Value, full: Option<u64>| {
            let mut t = serde_json::json!({
                "id": 160001, "title": "Song", "duration": 200_000, "policy": policy, "playback_count": 1234,
                "media": { "transcodings": codes },
                "user": { "username": "Artist", "permalink": "artistmusic", "verified": true, "followers_count": 50_000 },
                "publisher_metadata": { "artist": "Artist", "isrc": "USAAA0000001", "explicit": true, "p_line": "2024 Label" },
                "tag_list": "pop \"new music\"", "genre": "Pop",
            });
            if let Some(full) = full {
                t["full_duration"] = full.into();
            }
            sound_candidate(&t).unwrap()
        };
        let free = track("ALLOW", &whole, None);
        assert!(!free.preview);
        assert!(free.verified && free.has_isrc && free.explicit == Some(true) && free.followers == 50_000 && free.plays == 1234);
        assert_eq!((free.permalink.as_str(), free.pub_artist.as_str()), ("artistmusic", "Artist"));
        assert!(free.label.contains("Label") && free.tags.contains("pop"));
        assert!(track("SNIP", &whole, None).preview);
        assert!(track("BLOCK", &whole, None).preview);
        assert!(track("ALLOW", &snipped, None).preview, "only a snipped stream");
        assert!(track("ALLOW", &serde_json::json!([]), None).preview, "no stream at all");
        assert!(track("ALLOW", &whole, Some(230_000)).preview, "longer than what is sent");
        assert!(!track("ALLOW", &whole, Some(202_000)).preview);
    }

    /// SoundCloud's audio comes in pieces, and yt-dlp's last word of a piece that
    /// wouldn't come is the same whatever SoundCloud answered: "fragment 1 not found".
    /// The line before says which: "Too Many Requests" is SoundCloud's limit (its gate's
    /// to hold), read as an ordinary failure while only the last line was read; 403 and
    /// 404 are SoundCloud's for now, not the track gone for good.
    #[test]
    fn a_piece_that_wont_come_is_judged_by_the_status_before_it() {
        use crate::resilience::Fault;
        let said = |status: &str| format!("WARNING: something else\nERROR: [download] Got error: HTTP Error {status}. Giving up after 3 retries\nERROR: fragment 1 not found, unable to continue\n");
        let too_many = said("429: Too Many Requests");
        let lines = error_lines(&too_many);
        assert_eq!(lines.len(), 2);
        // What was read before: the last line alone, which names no limit.
        assert_eq!(refusal_of(lines[1]), None);
        assert_eq!(refused_in(&lines), Some(crate::limits::Why::TooMany));
        let (fault, telling) = judged(&lines, true).unwrap();
        assert_eq!(fault, Fault::Refused);
        assert!(telling.contains("429"));
        assert!(reason_for(telling, true).contains("SoundCloud"), "{}", reason_for(telling, true));
        for status in ["403: Forbidden", "404: Not Found"] {
            let text = said(status);
            let lines = error_lines(&text);
            assert!(pieces_failed(&lines));
            assert_eq!(judged(&lines, true).map(|(fault, _)| fault), Some(Fault::Passing), "{status}");
        }
        // A track that is itself gone is still the track's.
        assert_eq!(judged(&["ERROR: [soundcloud] 1: Unable to download JSON metadata: HTTP Error 404: Not Found"], true).map(|(f, _)| f), Some(Fault::Gone));
        assert_eq!(judged(&["ERROR: [youtube] abc: Private video. Sign in if you've been granted access to this video"], false).map(|(f, _)| f), Some(Fault::Gone));
        assert_eq!(judged(&["ERROR: [youtube] abc: Video unavailable. Try again later"], false).map(|(f, _)| f), Some(Fault::Passing));
        assert_eq!(judged(&[], true), None);
        // No more than the last few lines are kept.
        let many: String = (0..40).map(|i| format!("ERROR: line {i}\n")).collect();
        let kept = error_lines(&many);
        assert_eq!((kept.len(), kept[0], kept[ERROR_LINES - 1]), (ERROR_LINES, "ERROR: line 32", "ERROR: line 39"));
    }

    /// What is kept on this PC of yt-dlp's words: no signed address, nothing of where
    /// this PC keeps things, and no line without end.
    #[test]
    fn what_is_kept_of_an_error_has_no_signed_address_and_no_place_on_this_pc() {
        let kept = plain("ERROR: unable to download https://cf-hls-media.sndcdn.com/media/0/31762/abc.128.mp3?Policy=eyJTdGF0&Signature=Zm9v&Key-Pair-Id=APKA (HTTP Error 403: Forbidden)");
        assert_eq!(kept, "ERROR: unable to download https://cf-hls-media.sndcdn.com/\u{2026} (HTTP Error 403: Forbidden)");
        assert_eq!(plain("ERROR: see https://soundcloud.com"), "ERROR: see https://soundcloud.com");
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| h.to_string_lossy().into_owned()).filter(|h| h.len() > 3) {
            let kept = plain(&format!("ERROR: unable to open {home}/bank/a.audio"));
            assert!(!kept.contains(&home) && kept.contains("~/bank/a.audio"), "{kept}");
        }
        let long = plain(&"ERROR: \u{e9}".repeat(400));
        assert!(long.chars().count() <= ERROR_LINE + 1 && long.ends_with('\u{2026}'));
    }

    /// Fetched for the bank alone (ahead of its turn), a song kept
    /// out of what plays by itself this session isn't asked for, nor one whose service
    /// isn't answering, but as that service's trial. Judged by whoever asks, before any
    /// download is begun: nothing is asked at all.
    #[test]
    fn a_song_kept_out_or_of_a_service_not_answering_is_not_fetched_for_the_bank() {
        use crate::resilience::{Failure, Fault, Provider};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        crate::resilience::testing::fresh();
        FAKE_PAGES.lock().unwrap().push(("keptout0001".into(), "echo some audio".into()));
        FAKE_PAGES.lock().unwrap().push(("tracks/9930001".into(), "echo some audio".into()));
        let asked = |page: &str| FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == page).count();
        let wait = |cache: &Cache| {
            let begun = std::time::Instant::now();
            while !cache.done.load(Ordering::Relaxed) && begun.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        keep_out("yt_keptout0001");
        let cache = ensure(Source::Video("keptout0001".into(), None));
        assert!(cache.done.load(Ordering::Relaxed), "a download was begun for a song kept out");
        assert_eq!(*cache.fault.lock().unwrap(), Some(Failure::of(Provider::YouTube, Fault::Gone)));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(asked("keptout0001"), 0);
        // Let in again (it played, pressed by the listener): fetched as any song.
        let_in("yt_keptout0001");
        let cache = ensure(Source::Video("keptout0001".into(), None));
        wait(&cache);
        assert!(asked("keptout0001") == 1 && cache.bytes.load(Ordering::Relaxed) > 0);
        // SoundCloud's breaker open: not asked for the bank, but as its trial.
        for i in 0..crate::resilience::TRIP {
            crate::resilience::failed(&format!("soundcloud:opens{i}"), Failure::of(Provider::SoundCloud, Fault::Passing), true, None);
        }
        let source = Source::Video("soundcloud:9930001".into(), None);
        let cache = ensure(source.clone());
        assert!(cache.done.load(Ordering::Relaxed));
        assert_eq!(*cache.fault.lock().unwrap(), Some(Failure::of(Provider::SoundCloud, Fault::Held)));
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(asked("tracks/9930001"), 0);
        assert_eq!(bank_as_trial(&source, Duration::from_secs(20), &AtomicBool::new(false), &|| {}), Tried::Came);
        assert_eq!(asked("tracks/9930001"), 1, "a trial asks once");
        // (Here now: nothing more goes out, and nothing new is known of the service.)
        assert!(matches!(bank_as_trial(&source, Duration::from_secs(20), &AtomicBool::new(false), &|| {}), Tried::Unsaid(_)));
        assert_eq!(asked("tracks/9930001"), 1);
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| page != "keptout0001" && page != "tracks/9930001");
        for key in ["keptout0001", "soundcloud:9930001"] {
            let source = Source::Video(key.into(), None);
            banked(|set| set.remove(&key_of(&source)));
            let _ = std::fs::remove_file(bank().join(format!("{}.audio", key_of(&source))));
            let _ = std::fs::remove_file(bank().join(format!("{}.ok", key_of(&source))));
        }
    }

    fn trial_setup() -> std::sync::MutexGuard<'static, ()> {
        let lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        crate::resilience::testing::fresh();
        lock
    }

    fn trial_cleanup(ids: &[&str]) {
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| !ids.contains(&page.as_str()));
        for id in ids {
            let key = key_of(&Source::Video((*id).into(), None));
            banked(|set| set.remove(&key));
            for ext in ["audio", "ok", "id"] {
                let _ = std::fs::remove_file(bank().join(format!("{key}.{ext}")));
            }
        }
    }

    /// A trial is one try of the service it tries: one yt-dlp started, no other way, no
    /// second go, and nothing standing in. (It was the quick way, the thorough way and
    /// again, then another upload or SoundCloud's in its place: a whole file from
    /// those, and YouTube's breaker closed though YouTube never sent a thing.)
    #[test]
    fn a_trial_is_one_try_and_nothing_stands_in_for_it() {
        let _lock = trial_setup();
        let id = "trialonce01";
        FAKE_PAGES.lock().unwrap().push((id.into(), "echo ERROR: nothing came 1>&2 && exit 1".into()));
        // (What would stand in for it, were anything asked: another upload, found by
        // the song's name, that sends at once.)
        FAKE_PAGES.lock().unwrap().push(("ytsearch1:Trial Once Artist".into(), "echo a stand-in".into()));
        let starts = || FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == id).count();
        let others = || FAKE_ASKED.lock().unwrap().iter().filter(|p| p.contains("Trial Once Artist")).count();
        let source = Source::Video(id.into(), Some(("Trial Once Artist - Trial Once Song".into(), 200)));
        let tried = bank_as_trial(&source, Duration::from_secs(20), &AtomicBool::new(false), &|| {});
        assert!(matches!(&tried, Tried::Failed(f, _) if f.provider == Some(crate::resilience::Provider::YouTube)), "{tried:?}");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((starts(), others()), (1, 0), "asked more than once, or of another upload");
        assert!(!is_here(&source) && !ACTIVE.lock().unwrap().iter().any(|(k, _)| *k == key_of(&source)));
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| !page.starts_with("ytsearch1:Trial Once Artist"));
        trial_cleanup(&[id]);
    }

    /// A trial let go of (cancelled, or out of time) ends: its yt-dlp is stopped, and
    /// the song is no longer listed as coming. (It ran on, its key kept.)
    #[test]
    fn a_trial_let_go_of_stops_its_download() {
        let _lock = trial_setup();
        let id = "trialstop01";
        let late = std::env::temp_dir().join(format!("nb-trial-late-{}", std::process::id()));
        let _ = std::fs::remove_file(&late);
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(30), Duration::from_secs(30)));
        FAKE_PAGES.lock().unwrap().push((id.into(), slowly(&["wait 3", &format!("echo late > \"{}\"", late.display())])));
        let source = Source::Video(id.into(), None);
        let stop = Arc::new(AtomicBool::new(false));
        let (theirs, stops) = (source.clone(), stop.clone());
        let fetching = std::thread::spawn(move || bank_as_trial(&theirs, Duration::from_secs(20), &stops, &|| {}));
        let begun = std::time::Instant::now();
        while !FAKE_ASKED.lock().unwrap().iter().any(|p| p == id) && begun.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, Ordering::Relaxed);
        assert!(matches!(fetching.join().unwrap(), Tried::Unsaid(_)));
        let begun = std::time::Instant::now();
        while ACTIVE.lock().unwrap().iter().any(|(k, _)| *k == key_of(&source)) && begun.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!ACTIVE.lock().unwrap().iter().any(|(k, _)| *k == key_of(&source)), "still listed as coming");
        std::thread::sleep(Duration::from_secs(4));
        assert!(!late.exists(), "its download ran on after it was let go of");
        let asked = FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == id).count();
        *GUARD_WAITS.lock().unwrap() = None;
        assert_eq!(asked, 1);
        trial_cleanup(&[id]);
    }

    /// A download let go of between its yt-dlp starting and being noted down, when there
    /// is none to end yet, still ends at once. (It ran on: nothing looked again.)
    #[test]
    fn a_download_let_go_of_as_it_starts_is_stopped() {
        let _lock = trial_setup();
        let id = "letgostart1";
        let late = std::env::temp_dir().join(format!("nb-letgo-late-{}", std::process::id()));
        let _ = std::fs::remove_file(&late);
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(30), Duration::from_secs(30)));
        FAKE_PAGES.lock().unwrap().push((id.into(), slowly(&["wait 3", &format!("echo late > \"{}\"", late.display())])));
        let cache = Arc::new(Cache { trial: AtomicBool::new(true), ..job("letgo") });
        // (Held, so it can't be noted down until it has been let go of.)
        let noted = cache.proc.lock().unwrap();
        let theirs = cache.clone();
        let filling = std::thread::spawn(move || fill(&theirs, &Source::Video(id.into(), None), true));
        let begun = std::time::Instant::now();
        while !FAKE_ASKED.lock().unwrap().iter().any(|p| p == id) && begun.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(noted.is_none() && FAKE_ASKED.lock().unwrap().iter().any(|p| p == id), "it never started");
        cache.cancel.store(true, Ordering::Relaxed);
        drop(noted);
        filling.join().unwrap();
        let ran_on = late.exists();
        *GUARD_WAITS.lock().unwrap() = None;
        trial_cleanup(&[id]);
        let _ = (std::fs::remove_file(&late), std::fs::remove_file(&cache.path));
        assert!(!ran_on, "its download ran on after it was let go of");
    }

    /// A slow file passes: the trial goes on for as long as it keeps coming, its holder
    /// told now and then, and is answered once the whole file is in the bank. One that
    /// breaks off partway is the service's failure, never an answer (some of it here
    /// when the time was up counted as one), and never this PC's doing.
    #[test]
    fn a_slow_trial_passes_whole_and_one_that_breaks_off_does_not() {
        use crate::resilience::{Failure, Fault, Provider};
        let _lock = trial_setup();
        let (slow, breaks) = ("trialslow01", "trialbrok01");
        FAKE_PAGES.lock().unwrap().push((slow.into(), slowly(&["echo the first of it", "wait 1", "echo more of it", "wait 1", "echo the last of it"])));
        FAKE_PAGES.lock().unwrap().push((breaks.into(), slowly(&["echo the first of it", "wait 1", "exit 1"])));
        // (The download's own guard is not what this is about: see `GUARD_WAITS`.)
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(30), Duration::from_secs(30)));
        let beats = std::sync::atomic::AtomicUsize::new(0);
        let source = Source::Video(slow.into(), None);
        assert_eq!(bank_as_trial(&source, Duration::from_secs(30), &AtomicBool::new(false), &|| {
            beats.fetch_add(1, Ordering::Relaxed);
        }), Tried::Came);
        assert!(is_here(&source) && beats.load(Ordering::Relaxed) >= 1, "its holder was never told it was still coming");
        let source = Source::Video(breaks.into(), None);
        let tried = bank_as_trial(&source, Duration::from_secs(30), &AtomicBool::new(false), &|| {});
        assert!(matches!(&tried, Tried::Failed(f, _) if *f == Failure::of(Provider::YouTube, Fault::Passing)), "{tried:?}");
        assert!(!is_here(&source));
        *GUARD_WAITS.lock().unwrap() = None;
        trial_cleanup(&[slow, breaks]);
    }

    /// What the bank's own drive wouldn't take is this PC's doing: said so, the
    /// download stopped, and nothing held against the service.
    #[test]
    fn a_song_the_drive_wont_take_is_not_the_services_failure() {
        let _lock = trial_setup();
        let id = "trialdisk01";
        FAKE_PAGES.lock().unwrap().push((id.into(), "echo some audio".into()));
        let source = Source::Video(id.into(), None);
        *FAKE_DISK_FULL.lock().unwrap() = Some(key_of(&source));
        let tried = bank_as_trial(&source, Duration::from_secs(20), &AtomicBool::new(false), &|| {});
        *FAKE_DISK_FULL.lock().unwrap() = None;
        assert_eq!(tried, Tried::Unsaid(WONT_WRITE.into()));
        assert!(!is_here(&source));
        // (And for a song fetched as any other: its fault is this PC's.)
        *FAKE_DISK_FULL.lock().unwrap() = Some(key_of(&source));
        let cache = ensure(source.clone());
        let begun = std::time::Instant::now();
        while !cache.done.load(Ordering::Relaxed) && begun.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        *FAKE_DISK_FULL.lock().unwrap() = None;
        assert_eq!(*cache.fault.lock().unwrap(), Some(crate::resilience::Failure::OWN));
        let asked = FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == id).count();
        assert_eq!(asked, 2, "asked again, another way, of a drive that is full");
        trial_cleanup(&[id]);
    }

    /// The home folder is taken out of the whole text before anything else: a name
    /// with a space in it was split into words first and got through, and so did one
    /// written with the other slash, or (on Windows) in another case.
    #[test]
    fn a_home_with_a_space_or_the_other_slash_is_not_kept() {
        let said = "ERROR: unable to open for writing: [Errno 13] 'C:\\Users\\Ada Lovelace\\AppData\\bank\\a.audio'";
        let kept = plain_with(said, Some("C:\\Users\\Ada Lovelace"), true);
        assert_eq!(kept, "ERROR: unable to open for writing: [Errno 13] '~\\AppData\\bank\\a.audio'");
        // The other slash, another case, and backslashes doubled inside quotes.
        for said in ["ERROR: C:/Users/Ada Lovelace/bank/a.audio is gone", "ERROR: c:\\users\\ADA LOVELACE\\bank\\a.audio is gone", "ERROR: 'C:\\\\Users\\\\Ada Lovelace\\\\bank\\\\a.audio' is gone"] {
            let kept = plain_with(said, Some("C:\\Users\\Ada Lovelace"), true);
            assert!(!kept.to_lowercase().contains("lovelace") && !kept.to_lowercase().contains("ada") && kept.contains('~'), "{kept}");
        }
        // Elsewhere case counts: another folder is another folder. A trailing slash on
        // the home is nothing; a home that names nobody is left alone.
        assert_eq!(plain_with("ERROR: /Users/Grace Hopper/Library/a.audio", Some("/Users/Grace Hopper/"), false), "ERROR: ~/Library/a.audio");
        assert_eq!(plain_with("ERROR: /users/grace hopper/a.audio", Some("/Users/Grace Hopper"), false), "ERROR: /users/grace hopper/a.audio");
        assert_eq!(plain_with("ERROR: / is full", Some("/"), false), "ERROR: / is full");
        assert_eq!(plain_with("ERROR: caf\u{e9} /home/zo\u{eb} b/x", Some("/home/zo\u{eb} b"), false), "ERROR: caf\u{e9} ~/x");
        // Two folders called home (a shell on Windows sets both) are both taken out,
        // the one inside the other whole.
        let homes = ["C:\\Users\\Ada Lovelace".to_owned(), "D:\\Home\\Ada".to_owned(), "C:\\Users\\Ada Lovelace\\msys home".to_owned()];
        assert_eq!(plain_of("ERROR: C:/Users/Ada Lovelace/msys home/a.audio, d:/home/ADA/b.audio, C:\\Users\\Ada Lovelace\\c.audio", &homes, true), "ERROR: ~/a.audio, ~/b.audio, ~\\c.audio");
        assert_eq!(plain_of("ERROR: /home/ada/a.audio", &[], false), "ERROR: /home/ada/a.audio");
        // And what the video side keeps goes through the same.
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(|h| h.to_string_lossy().into_owned()).filter(|h| h.trim_end_matches(['/', '\\']).chars().count() > 3) {
            let other = if home.contains('\\') { home.replace('\\', "/") } else { home.replace('/', "\\") };
            let kept = plain(&format!("ERROR: {home}/video/a b.video and {other}/video/c.video"));
            assert!(!kept.contains(&home) && !kept.contains(&other), "{kept}");
        }
    }

    /// A SoundCloud download whose pieces wouldn't come is asked once more, with a
    /// fresh playlist, and no more than once; after "Too Many Requests" not at all.
    #[test]
    fn a_soundcloud_download_whose_pieces_wont_come_is_asked_once_more() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(30), Duration::from_secs(30)));
        let then = if cfg!(windows) { "&" } else { ";" };
        let quote = if cfg!(windows) { "" } else { "'" };
        let fails = |status: &str| format!("echo {quote}ERROR: [download] Got error: HTTP Error {status}. Giving up after 3 retries{quote} 1>&2 {then} echo {quote}ERROR: fragment 1 not found, unable to continue{quote} 1>&2 {then} exit 1");
        let asked = |page: &str| FAKE_ASKED.lock().unwrap().iter().filter(|p| p.as_str() == page).count();
        FAKE_PAGES.lock().unwrap().push(("tracks/990101".into(), fails("403: Forbidden")));
        FAKE_PAGES.lock().unwrap().push(("tracks/990102".into(), fails("429: Too Many Requests")));
        let cache = job("sc-pieces-403");
        assert!(fill_by(&cache, &Source::Video("soundcloud:990101".into(), None), true, &mut Vec::new()).is_none());
        assert_eq!(asked("tracks/990101"), 2, "once, and once more");
        assert_eq!(*cache.why.lock().unwrap(), SOUND_PIECES_FAILED);
        assert_eq!(*cache.fault.lock().unwrap(), Some(crate::resilience::Failure::of(crate::resilience::Provider::SoundCloud, crate::resilience::Fault::Passing)), "one failure, the service's");
        assert!(!crate::limits::SOUNDCLOUD.limited());
        let cache = job("sc-pieces-429");
        assert!(fill_by(&cache, &Source::Video("soundcloud:990102".into(), None), true, &mut Vec::new()).is_none());
        assert_eq!(asked("tracks/990102"), 1, "asked again after a limit");
        assert!(crate::limits::SOUNDCLOUD.limited(), "a limit said of a piece didn't close SoundCloud's gate");
        assert_eq!(cache.fault.lock().unwrap().map(|f| f.fault), Some(crate::resilience::Fault::Refused));
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        *GUARD_WAITS.lock().unwrap() = None;
        FAKE_PAGES.lock().unwrap().retain(|(page, _)| !page.starts_with("tracks/99010"));
    }

    /// A download as `fill` is given it, into a file of its own.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn job(name: &str) -> Cache {
        let path = std::env::temp_dir().join(format!("noobify-test-{name}-{}.audio", std::process::id()));
        Cache { path, bytes: Default::default(), done: AtomicBool::new(false), why: Default::default(), cancel: Default::default(), proc: Default::default(), whole: AtomicBool::new(false), offline: Default::default(), ..Default::default() }
    }

    /// Runs `fill` with `fake` for yt-dlp, its guard waiting `waits` (for the first
    /// bytes, and for more) or else as usual; how long it took.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn fill_with(cache: &Cache, fake: &str, waits: Option<(Duration, Duration)>) -> Duration {
        *FAKE_DOWNLOAD.lock().unwrap() = Some(fake.to_owned());
        *GUARD_WAITS.lock().unwrap() = waits;
        let begun = std::time::Instant::now();
        fill(cache, &Source::Video("test".into(), None), true);
        *GUARD_WAITS.lock().unwrap() = None;
        let _ = std::fs::remove_file(&cache.path);
        begun.elapsed()
    }

    /// The fake download that hangs: says nothing for about a minute, holding the pipe
    /// from a process of its own (as yt-dlp's launcher does), unless it is stopped.
    #[cfg(windows)]
    const HANGS: &str = "ping -n 60 127.0.0.1 >nul";
    /// Well short of `HANGS` ending by itself: a download done by then was stopped, not
    /// waited on. (Not a measure of how quickly: these tests share the PC with the rest
    /// of the suite and whatever else runs on it, so a stop that takes a second and a
    /// half on its own now and then takes several.)
    #[cfg(windows)]
    const STOPPED_BY: Duration = Duration::from_secs(30);
    /// The guard's wait where it must not be what stops a download: as long as the
    /// test gives it, so only a download not stopped otherwise ever meets it (starting
    /// the fake one, or ending it, takes seconds now and then on a busy PC, longer
    /// than the guard's usual wait in a test).
    #[cfg(windows)]
    const UNHURRIED: Duration = STOPPED_BY;

    // (One test, as the fake download is shared by all of them.)
    #[cfg(windows)]
    #[test]
    fn a_download_that_hangs_is_stopped_and_only_a_whole_one_is_kept() {
        // (YouTube not held by another test meanwhile: the fake download passes its gate.)
        let _lock = crate::limits::tests::lock();
        // Sends nothing: stopped, saying why, rather than waited on for good.
        let silent = job("silent");
        let took = fill_with(&silent, HANGS, None);
        assert!(took < STOPPED_BY, "took {took:?}");
        assert_eq!((silent.bytes.load(Ordering::Relaxed), silent.whole.load(Ordering::Relaxed)), (0, false));
        assert_eq!(*silent.why.lock().unwrap(), "YouTube didn't send this song in time");
        // Sends a little, then stalls: stopped, and what came is not the whole song.
        // (However long its first bytes take to come.)
        let stalled = job("stalled");
        let took = fill_with(&stalled, &format!("echo some audio & {HANGS}"), Some((UNHURRIED, STALLED)));
        assert!(took < STOPPED_BY, "took {took:?}");
        assert!(stalled.bytes.load(Ordering::Relaxed) > 0 && !stalled.whole.load(Ordering::Relaxed));
        // Sends it all and finishes: whole.
        let whole = job("whole");
        fill_with(&whole, "echo all of the audio", Some((UNHURRIED, UNHURRIED)));
        assert!(whole.bytes.load(Ordering::Relaxed) > 0 && whole.whole.load(Ordering::Relaxed));
        // Let go of while it says nothing: stopped then, by being let go of, not later
        // by the guard once it has waited its time for the first bytes.
        let dropped = Arc::new(job("dropped"));
        *FAKE_DOWNLOAD.lock().unwrap() = Some(HANGS.into());
        *GUARD_WAITS.lock().unwrap() = Some((UNHURRIED, UNHURRIED));
        let running = dropped.clone();
        let filling = crate::pool::spawn(move || fill(&running, &Source::Video("test".into(), None), true));
        // (Let go of once it is under way, however long starting it takes here.)
        let begun = std::time::Instant::now();
        while dropped.proc.lock().unwrap().is_none() && begun.elapsed() < STOPPED_BY {
            std::thread::sleep(Duration::from_millis(10));
        }
        dropped.cancel.store(true, Ordering::Relaxed);
        if let Some(child) = dropped.proc.lock().unwrap().as_mut() {
            crate::procs::kill(child);
        }
        filling.join().unwrap();
        assert!(begun.elapsed() < STOPPED_BY, "took {:?}", begun.elapsed());
        assert_eq!(*dropped.why.lock().unwrap(), "", "stopped by the guard, not by being let go of");
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        *GUARD_WAITS.lock().unwrap() = None;
        let _ = std::fs::remove_file(&dropped.path);
    }

    /// A download only the bank wants reads nothing more while a song is getting ready
    /// to be heard, and goes on after it; the song being played never waits here.
    #[test]
    fn a_download_under_way_makes_room_for_the_song_clicked() {
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        BACKGROUND_GATE.store(true, Ordering::Relaxed);
        let clicked = crate::jobs::song_waited();
        let (cache, held) = (Arc::new(job("makes-room")), Arc::new(AtomicBool::new(false)));
        let began = std::time::Instant::now();
        let waiting = {
            let (cache, held) = (cache.clone(), held.clone());
            std::thread::spawn(move || give_way(&cache, &held))
        };
        std::thread::sleep(Duration::from_millis(400));
        assert!(!waiting.is_finished() && held.load(Ordering::Relaxed), "read on beside the song clicked");
        // (The song clicked is this one after all: at once.)
        cache.playing.store(true, Ordering::Relaxed);
        waiting.join().unwrap();
        assert!(!held.load(Ordering::Relaxed) && began.elapsed() < GIVES_WAY_MOST);
        drop(clicked);
        BACKGROUND_GATE.store(false, Ordering::Relaxed);
    }

    /// On a slow line a song of the queue that has barely begun is dropped for the one
    /// clicked, and asked for again after; on a quick line, or with much of it here, it
    /// is only held back.
    #[test]
    fn a_song_got_ready_on_a_slow_line_is_dropped_for_the_one_clicked() {
        let secs = Duration::from_secs;
        assert!(drops_for_a_click(0, secs(0)) && drops_for_a_click(120 * 1024, secs(2)));
        assert!(!drops_for_a_click(900 * 1024, secs(2)), "a quick line");
        assert!(!drops_for_a_click(1200 * 1024, secs(20)), "much of it here");
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        with_fresh_checks(|| {
            let source = Source::Video("slowQueue01".into(), None);
            let key = key_of(&source);
            FAKE_PAGES.lock().unwrap().push(("slowQueue01".into(), format!("echo some audio of it{}{}", if cfg!(windows) { "&" } else { ";" }, slowly(&["wait 5"]))));
            let asked = || FAKE_ASKED.lock().unwrap().iter().filter(|p| *p == "slowQueue01").count();
            // (The tests beside this one ask a lot, and change what is wanted ahead.)
            let until = |what: &str, met: &dyn Fn() -> bool| {
                let began = std::time::Instant::now();
                while !met() {
                    assert!(began.elapsed() < Duration::from_secs(30), "{what}");
                    ASKS.lock().unwrap().clear();
                    AHEAD.lock().unwrap().push(key.clone());
                    std::thread::sleep(Duration::from_millis(10));
                }
            };
            BACKGROUND_GATE.store(true, Ordering::Relaxed);
            AHEAD.lock().unwrap().push(key.clone());
            bank_ahead(source);
            // (Looked at in its list, never held: one somebody holds is not let go of.)
            let going = |begun: bool| ACTIVE.lock().unwrap().iter().any(|(k, c)| *k == key && !c.cancel.load(Ordering::Relaxed) && (!begun || c.bytes.load(Ordering::Relaxed) > 0));
            until("never begun", &|| going(true));
            let clicked = crate::jobs::song_waited();
            until("read on beside the song clicked", &|| !going(false));
            assert_eq!(asked(), 1);
            drop(clicked);
            until("not begun again", &|| asked() == 2);
            BACKGROUND_GATE.store(false, Ordering::Relaxed);
        });
    }

    /// A quick line starts a song on its first second or two; a slow one waits for as
    /// much as ever, so it doesn't start only to run dry.
    #[test]
    fn a_song_starts_on_less_only_when_the_line_outruns_it() {
        let dir = std::env::temp_dir().join(format!("nb-start-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let enough = |file: &std::path::Path, here: u64, ms: u64, came: u64| Start { since: Some((std::time::Instant::now() - Duration::from_millis(ms), came)), index: None }.enough(file, here);
        let webm = dir.join("webm");
        std::fs::write(&webm, b"\x1a\x45\xdf\xa3 and what comes after it").unwrap();
        assert!(!enough(&webm, 31 * 1024, 200, 0), "too little of it");
        assert!(enough(&webm, 40 * 1024, 400, 8 * 1024), "80 KB a second");
        assert!(!enough(&webm, 90 * 1024, 3_000, 8 * 1024), "27 KB a second");
        assert!(!enough(&webm, 90 * 1024, 10, 0), "no telling how quick it is yet");
        assert!(enough(&webm, 96 * 1024, 10, 0));
        // An M4A, its index ending at 46,000 bytes, or at 110,000: only with all of that
        // and some sound, however much else is here.
        let box_of = |size: u32, name: &[u8; 4]| [&size.to_be_bytes()[..], name].concat();
        for (index, least, sure) in [(46_000u32, 62_384, 98_304), (110_000, 126_384, 142_768)] {
            let m4a = dir.join(format!("m4a{index}"));
            let mut bytes = [box_of(24, b"ftyp"), vec![0; 16], box_of(index - 24, b"moov")].concat();
            std::fs::write(&m4a, &bytes).unwrap();
            assert!(!enough(&m4a, 200_000, 200, 0), "the index's size isn't here yet");
            bytes.resize(200, 0);
            std::fs::write(&m4a, &bytes).unwrap();
            assert_eq!(index_of(&m4a), Index::Ends(index.into()));
            assert!(!enough(&m4a, least - 1, 200, 0) && enough(&m4a, least, 200, 0), "{index}");
            assert!(!enough(&m4a, sure - 1, 60_000, 0) && enough(&m4a, sure, 60_000, 0), "{index}, a slow line");
        }
        // Told by nothing (its index at the end, damaged, something else, not there): as
        // much as ever.
        let late = [box_of(24, b"ftyp"), vec![0; 16], box_of(9_000, b"mdat"), vec![0; 90]].concat();
        let wild = [box_of(24, b"ftyp"), vec![0; 16], box_of(u32::MAX, b"moov"), vec![0; 90]].concat();
        for (name, bytes) in [("late", late), ("wild", wild), ("mp3", b"ID3\x04 and what comes after it".to_vec())] {
            let file = dir.join(name);
            std::fs::write(&file, bytes).unwrap();
            assert!(!enough(&file, 95 * 1024, 200, 0) && enough(&file, 96 * 1024, 60_000, 0), "{name}");
        }
        assert!(!enough(&dir.join("gone"), 95 * 1024, 200, 0) && enough(&dir.join("gone"), 96 * 1024, 60_000, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A song of `secs` made by ffmpeg with these arguments, or none where it can't be run.
    pub(super) fn made(name: &str, secs: u32, args: &[&str]) -> Option<Vec<u8>> {
        let file = std::env::temp_dir().join(format!("nb-made-{}-{name}", std::process::id()));
        let noise = format!("anoisesrc=d={secs}:r=44100:a=0.2:seed=7");
        let ran = tool("ffmpeg").args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &noise]).args(args).arg(&file).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let song = ran.is_ok_and(|s| s.success()).then(|| std::fs::read(&file).unwrap());
        let _ = std::fs::remove_file(&file);
        song
    }

    /// Plays `song`, its file arriving at `rate` bytes a second, until it ends or `most`
    /// frames of it were heard: what came of it, the frames heard, and what was said.
    fn played(name: &str, song: &[u8], rate: usize, staged: bool, most: u64) -> (Result<(), String>, u64, Vec<String>) {
        let path = std::env::temp_dir().join(format!("nb-played-{}-{name}.audio", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        let cache = Cache { path: path.clone(), ..Default::default() };
        let ctl = Arc::new(Ctl { staged: AtomicBool::new(staged), lane: crate::output::Lane::Preview, ..Default::default() });
        // (Its length isn't asked for.)
        ctl.unprobable.store(true, Ordering::Relaxed);
        let speakers = crate::output::tests::Listening::to_previews();
        let said = Mutex::new(Vec::new());
        let on = |event: Event| {
            let word = match event {
                Event::Playing(_) => "playing",
                Event::Paused(_) => {
                    ctl.stop.store(true, Ordering::SeqCst);
                    "ready"
                }
                Event::Ended => "ended",
                _ => "something else",
            };
            said.lock().unwrap().push(word.to_owned());
        };
        let over = AtomicBool::new(false);
        let came = std::thread::scope(|scope| {
            scope.spawn(|| {
                use std::io::Write;
                let mut file = std::fs::File::options().append(true).open(&path).unwrap();
                let began = std::time::Instant::now();
                for part in song.chunks(4096) {
                    file.write_all(part).unwrap();
                    let here = cache.bytes.fetch_add(part.len() as u64, Ordering::Relaxed) + part.len() as u64;
                    std::thread::sleep(Duration::from_secs_f64(here as f64 / rate as f64).saturating_sub(began.elapsed()));
                    if over.load(Ordering::Relaxed) {
                        return;
                    }
                }
                cache.whole.store(true, Ordering::Relaxed);
                cache.done.store(true, Ordering::Relaxed);
            });
            scope.spawn(|| {
                while !over.load(Ordering::Relaxed) {
                    if speakers.heard() >= most {
                        ctl.stop.store(true, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
            });
            let mut waited = crate::jobs::song_waited();
            let came = stream(&cache, &ctl, &Arc::new(AtomicU32::new(0)), &|_| false, &on, &mut waited);
            over.store(true, Ordering::Relaxed);
            came
        });
        let _ = std::fs::remove_file(&path);
        (came, speakers.heard(), said.into_inner().unwrap())
    }

    /// A real M4A on a slow line: its index alone is more than the least a song starts
    /// on, and ffmpeg gives up on one cut off. It waits for all of it, and plays.
    #[test]
    fn an_m4a_waits_for_its_whole_index() {
        let Some(song) = made("front.m4a", 240, &["-c:a", "aac", "-b:a", "64k", "-movflags", "+faststart"]) else { return };
        let index = song.windows(4).position(|w| w == b"mdat").unwrap();
        assert!(index > 40_000, "{index}");
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (came, heard, said) = played("front", &song, 60 * 1024, false, 48_000);
        assert_eq!(came, Ok(()));
        assert!(heard >= 48_000 && said.iter().any(|w| w == "playing"), "{heard} frames, {said:?}");
    }

    /// A song the decoder can't read yet, while its download goes on well (its index is
    /// the last to come), is tried again as more arrives, never failed for it: it plays
    /// from its start to its end; got ready for a switch, it is ready.
    #[test]
    fn a_decoder_that_gives_up_early_is_begun_again_as_more_comes() {
        let Some(song) = made("late.m4a", 20, &["-c:a", "aac", "-b:a", "128k"]) else { return };
        let last = song.windows(4).position(|w| w == b"moov").unwrap();
        assert!(last > 150_000, "{last}");
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let (came, heard, said) = played("late", &song, 200 * 1024, false, u64::MAX);
        assert_eq!((came, said.last().map(String::as_str)), (Ok(()), Some("ended")));
        assert!((19 * 48_000..21 * 48_000).contains(&heard), "{heard} frames of twenty seconds heard");
        let (came, _, said) = played("latestaged", &song, 200 * 1024, true, u64::MAX);
        assert_eq!((came, said), (Ok(()), vec!["ready".to_owned()]));
    }

    /// Given up on with `had` bytes: again with twice that, at the end of the download,
    /// or as soon as the listener does something else.
    #[test]
    fn a_decoder_is_begun_again_only_with_much_more_or_all() {
        let waits = |had: u64, here: u64, done: bool, interrupted: bool| {
            let cache = Cache { bytes: here.into(), done: AtomicBool::new(done), ..Default::default() };
            let began = std::time::Instant::now();
            wait_for_more(&cache, had, &|| interrupted || began.elapsed() > Duration::from_millis(150));
            began.elapsed() > Duration::from_millis(100)
        };
        assert!(waits(50_000, 99_999, false, false));
        assert!(!waits(50_000, 100_000, false, false) && !waits(50_000, 60_000, true, false) && !waits(50_000, 60_000, false, true));
    }

    /// A song that cannot be decoded (a late-index M4A cut off before its index, garbage
    /// bytes, or a hung decoder on a complete file that never yields a frame) ends with
    /// an error rather than hanging, whether played straight or staged.
    #[test]
    fn a_song_that_cannot_be_decoded_ends_with_an_error() {
        let Some(song) = made("cut.m4a", 20, &["-c:a", "aac", "-b:a", "128k"]) else { return };
        let cut_at = song.windows(4).position(|w| w == b"moov").unwrap().min(120 * 1024);
        let cut = &song[..cut_at];
        let junk = vec![0xA5u8; 120 * 1024];
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        for (name, bytes) in [("cut", cut), ("junk", junk.as_slice())] {
            for staged in [false, true] {
                let (came, heard, _) = played(&format!("{name}-{staged}"), bytes, 200 * 1024, staged, u64::MAX);
                assert!(came.is_err(), "{name} staged={staged}: expected error, got {came:?}");
                assert_eq!(heard, 0, "{name} staged={staged}");
            }
        }
        // Hung decoder on a complete file (`done = true`, `!following`): `watch_decoder`
        // kills the silent 30 s ffmpeg at `DECODER_WAIT_HERE` and returns an error.
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                DECODER_WAIT_HERE.set(None);
                HUNG_DECODER.set(false);
            }
        }
        DECODER_WAIT_HERE.set(Some(Duration::from_millis(400)));
        HUNG_DECODER.set(true);
        let _reset = Reset;
        for staged in [false, true] {
            let path = std::env::temp_dir().join(format!("nb-hung-{}-{staged}.audio", std::process::id()));
            std::fs::write(&path, cut).unwrap();
            let cache = Cache { path: path.clone(), bytes: (cut.len() as u64).into(), done: AtomicBool::new(true), whole: AtomicBool::new(true), ..Default::default() };
            let ctl = Arc::new(Ctl { staged: AtomicBool::new(staged), lane: crate::output::Lane::Preview, ..Default::default() });
            ctl.unprobable.store(true, Ordering::Relaxed);
            let _speakers = crate::output::tests::Listening::to_previews();
            let mut waited = crate::jobs::song_waited();
            let began = std::time::Instant::now();
            let came = stream(&cache, &ctl, &Arc::new(AtomicU32::new(0)), &|_| false, &|_| {}, &mut waited);
            let _ = std::fs::remove_file(&path);
            assert!(came.is_err(), "hung staged={staged}: expected error, got {came:?}");
            assert!(began.elapsed() < Duration::from_secs(5), "hung staged={staged} took {:?}", began.elapsed());
        }
    }

    /// A download that stalls for more than 25 s (32 s+) and then recovers plays to its
    /// end on both the growing-file (yt-dlp) path and the `address::fetch` path, instead
    /// of being killed with a false `UNREADABLE` error while the download is still alive.
    #[test]
    fn a_stalled_download_that_recovers_after_25s_plays_to_its_end() {
        use std::io::Write;
        let Some(song) = made("stall60.m4a", 60, &["-c:a", "aac", "-b:a", "64k", "-movflags", "+faststart"]) else { return };
        let split = 200 * 1024;
        assert!(song.len() > split + 50 * 1024, "song too short: {}", song.len());
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());

        // 1. Growing-file / yt-dlp streaming path: 32 s silent stall partway, then recovery.
        {
            let path = std::env::temp_dir().join(format!("nb-stall-grow-{}.audio", std::process::id()));
            std::fs::write(&path, b"").unwrap();
            let cache = Cache { path: path.clone(), ..Default::default() };
            let ctl = Arc::new(Ctl { lane: crate::output::Lane::Preview, ..Default::default() });
            ctl.unprobable.store(true, Ordering::Relaxed);
            let speakers = crate::output::tests::Listening::to_previews();
            let said = Mutex::new(Vec::new());
            let on = |event: Event| {
                let word = match event {
                    Event::Playing(_) => "playing",
                    Event::Ended => "ended",
                    _ => "other",
                };
                said.lock().unwrap().push(word.to_owned());
            };
            let over = AtomicBool::new(false);
            let came = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let mut file = std::fs::File::options().append(true).open(&path).unwrap();
                    file.write_all(&song[..split]).unwrap();
                    let _ = file.flush();
                    cache.bytes.store(split as u64, Ordering::Relaxed);
                    let stall_start = std::time::Instant::now();
                    while stall_start.elapsed() < Duration::from_secs(32) && !over.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    if over.load(Ordering::Relaxed) {
                        return;
                    }
                    file.write_all(&song[split..]).unwrap();
                    let _ = file.flush();
                    cache.bytes.store(song.len() as u64, Ordering::Relaxed);
                    cache.whole.store(true, Ordering::Relaxed);
                    cache.done.store(true, Ordering::Relaxed);
                });
                let mut waited = crate::jobs::song_waited();
                let came = stream(&cache, &ctl, &Arc::new(AtomicU32::new(0)), &|_| false, &on, &mut waited);
                over.store(true, Ordering::Relaxed);
                came
            });
            let _ = std::fs::remove_file(&path);
            let said = said.into_inner().unwrap();
            assert_eq!((came, said.last().map(String::as_str)), (Ok(()), Some("ended")), "growing-file 32s stall failed: {said:?}");
            assert!((58 * 48_000..62 * 48_000).contains(&speakers.heard()), "heard {} frames", speakers.heard());
        }

        // 2. Real `address::fetch` path: request 1 sends 200 KB then stalls until ureq's
        //    25 s global timeout; request 2 stalls until ureq's 8 s recv timeout (~33 s
        //    total stall); request 3 sends the rest and completes `whole = true`.
        {
            crate::store::test_profile();
            let _ = std::fs::create_dir_all(bank());
            let id = "stallAddr01";
            let source = Source::Video(id.into(), None);
            let path = bank().join(key_of(&source)).with_extension("audio");
            let _ = std::fs::remove_file(&path);
            std::fs::write(&path, b"").unwrap();
            let cache = Cache { path: path.clone(), ..Default::default() };
            let ctl = Arc::new(Ctl { lane: crate::output::Lane::Preview, ..Default::default() });
            ctl.unprobable.store(true, Ordering::Relaxed);
            let shut = Arc::new(AtomicBool::new(false));
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/sound?expire=4000000000", listener.local_addr().unwrap());
            let req_no = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let body = Arc::new(song.clone());
            let (s_shut, s_body, s_req) = (shut.clone(), body.clone(), req_no.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(mut sock) = stream else { return };
                    if s_shut.load(Ordering::Relaxed) {
                        return;
                    }
                    let (shut, body, req_no) = (s_shut.clone(), s_body.clone(), s_req.clone());
                    std::thread::spawn(move || {
                        let (mut head, mut b) = (Vec::new(), [0u8; 1]);
                        while !head.ends_with(b"\r\n\r\n") {
                            if sock.read(&mut b).unwrap_or(0) == 0 {
                                return;
                            }
                            head.push(b[0]);
                        }
                        let head = String::from_utf8_lossy(&head).to_lowercase();
                        let range = head.split("range: bytes=").nth(1).and_then(|r| r.split("\r\n").next()).unwrap_or("0-0");
                        let from = range.split_once('-').and_then(|(a, _)| a.parse::<usize>().ok()).unwrap_or(0);
                        let nth = req_no.fetch_add(1, Ordering::Relaxed) + 1;
                        let sleep_unless_shut = |secs: u64| {
                            let start = std::time::Instant::now();
                            while start.elapsed() < Duration::from_secs(secs) && !shut.load(Ordering::Relaxed) {
                                std::thread::sleep(Duration::from_millis(100));
                            }
                        };
                        match nth {
                            1 => {
                                let to = body.len() - 1;
                                let _ = write!(sock, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len(), body.len());
                                let _ = sock.write_all(&body[..split]);
                                let _ = sock.flush();
                                sleep_unless_shut(28);
                            }
                            2 => {
                                sleep_unless_shut(11);
                            }
                            _ => {
                                let to = body.len() - 1;
                                let rest = &body[from..=to];
                                let _ = write!(sock, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {from}-{to}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len(), rest.len());
                                let _ = sock.write_all(rest);
                                let _ = sock.flush();
                            }
                        }
                    });
                }
            });
            address::keep_url(&source, id, &url, song.len() as u64);
            let speakers = crate::output::tests::Listening::to_previews();
            let said = Mutex::new(Vec::new());
            let on = |event: Event| {
                let word = match event {
                    Event::Playing(_) => "playing",
                    Event::Ended => "ended",
                    _ => "other",
                };
                said.lock().unwrap().push(word.to_owned());
            };
            let mut file = std::fs::File::create(&cache.path).unwrap();
            let fetched_whole = AtomicBool::new(false);
            let came = std::thread::scope(|scope| {
                scope.spawn(|| {
                    let got = address::fetch(&cache, &source, &mut file);
                    fetched_whole.store(got.is_some() && cache.whole.load(Ordering::Relaxed), Ordering::Relaxed);
                    cache.done.store(true, Ordering::Relaxed);
                });
                let mut waited = crate::jobs::song_waited();
                let came = stream(&cache, &ctl, &Arc::new(AtomicU32::new(0)), &|_| false, &on, &mut waited);
                if came.is_err() {
                    cache.cancel.store(true, Ordering::Relaxed);
                    shut.store(true, Ordering::Relaxed);
                }
                came
            });
            shut.store(true, Ordering::Relaxed);
            let _ = std::fs::remove_file(&path);
            let said = said.into_inner().unwrap();
            assert_eq!((came, said.last().map(String::as_str)), (Ok(()), Some("ended")), "address::fetch 33s stall failed: {said:?}");
            assert!(fetched_whole.load(Ordering::Relaxed), "address::fetch did not complete whole");
            assert!((58 * 48_000..62 * 48_000).contains(&speakers.heard()), "heard {} frames", speakers.heard());
        }
    }

    /// Pausing while the decoder is already blocked on a dry read during a stall longer
    /// than 30 s must not kill the song; resuming plays it to its end.
    #[test]
    fn pausing_during_a_dry_stall_past_25s_resumes_and_plays_on() {
        use std::io::Write;
        let Some(song) = made("pause60.m4a", 60, &["-c:a", "aac", "-b:a", "64k", "-movflags", "+faststart"]) else { return };
        let split = 200 * 1024;
        assert!(song.len() > split + 50 * 1024);
        let _turn = crate::jobs::SONG_WAIT_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::temp_dir().join(format!("nb-pause-dry-{}.audio", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        let cache = Cache { path: path.clone(), ..Default::default() };
        let ctl = Arc::new(Ctl { lane: crate::output::Lane::Preview, ..Default::default() });
        ctl.unprobable.store(true, Ordering::Relaxed);
        let speakers = crate::output::tests::Listening::to_previews();
        let said = Mutex::new(Vec::new());
        let on = |event: Event| {
            let word = match event {
                Event::Playing(_) => "playing",
                Event::Ended => "ended",
                _ => "other",
            };
            said.lock().unwrap().push(word.to_owned());
        };
        let over = AtomicBool::new(false);
        let came = std::thread::scope(|scope| {
            scope.spawn(|| {
                let mut file = std::fs::File::options().append(true).open(&path).unwrap();
                file.write_all(&song[..split]).unwrap();
                let _ = file.flush();
                cache.bytes.store(split as u64, Ordering::Relaxed);
                // Let the decoder drain the initial 200 KB and block on a dry read.
                let wait_dry = std::time::Instant::now();
                while speakers.heard() < 15 * 48_000 && wait_dry.elapsed() < Duration::from_secs(10) && !over.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(50));
                }
                std::thread::sleep(Duration::from_secs(2));
                // Pause while blocked on the dry read, and stay stalled for 31 s.
                ctl.paused.store(true, Ordering::Relaxed);
                let stall_start = std::time::Instant::now();
                while stall_start.elapsed() < Duration::from_secs(31) && !over.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                if over.load(Ordering::Relaxed) {
                    return;
                }
                ctl.paused.store(false, Ordering::Relaxed);
                file.write_all(&song[split..]).unwrap();
                let _ = file.flush();
                cache.bytes.store(song.len() as u64, Ordering::Relaxed);
                cache.whole.store(true, Ordering::Relaxed);
                cache.done.store(true, Ordering::Relaxed);
            });
            let mut waited = crate::jobs::song_waited();
            let came = stream(&cache, &ctl, &Arc::new(AtomicU32::new(0)), &|_| false, &on, &mut waited);
            over.store(true, Ordering::Relaxed);
            came
        });
        let _ = std::fs::remove_file(&path);
        let said = said.into_inner().unwrap();
        assert_eq!((came, said.last().map(String::as_str)), (Ok(()), Some("ended")), "pause on dry stall failed: {said:?}");
        assert!((58 * 48_000..62 * 48_000).contains(&speakers.heard()), "heard {} frames", speakers.heard());
    }

    /// A slow but steadily moving decoder (16 KB every 50 ms, running past the 25 s
    /// watchdog) must never be killed because `read_guarded` advances the read counter.
    #[test]
    fn a_slow_but_moving_decoder_is_not_stopped_at_25s() {
        struct SlowPipe {
            left: usize,
        }
        impl Read for SlowPipe {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.left == 0 {
                    return Ok(0);
                }
                std::thread::sleep(Duration::from_millis(50));
                let n = buf.len().min(16 * 1024);
                buf[..n].fill(1);
                self.left -= 1;
                Ok(n)
            }
        }
        let cache = Cache { done: AtomicBool::new(true), whole: AtomicBool::new(true), ..Default::default() };
        let ctl = Ctl::default();
        let (over, reading, reads, timed_out) = (AtomicBool::new(false), AtomicBool::new(false), std::sync::atomic::AtomicU64::new(0), AtomicBool::new(false));
        let blocks = crate::pool::scope(|scope| {
            let _over = Over(&over);
            scope.spawn(|| watch_decoder(&cache, &ctl, false, DECODER_WAIT, &over, &reading, &reads, &timed_out));
            let mut pipe = SlowPipe { left: 540 }; // 540 * 50 ms = 27 s > 25 s
            let mut buf = [0u8; 16 * 1024];
            let mut count = 0usize;
            while !timed_out.load(Ordering::Relaxed) {
                let n = read_guarded(&reading, &reads, &mut pipe, &mut buf);
                if n == 0 {
                    break;
                }
                count += 1;
            }
            count
        });
        assert!(!timed_out.load(Ordering::Relaxed), "slow moving decoder timed out after {blocks} blocks");
        assert_eq!(blocks, 540);
    }

    /// Switching to Strict Play-Only while a queued `bank_ahead` job is waiting on pace
    /// stops it from making a lookup once the pace clears.
    #[test]
    fn a_switch_to_strict_during_pace_wait_stops_bank_ahead() {
        use crate::playfirst::Mode;
        struct RestoreMode;
        impl Drop for RestoreMode {
            fn drop(&mut self) {
                crate::playfirst::set_mode(Mode::Smart);
            }
        }
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let _restore = RestoreMode;
        with_fresh_checks(|| {
            crate::playfirst::set_mode(Mode::Smart);
            let id = "strictPace1";
            FAKE_PAGES.lock().unwrap().push((id.into(), "echo some audio of it".into()));
            let source = Source::Video(id.into(), None);
            let key = key_of(&source);
            // Push pace out of Calm so `bank_ahead` enters its pace-wait loop.
            for _ in 0..30 {
                asked("page");
            }
            assert_ne!(pace(), Pace::Calm);
            AHEAD.lock().unwrap().push(key.clone());
            bank_ahead(source);
            std::thread::sleep(Duration::from_millis(150));
            crate::playfirst::set_mode(Mode::Strict);
            ASKS.lock().unwrap().clear();
            let (tx, rx) = std::sync::mpsc::channel();
            crate::jobs::fetch(crate::jobs::Pri::Soon, move || tx.send(()).unwrap());
            rx.recv_timeout(Duration::from_secs(30)).unwrap();
            let asked = FAKE_ASKED.lock().unwrap().iter().filter(|p| *p == id).count();
            assert_eq!(asked, 0, "bank_ahead fetched after switching to Strict during pace wait");
            assert_eq!(checks_used(), 0, "bank_ahead spent a check after switching to Strict");
        });
    }

    /// Strict Play-Only makes zero lookups in advance (Auto DJ, queue next, nearly-over
    /// next). In Smart Play-First, an hour with clicks, Auto DJ and queue next songs may
    /// go past background work's twenty, strictly inside sixty an hour, never touching
    /// the last twenty reserved for clicks.
    #[test]
    fn auto_djs_next_song_is_one_of_the_hours_few_and_none_in_strict() {
        use crate::playfirst::{Lane, Mode, tests::{COUNTED, MODE_HERE, SPENT_FOR}};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        with_fresh_checks(|| {
            let song = |id: &str| {
                FAKE_PAGES.lock().unwrap().push((id.into(), "echo some audio of it".into()));
                let source = Source::Video(id.into(), None);
                (key_of(&source), source)
            };
            let asked = |id: &str| FAKE_ASKED.lock().unwrap().iter().filter(|p| *p == id).count();
            let drain_soon = || {
                let (tx, rx) = std::sync::mpsc::channel();
                crate::jobs::fetch(crate::jobs::Pri::Soon, move || tx.send(()).unwrap());
                rx.recv_timeout(Duration::from_secs(30)).unwrap();
            };

            // Strict Play-Only: zero lookups in advance across Auto DJ, queue and next_up.
            MODE_HERE.set(Some(Mode::Strict));
            let (_, s_seam) = song("strictSeam1");
            let (_, s_queue) = song("strictQueu1");
            let (_, s_next) = song("strictNext1");
            prebank(s_seam);
            ahead(None, vec![s_queue]);
            next_up(s_next);
            drain_soon();
            assert_eq!((asked("strictSeam1"), asked("strictQueu1"), asked("strictNext1")), (0, 0, 0), "fetched in Strict Play-Only");
            assert_eq!(checks_used(), 0, "Strict spent checks in advance");

            // Smart Play-First: clicks + Auto DJ + queue next songs in one hour.
            MODE_HERE.set(Some(Mode::Smart));
            // 5 clicks take 3 checks each (15 total).
            for n in 0..5 {
                let uri = format!("youtube:smartClk{n:03}");
                for _ in 0..3 {
                    assert!(player_check_for(Spend::Playing(&uri)).is_some());
                }
            }
            assert_eq!(checks_used(), 15);
            // Even when background work's twenty is spent (blocking View/Rest), Auto DJ
            // and queue next songs go past twenty up to 40 (leaving the last 20 intact).
            let ceiling = CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS;
            let remaining = ceiling - checks_used(); // 25 (> 20!)
            assert!(remaining > crate::playfirst::AN_HOUR);
            for i in 0..(remaining + 4) {
                let id = format!("smartDj{i:04}");
                let (key, source) = song(&id);
                SPENT_FOR.lock().unwrap().push(key.clone());
                assert!(!crate::playfirst::take(Lane::View, &key) && !crate::playfirst::take(Lane::Rest, &key));
                let trigger = |source: &Source| {
                    ASKS.lock().unwrap().clear();
                    AHEAD.lock().unwrap().clear();
                    match i % 3 {
                        0 => prebank(source.clone()),
                        1 => ahead(None, vec![source.clone()]),
                        _ => {
                            next_up(Source::File(std::path::PathBuf::new()));
                            next_up(source.clone());
                        }
                    }
                    drain_soon();
                };
                if i < remaining {
                    // (Sibling tests may clear `AHEAD` or bump `ASKS` between queuing and running.)
                    let began = std::time::Instant::now();
                    while asked(&id) == 0 && began.elapsed() < Duration::from_secs(15) {
                        trigger(&source);
                    }
                    assert_eq!(asked(&id), 1, "song {i} should prefetch inside the 40 cap");
                    assert!(COUNTED.lock().unwrap().iter().any(|k| *k == key), "song {i} counted");
                    unbank(&key);
                } else {
                    trigger(&source);
                    assert_eq!(asked(&id), 0, "song {i} must stop before the 20 reserve");
                }
                SPENT_FOR.lock().unwrap().retain(|k| *k != key);
            }
            assert_eq!(checks_used(), ceiling);
            assert_eq!(checks_left_for(Spend::Listed), 0);
            assert_eq!(checks_left(0), CHECKS_KEPT_FOR_SONGS, "the reserve of 20 must be untouched");
            // A click after the 40 cap still gets its checks from the reserve.
            assert!(player_check_for(Spend::Playing("youtube:clickAfter40")).is_some());
            MODE_HERE.set(None);
        });
    }

    /// An old match is looked at again by noobify itself: in Strict Play-Only only as
    /// the song is played, and always as one of the hour's few. Until then it plays as
    /// it is, and is looked at another time. So with a new match still to be brought in.
    #[test]
    fn an_old_match_is_looked_at_again_only_with_one_of_the_hours_few() {
        use crate::playfirst::{Mode, tests::{MODE_HERE, SPENT_FOR}};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        // Of each case, a song matched long ago, and one whose new match is still to come.
        struct Case {
            what: &'static str,
            key: String,
            query: String,
            old: Source,
            stale: Source,
            id: String,
        }
        let case = |n: usize, what: &'static str| {
            let (key, query, id) = (format!("sp-lookagain0{n}"), format!("Artist - Look Again {n}"), format!("againStale{n}"));
            let same = format!("againsame0{n}");
            let old = banked_match(&key, &query, 200, &same, &format!("m3 {query}"), &[&same]);
            let stale = Source::Video(id.clone(), None);
            for ext in ["audio", "ok", "stale"] {
                std::fs::write(bank().join(key_of(&stale)).with_extension(ext), "here").unwrap();
            }
            banked(|set| set.insert(key_of(&stale)));
            FAKE_PAGES.lock().unwrap().push((id.clone(), "echo the new one".into()));
            Case { what, key, query, old, stale, id }
        };
        let looked = |c: &Case| read(&c.key, "q") == Some(format!("{MATCHER} {}", c.query));
        let asked = |c: &Case| FAKE_ASKED.lock().unwrap().iter().any(|p| *p == c.id);
        let wanted = |c: &Case, playing: bool| {
            ASKS.lock().unwrap().clear();
            for source in [&c.old, &c.stale] {
                assert!(ensure_for(source.clone(), false, playing).done.load(Ordering::Relaxed), "{}: what is here doesn't play", c.what);
            }
        };
        // (Behind everything else: done once what was asked after them is.)
        let all_looked_at = || {
            let (tx, rx) = std::sync::mpsc::channel();
            crate::jobs::later(crate::jobs::Pri::Idle, move || tx.send(()).unwrap());
            rx.recv_timeout(Duration::from_secs(60)).unwrap();
            std::thread::sleep(Duration::from_millis(500));
        };
        let cases = [(case(0, "not played, in Strict"), Mode::Strict, false, false), (case(1, "the hour's few gone"), Mode::Smart, false, true), (case(2, "played, the hour's few gone"), Mode::Strict, true, true)];
        for (c, mode, playing, spent) in &cases {
            MODE_HERE.set(Some(*mode));
            if *spent {
                SPENT_FOR.lock().unwrap().extend([c.key.clone(), key_of(&c.stale)]);
            }
            wanted(c, *playing);
        }
        all_looked_at();
        for (c, ..) in &cases {
            assert!(!looked(c) && !asked(c), "{}: looked at {}, asked {}", c.what, looked(c), asked(c));
        }
        // With some of the hour left: as it is played, also in Strict; in the other ways
        // without.
        SPENT_FOR.lock().unwrap().retain(|k| !cases.iter().any(|(c, ..)| *k == c.key || *k == key_of(&c.stale)));
        for (c, mode, playing) in [(&cases[0].0, Mode::Strict, true), (&cases[1].0, Mode::Smart, false)] {
            MODE_HERE.set(Some(mode));
            let began = std::time::Instant::now();
            while !(looked(c) && asked(c)) && began.elapsed() < Duration::from_secs(40) {
                wanted(c, playing);
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(looked(c) && asked(c), "{mode:?}: never looked at again");
        }
        MODE_HERE.set(None);
        for (c, ..) in &cases {
            unbank(&c.key);
            unbank(&key_of(&c.stale));
        }
    }

    /// Once all 40 advance lookups of the hour are used up, advance lookups stop before
    /// the 20 reserve — and the queue keeps playing when each song's turn comes, using
    /// the reserve as a played song does.
    #[test]
    fn with_the_hours_few_spent_the_next_song_comes_as_its_turn_nears() {
        use crate::playfirst::{Mode, tests::MODE_HERE};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        with_fresh_checks(|| {
            MODE_HERE.set(Some(Mode::Smart));
            while player_check(CHECKS_KEPT_FOR_SONGS).is_some() {}
            let ceiling = CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS;
            assert_eq!((checks_used(), checks_left_for(Spend::Listed), checks_left(0)), (ceiling, 0, CHECKS_KEPT_FOR_SONGS));
            let drain_soon = || {
                let (tx, rx) = std::sync::mpsc::channel();
                crate::jobs::fetch(crate::jobs::Pri::Soon, move || tx.send(()).unwrap());
                rx.recv_timeout(Duration::from_secs(30)).unwrap();
            };
            for id in ["queueTurn41", "queueTurn42"] {
                FAKE_PAGES.lock().unwrap().push((id.into(), "echo some audio of it".into()));
                let source = Source::Video(id.into(), None);
                let asked = || FAKE_ASKED.lock().unwrap().iter().filter(|p| *p == id).count();
                ASKS.lock().unwrap().clear();
                AHEAD.lock().unwrap().clear();
                ahead(None, vec![source.clone()]);
                prebank(source.clone());
                next_up(source.clone());
                drain_soon();
                assert_eq!(asked(), 0, "{id} must not be fetched in advance past 40");
                assert_eq!(checks_left(0), CHECKS_KEPT_FOR_SONGS - usize::from(id == "queueTurn42"));

                // When its turn comes, it plays and may draw from the reserve like a click.
                let cache = ensure_for(source.clone(), true, true);
                let began = std::time::Instant::now();
                while !cache.done.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(15) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                assert!(cache.done.load(Ordering::Relaxed) && cache.bytes.load(Ordering::Relaxed) > 0, "{id} did not play");
                assert_eq!(asked(), 1, "{id} should download when its turn comes");
                assert!(player_check_for(Spend::Playing(&format!("youtube:{id}"))).is_some(), "{id} should be able to use the reserve once playing");
                let_go(cache);
                unbank(&key_of(&source));
            }
            MODE_HERE.set(None);
        });
    }

    fn read(key: &str, ext: &str) -> Option<String> {
        std::fs::read_to_string(bank().join(key).with_extension(ext)).ok().map(|s| s.trim().to_owned())
    }

    /// Of the SoundCloud tracks asked about, only those answered for sure are noted: a
    /// track that got no answer while others did (a request cut short or timed out, a
    /// "Too Many Requests" hidden among the rest) is not written down as locked, which
    /// it was, for good. One found locked is asked about again after a while. And the
    /// file as it was written before (each track `true` or `false`) still loads.
    #[test]
    fn a_soundcloud_track_is_locked_only_when_soundcloud_said_so() {
        let ask: Vec<String> = ["101", "102", "103", "104", "105", "106"].map(String::from).to_vec();
        let errors = "ERROR: [soundcloud] 102: Requested format is not available. Use --list-formats for a list of available formats\n\
            ERROR: [soundcloud] 103: Unable to download JSON metadata: HTTP Error 429: Too Many Requests\n\
            ERROR: [soundcloud] 104: Unable to download JSON metadata: HTTP Error 404: Not Found\n\
            ERROR: [soundcloud] 105: Unable to download JSON metadata: The read operation timed out";
        // (106 got no answer at all: the request was cut short.)
        assert_eq!(sound_verdicts(&ask, "101\n", errors), [("101".to_owned(), true), ("102".to_owned(), false), ("104".to_owned(), false)]);
        assert!(sound_verdicts(&ask, "", "").is_empty(), "no answer: nothing known");
        assert!(sound_verdicts(&ask, "", "ERROR: unable to download video data: HTTP Error 503").is_empty(), "an error naming no track is no track's");
        // (An id inside another's isn't that track's error.)
        assert!(sound_verdicts(&["10".to_owned()], "", "ERROR: [soundcloud] 210: Requested format is not available").is_empty());

        // Only what says so of the track locks it: a key or sign-in refused, a request
        // cut short, a page that couldn't be read, or an error never seen, say nothing.
        let ask: Vec<String> = ["301", "302", "303", "304", "305", "306", "307", "308"].map(String::from).to_vec();
        let errors = "ERROR: [soundcloud] 301: Unable to download JSON metadata: HTTP Error 401: Unauthorized\n\
            ERROR: [soundcloud] 302: Unable to download JSON metadata: HTTP Error 403: Forbidden\n\
            ERROR: [soundcloud] 303: Unable to download JSON metadata: IncompleteRead(512 bytes read, 404 more expected)\n\
            ERROR: [soundcloud] 304: Something yt-dlp never said before\n\
            ERROR: [soundcloud] 305: Unable to extract client id; please report this issue\n\
            ERROR: [soundcloud:track:id] 306: Unable to download JSON metadata: HTTP Error 404: Not Found\n\
            ERROR: [soundcloud] 307: Requested format is not available. Use --list-formats for a list of available formats\n\
            ERROR: [soundcloud] 999: Unable to download JSON metadata: HTTP Error 404: Not Found (track 308: gone)";
        assert_eq!(sound_verdicts(&ask, "", errors), [("306".to_owned(), false), ("307".to_owned(), false)]);
        for passing in ["HTTP Error 401: Unauthorized", "HTTP Error 403: Forbidden", "HTTP Error 400: Bad Request", "HTTP Error 408: Request Timeout", "<urlopen error [Errno 11001] getaddrinfo failed>", "RemoteDisconnected('Remote end closed connection without response')", "IncompleteRead(0 bytes read)", "Unable to extract client id", "who knows"] {
            assert!(!sound_locked(&format!("ERROR: [soundcloud] 1: {passing}")), "{passing}");
        }
        for locked in ["Requested format is not available", "This track is DRM protected", "HTTP Error 404: Not Found", "This track is not available in your country", "This track was removed", "This track is private"] {
            assert!(sound_locked(&format!("ERROR: [soundcloud] 1: {locked}")), "{locked}");
        }
        // (SoundCloud refusing is never the track's, whatever else the line says.)
        assert!(!sound_locked("ERROR: [soundcloud] 1: Unable to download (not available): HTTP Error 429: Too Many Requests"));

        // Its age: one that plays is never asked about again; one found locked is,
        // after a while; one marked `false` before ages were kept is, at once.
        let now = 1_800_000_000;
        assert!(!SoundSaid::Plays(true).due(now) && SoundSaid::Plays(true).plays());
        assert!(SoundSaid::Plays(false).due(now) && !SoundSaid::Plays(false).plays());
        assert!(!SoundSaid::LockedAt(now - 60).due(now) && !SoundSaid::LockedAt(now - 60).plays());
        assert!(SoundSaid::LockedAt(now - SOUND_LOCKED_FOR).due(now));

        // The file as it was: still read. As it is written now: read back the same.
        let old = sound_ok_read(br#"{"201":true,"202":false}"#).expect("an old soundcloud-ok.json didn't load");
        assert_eq!((old["201"], old["202"]), (SoundSaid::Plays(true), SoundSaid::Plays(false)));
        let mut new = old.clone();
        new.insert("203".into(), SoundSaid::LockedAt(now));
        let back = sound_ok_read(&serde_json::to_vec(&new).unwrap()).unwrap();
        assert_eq!(back, new);
        assert_eq!(serde_json::to_string(&SoundSaid::LockedAt(7)).unwrap(), "7");
    }

    /// What is said of an error names what happened and the service it happened at: a
    /// "429" inside a video's or a track's id is no limit, SoundCloud's limit is said
    /// of SoundCloud, and an empty file of this PC's isn't called missing.
    #[test]
    fn an_error_is_said_of_the_right_service() {
        assert_eq!(reason("ERROR: [youtube] ab429cdefgh: Private video. Sign in if you've been granted access"), "This video is private");
        assert_eq!(reason_for("ERROR: [soundcloud] 1429000429: Unable to download JSON metadata: HTTP Error 404: Not Found", true), "Could not play this SoundCloud track");
        let yt = reason("ERROR: [youtube] abcdefghijk: Unable to download webpage: HTTP Error 429: Too Many Requests");
        assert!(crate::limits::is_limit_words(&yt, "YouTube"), "{yt}");
        let sc = reason_for("ERROR: [soundcloud] 123: Unable to download JSON metadata: HTTP Error 429: Too Many Requests", true);
        assert!(crate::limits::is_limit_words(&sc, "SoundCloud") && !sc.contains("YouTube"), "{sc}");

        assert!(file_why(None).contains("isn't where it was"));
        assert!(file_why(Some(0)).contains("empty") && !file_why(Some(0)).contains("where it was"));
        assert_eq!(file_why(Some(4096)), "");
    }

    /// An upload picked by hand is asked for once: the second go would ask for the
    /// very same one. A song matched by search still takes the next best.
    #[test]
    fn a_hand_picked_upload_is_not_asked_twice() {
        assert!(second_go(true, true, false, false));
        assert!(!second_go(true, true, false, true), "picked by hand");
        assert!(!second_go(false, true, false, false), "the second go is the last");
        assert!(!second_go(true, false, false, false), "an upload by its id");
        assert!(!second_go(true, true, true, false), "it came");
    }

    /// A file that gives no sound from its very start can't be read as audio: a failure,
    /// never "played to the end" (which Repeat one would start again at once). A song
    /// that played, or was only asked past its end, ends as it did.
    #[test]
    fn a_file_that_gives_no_sound_failed_rather_than_ended() {
        assert!(unreadable(0, 0), "nothing decoded from the start");
        assert!(!unreadable(0, 2048), "it played");
        assert!(!unreadable(180_000, 0), "asked past its end (a seek to the very end)");
        assert!(!UNREADABLE.contains("YouTube"), "said of the file, whichever service or folder it came from");
    }

    /// A SoundCloud track is asked for its pieces so that yt-dlp stops at the first
    /// that won't come; a YouTube video is asked as it always was.
    #[test]
    fn soundcloud_is_asked_to_stop_at_the_first_piece_that_wont_come() {
        let args = |quick, id: &str| download_args(quick, &[watch_url(id)]);
        let sound = args(true, "soundcloud:99392158");
        assert!(sound.windows(3).any(|w| *w == SOUND_PIECES), "{sound:?}");
        assert_eq!(sound.last().map(String::as_str), Some("https://api.soundcloud.com/tracks/99392158"));
        assert_eq!(args(true, "jNQXAC9IVRw"), ["--no-js-runtimes", "-f", AUDIO_FORMAT, "-o", "-", "--no-playlist", "--no-warnings", "--quiet", "--", "https://www.youtube.com/watch?v=jNQXAC9IVRw"]);
        assert_eq!(args(false, "jNQXAC9IVRw")[0], "-f");
    }

    /// What yt-dlp says of a SoundCloud track is said of SoundCloud, never of YouTube
    /// or a video; a YouTube video's words stay as they were.
    #[test]
    fn a_soundcloud_tracks_failure_names_soundcloud() {
        assert_eq!(reason_for("ERROR: The downloaded file is empty", true), "SoundCloud sent nothing for this track");
        assert_eq!(reason_for("ERROR: [soundcloud] 1: Unable to download JSON metadata: HTTP Error 404: Not Found", true), "Could not play this SoundCloud track");
        assert_eq!(reason_for("ERROR: [soundcloud] 1: This track is not available in your country (geo restricted)", true), "This SoundCloud track is blocked in your country");
        assert_eq!(reason_for("ERROR: [soundcloud] 1: Requested format is not available", true), "This one is for SoundCloud's subscribers only");
        assert_eq!(reason_for("ERROR: The downloaded file is empty", false), "Could not play this video");
        assert_eq!(why_slow(&Source::Video("soundcloud:1".into(), None)), "SoundCloud is slow to send this song");
        for words in [reason_for("ERROR: The downloaded file is empty", true), reason_for("ERROR: anything else", true), why_slow(&Source::Video("soundcloud:1".into(), None))] {
            assert!(!words.contains("YouTube") && !words.contains("video"), "{words}");
        }
    }

    /// A SoundCloud track that sends nothing is asked for once, and fails saying so of
    /// SoundCloud: an empty file at once, one that hangs once the guard has waited its
    /// time for the first bytes (it was asked for three times over, a minute and more,
    /// and said "Could not play this video"). No YouTube upload is looked for in its
    /// place, and nothing is asked of YouTube.
    // (One test, as the fake download is shared by all of them.)
    #[cfg(windows)]
    #[test]
    fn a_soundcloud_track_that_sends_nothing_fails_once_and_says_so() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let asked_for = |key: &str| ASKED.lock().unwrap().iter().filter(|k| *k == key).count();

        // yt-dlp's own end to a song none of whose pieces came.
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo ERROR: The downloaded file is empty 1>&2 & exit 1".into());
        let begun = std::time::Instant::now();
        let Brought::Failed(why) = bring(Source::Video("soundcloud:880001".into(), None)) else { panic!("an empty SoundCloud track didn't fail") };
        assert_eq!(why, "SoundCloud sent nothing for this track");
        assert_eq!(asked_for("sc_880001"), 1, "asked for again");
        assert!(begun.elapsed() < STOPPED_BY, "took {:?}", begun.elapsed());
        assert!(read("sc_880001", "audio").is_none() && read("sc_880001", "ok").is_none(), "an empty file kept");

        // Ends with nothing sent and nothing said: still SoundCloud's, in words.
        *FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        let Brought::Failed(why) = bring(Source::Video("soundcloud:880002".into(), None)) else { panic!("a silent SoundCloud track didn't fail") };
        assert_eq!(why, "SoundCloud sent nothing for this track");
        assert_eq!(asked_for("sc_880002"), 1, "asked for again");

        // Hangs: stopped by the guard, once, and said of SoundCloud.
        *FAKE_DOWNLOAD.lock().unwrap() = Some(HANGS.into());
        let begun = std::time::Instant::now();
        let Brought::Failed(why) = bring(Source::Video("soundcloud:880003".into(), None)) else { panic!("a SoundCloud track that hangs didn't fail") };
        assert_eq!(why, "SoundCloud didn't send this song in time");
        assert_eq!(asked_for("sc_880003"), 1, "asked for again");
        // (Three goes of the guard's wait, as before, took over twice its one.)
        assert!(begun.elapsed() < STOPPED_BY, "took {:?}", begun.elapsed());

        // Its own track is SoundCloud's alone: not asked of YouTube, and no other
        // upload looked for in its place (with its song's name known or not).
        for named in [None, Some(("Artist - Song".to_owned(), 200))] {
            let source = Source::Video("soundcloud:880004".into(), named);
            assert!(!from_youtube(&source) && from_sound(&source));
            assert!(!stand_in(&job("sc-no-stand-in"), &source), "another upload was looked for");
        }
        *FAKE_DOWNLOAD.lock().unwrap() = None;
    }

    /// A song matched by search whose best fit is SoundCloud's upload is asked of
    /// SoundCloud, with SoundCloud's pass: its "Too Many Requests" closes SoundCloud's
    /// gate and never YouTube's (it closed YouTube's, holding every YouTube song though
    /// YouTube had refused nothing); held, SoundCloud isn't asked; and that upload is
    /// asked once, not three times over. What is asked of YouTube, and how it is
    /// counted, is as it was.
    // (One test, as the fake download and the gates are shared by all of them.)
    #[cfg(windows)]
    #[test]
    fn a_soundcloud_fit_goes_through_soundclouds_gate_alone() {
        use crate::limits::{SOUNDCLOUD, YOUTUBE_MEDIA as YOUTUBE};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&YOUTUBE);
        crate::limits::tests::open(&SOUNDCLOUD);
        // (The fits a search would find, kept as `searched` keeps them.)
        let fits = |query: &str, ids: &[&str]| drop(kept_anew(&match_name(query, 200, Mark::Unknown), |_: &Vec<String>| false, || ids.iter().map(|id| id.to_string()).collect()));
        let song = |n: u32| Source::Match(format!("Fit{n} Artist - Fit{n} Song"), 200, format!("sp-fit14test{n}"), Mark::Unknown);
        let sent = |n: u32| -> Vec<&'static str> { SENT.lock().unwrap().iter().filter(|(k, _)| *k == format!("sp-fit14test{n}")).map(|(_, by)| *by).collect() };
        let counted = || ASKED_HERE.with(|here| std::mem::take(&mut *here.borrow_mut()));
        let checks = || CHECKS.with(|checks, _| checks.count());
        let checks_before = checks();
        counted();
        // (However long a fake download takes to start on a busy PC.)
        *GUARD_WAITS.lock().unwrap() = Some((UNHURRIED, UNHURRIED));

        // SoundCloud says "Too Many Requests" of its upload: SoundCloud's gate closes,
        // YouTube's stays open, and the next fit (SoundCloud's too) isn't asked.
        fits("Fit1 Artist - Fit1 Song", &["soundcloud:140001", "soundcloud:140002"]);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo ERROR: [soundcloud] 140001: Unable to download JSON metadata: HTTP Error 429: Too Many Requests 1>&2 & exit 1".into());
        let cache = job("fit14-1");
        assert!(fill_by(&cache, &song(1), true, &mut Vec::new()).is_none());
        assert!(!YOUTUBE.limited(), "SoundCloud's refusal closed YouTube's gate");
        assert!(SOUNDCLOUD.limited(), "SoundCloud's refusal wasn't held against SoundCloud");
        assert_eq!(sent(1), ["SoundCloud"], "asked with SoundCloud's pass, once");
        let _ = std::fs::remove_file(&cache.path);

        // While SoundCloud limits noobify its upload isn't asked for at all; YouTube's
        // gate is passed as ever (the match is YouTube's to look for).
        fits("Fit2 Artist - Fit2 Song", &["soundcloud:140003"]);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo soundcloud's audio".into());
        let cache = job("fit14-2");
        let mut sounds = Vec::new();
        assert!(matches!(download(&song(2), true, true, Some(&cache.path.with_extension("id")), &mut sounds, None, &|| false), Err(NotAsked::Passed)));
        assert!(sent(2).is_empty() && sounds.is_empty(), "SoundCloud was asked while it limited noobify");
        assert!(!YOUTUBE.limited());

        // SoundCloud answering, its upload that sends nothing is asked once however
        // many ways the song is tried (quick, thorough, again: it was three times).
        crate::limits::tests::open(&SOUNDCLOUD);
        fits("Fit3 Artist - Fit3 Song", &["soundcloud:140004", "soundcloud:140005"]);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        let cache = job("fit14-3");
        let mut sounds = Vec::new();
        for quick in [true, false, false] {
            fill_by(&cache, &song(3), quick, &mut sounds);
        }
        assert_eq!(sent(3), ["SoundCloud", "SoundCloud"], "each of SoundCloud's two fits once");
        assert_eq!(sounds, ["soundcloud:140004", "soundcloud:140005"]);
        let _ = std::fs::remove_file(&cache.path);

        // None of which, SoundCloud's all, counted towards YouTube's pace.
        assert!(!counted().contains(&"audio"), "a SoundCloud fit was counted as asked of YouTube");
        // A YouTube fit: YouTube's pass, each way asked as before (the best fit, then
        // the next), and each request counted towards YouTube's pace as before.
        fits("Fit4 Artist - Fit4 Song", &["ytfit140006", "ytfit140007"]);
        let cache = job("fit14-4");
        assert!(fill_by(&cache, &song(4), true, &mut Vec::new()).is_none());
        assert_eq!(sent(4), ["YouTube", "YouTube"]);
        assert_eq!(counted(), ["audio", "audio"], "YouTube's requests are counted as they were");
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo youtube's audio".into());
        let from = fill_by(&cache, &song(4), true, &mut Vec::new());
        assert!(from.is_some_and(|l| std::ptr::eq(l, &YOUTUBE)) && cache.bytes.load(Ordering::Relaxed) > 0);
        assert_eq!(counted(), ["audio"]);
        let _ = std::fs::remove_file(&cache.path);
        // SoundCloud's own track: its gate alone, and not counted as YouTube's.
        let cache = job("fit14-5");
        let from = fill_by(&cache, &Source::Video("soundcloud:140008".into(), None), true, &mut Vec::new());
        assert!(from.is_some_and(|l| std::ptr::eq(l, &SOUNDCLOUD)));
        assert!(counted().is_empty());
        let _ = std::fs::remove_file(&cache.path);

        // None of it touched the hour's player checks, which are as they were.
        assert_eq!(checks(), checks_before);
        assert_eq!((CHECKS_AN_HOUR, CHECKS_KEPT_FOR_SONGS, CHECKS_A_SONG), (60, 20, 4));
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        *GUARD_WAITS.lock().unwrap() = None;
        crate::limits::tests::open(&SOUNDCLOUD);
        for n in 1..=4 {
            let _ = std::fs::remove_file(kept_file(&match_name(&format!("Fit{n} Artist - Fit{n} Song"), 200, Mark::Unknown)));
        }
    }

    /// The fits a search keeps for "Gone{n} Artist - Gone{n} Song" (as `searched` keeps
    /// them: a cover, a remix or another length is never among them, see `fit_of`), and
    /// the fake download for each page (see `FAKE_PAGES`), YouTube's top result for the
    /// words, were it asked, being a cover.
    fn gone_fits(n: u32, ids: &[&str], pages: Vec<(&str, String)>) {
        drop(kept_anew(&match_name(&format!("Gone{n} Artist - Gone{n} Song"), 200, Mark::Unknown), |_: &Vec<String>| false, || ids.iter().map(|id| id.to_string()).collect()));
        *FAKE_PAGES.lock().unwrap() = pages.into_iter().map(|(page, fake)| (page.to_owned(), fake)).chain([("ytsearch1:".to_owned(), "echo a cover".to_owned())]).collect();
    }

    /// A fake download that sends nothing, yt-dlp's `error` its last word.
    fn gone_says(error: String) -> String {
        format!("echo \"{error}\" 1>&2 {} exit 1", if cfg!(windows) { "&" } else { ";" })
    }

    /// yt-dlp's words for `id`, behind an age check.
    fn gone_age(id: &str) -> String {
        gone_says(format!("ERROR: [youtube] {id}: Sign in to confirm your age. This video may be inappropriate for some users. Use --cookies-from-browser or --cookies for the authentication."))
    }

    /// How many times this page was asked for.
    fn gone_asked(page: &str) -> usize {
        FAKE_ASKED.lock().unwrap().iter().filter(|p| *p == page).count()
    }

    /// `bring`, in words: "got", or why not.
    fn gone_brought(source: Source) -> String {
        match bring(source) {
            Brought::Got => "got".to_owned(),
            Brought::Failed(why) => why,
            Brought::Here => "here".to_owned(),
            Brought::Waiting => "waiting".to_owned(),
            Brought::Stopped => "stopped".to_owned(),
        }
    }

    /// The song "Gone{n}" as Spotify's is matched by search, and as a YouTube upload
    /// played by its id (`id`).
    fn gone_song(n: u32) -> Source {
        Source::Match(format!("Gone{n} Artist - Gone{n} Song"), 200, format!("sp-gonefit{n}"), Mark::Unknown)
    }
    fn gone_upload(n: u32, id: &str) -> Source {
        Source::Video(id.into(), Some((format!("Gone{n} Artist - Gone{n} Song"), 200)))
    }

    /// YouTube open, SoundCloud held (no SoundCloud search in a test: only its fits
    /// named are asked), and the fake downloads given time to start on a busy PC; all
    /// as it was, and the songs' files gone, after.
    fn gone_run(songs: &[(u32, Source)], run: impl FnOnce()) {
        use crate::limits::{SOUNDCLOUD, YOUTUBE_MEDIA as YOUTUBE};
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&YOUTUBE);
        crate::limits::tests::hold(&SOUNDCLOUD);
        let _ = std::fs::create_dir_all(bank());
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(60), Duration::from_secs(60)));
        FAKE_ASKED.lock().unwrap().clear();
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run));
        FAKE_PAGES.lock().unwrap().clear();
        *GUARD_WAITS.lock().unwrap() = None;
        crate::limits::tests::open(&SOUNDCLOUD);
        for (n, song) in songs {
            unbank(&key_of(song));
            let _ = std::fs::remove_file(kept_file(&match_name(&format!("Gone{n} Artist - Gone{n} Song"), 200, Mark::Unknown)));
        }
        if let Err(failed) = ran {
            std::panic::resume_unwind(failed);
        }
    }

    /// A song whose best fit YouTube says is gone for this computer (an age check,
    /// private, taken down, members only: see `gone_for_good`) moves on to the next fit
    /// that passes the match (the official audio, a lyric video, SoundCloud's upload),
    /// and the gone one is asked no more: not the thorough way, not a third time, not in
    /// another fit's place (it was asked three times over, each one of YouTube's hour).
    #[test]
    fn a_video_gone_for_good_gives_way_to_the_next_fit() {
        gone_run(&[(1, gone_song(1)), (2, gone_song(2)), (4, gone_song(4))], || {
            // The best fit is behind an age check: the official audio, next, plays.
            gone_fits(1, &["gone1agevid", "gone1audio1"], vec![("gone1agevid", gone_age("gone1agevid")), ("gone1audio1", "echo the official audio".into())]);
            assert_eq!(gone_brought(gone_song(1)), "got");
            assert_eq!(read("sp-gonefit1", "audio").as_deref(), Some("the official audio"));
            assert_eq!(read("sp-gonefit1", "id").as_deref(), Some("gone1audio1"));
            assert_eq!(gone_asked("gone1agevid"), 1);

            // SoundCloud's upload of the record, the next fit, plays.
            crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
            gone_fits(4, &["gone4agevid", "soundcloud:990004"], vec![("gone4agevid", gone_age("gone4agevid")), ("tracks/990004", "echo soundclouds upload".into())]);
            assert_eq!(gone_brought(gone_song(4)), "got");
            assert_eq!(read("sp-gonefit4", "audio").as_deref(), Some("soundclouds upload"));
            crate::limits::tests::hold(&crate::limits::SOUNDCLOUD);

            // The two best fits gone (an age check, private): the lyric video, third,
            // plays, each gone one asked once.
            let private = gone_says("ERROR: [youtube] gone2private: Private video. Sign in if you've been granted access to this video".into());
            gone_fits(2, &["gone2agevid", "gone2private", "gone2lyrics"], vec![("gone2agevid", gone_age("gone2agevid")), ("gone2private", private), ("gone2lyrics", "echo the lyric video".into())]);
            assert_eq!(gone_brought(gone_song(2)), "got");
            assert_eq!(read("sp-gonefit2", "audio").as_deref(), Some("the lyric video"));
            assert_eq!((gone_asked("gone2agevid"), gone_asked("gone2private")), (1, 1), "a video gone for good asked again");
            assert_eq!(gone_asked("ytsearch1:"), 0);
        });
    }

    /// A YouTube upload played by its id, behind an age check: the song's official
    /// audio stands in, and the upload is asked once (it was three times: the quick
    /// way, the thorough way and again, before anything stood in).
    #[test]
    fn an_upload_gone_for_good_is_asked_once_before_another_stands_in() {
        let upload = gone_upload(3, "gone3agevid");
        gone_run(&[(3, upload.clone())], || {
            gone_fits(3, &["gone3agevid", "gone3audio1"], vec![("gone3agevid", gone_age("gone3agevid")), ("gone3audio1", "echo the official audio".into())]);
            assert_eq!(gone_brought(upload.clone()), "got");
            assert_eq!(read(&key_of(&upload), "audio").as_deref(), Some("the official audio"));
            assert_eq!(gone_asked("gone3agevid"), 1, "a video gone for good asked again");
        });
    }

    /// The only fit behind an age check, and the rest of the search a cover, a remix
    /// and another length: nothing plays, said as what it is. Never YouTube's top
    /// result for the words in the fit's place.
    #[test]
    fn with_no_other_fit_nothing_plays_in_place_of_a_video_gone_for_good() {
        let upload = gone_upload(6, "gone6agevid");
        gone_run(&[(5, gone_song(5)), (6, upload.clone())], || {
            gone_fits(5, &["gone5agevid"], vec![("gone5agevid", gone_age("gone5agevid"))]);
            let why = gone_brought(gone_song(5));
            assert!(why.starts_with("YouTube keeps this video behind an age check"), "{why}");
            assert_eq!(gone_asked("ytsearch1:"), 0, "YouTube's top result was played in the fit's place");
            assert!(read("sp-gonefit5", "audio").is_none() && read("sp-gonefit5", "ok").is_none());
            assert_eq!(gone_asked("gone5agevid"), 1);
            // The same for an upload played by its id: asked once.
            gone_fits(6, &["gone6agevid"], vec![("gone6agevid", gone_age("gone6agevid"))]);
            let why = gone_brought(upload.clone());
            assert!(why.starts_with("YouTube keeps this video behind an age check"), "{why}");
            assert_eq!(gone_asked("gone6agevid"), 1, "a video gone for good asked again");
            assert_eq!(gone_asked("ytsearch1:"), 0);
        });
    }

    /// An upload the listener swapped for another (Wrong version?), the one swapped in
    /// gone for good: it alone is marked gone (YouTube said nothing of the one swapped
    /// out), it is asked once, and another upload of the song stands in, as for an
    /// upload played by its id (the one swapped out not among them, as before: the
    /// listener chose against it).
    #[test]
    fn a_swapped_in_upload_gone_for_good_alone_is_marked_and_asked_once() {
        let upload = gone_upload(7, "gone7orig01");
        gone_run(&[(7, upload.clone())], || {
            std::fs::write(bank().join(key_of(&upload)).with_extension("pick"), "gone7swap01").unwrap();
            gone_fits(7, &["gone7orig01", "gone7audio1"], vec![("gone7swap01", gone_age("gone7swap01")), ("gone7orig01", "echo the one swapped out".into()), ("gone7audio1", "echo the official audio".into())]);
            assert_eq!(gone_brought(upload.clone()), "got");
            assert_eq!(read(&key_of(&upload), "audio").as_deref(), Some("the official audio"));
            assert_eq!(gone_asked("gone7swap01"), 1, "the upload swapped in asked again");
            assert_eq!(gone_asked("gone7orig01"), 0);
            assert!(gone_now("gone7swap01"), "the upload swapped in not noted gone");
            assert!(!gone_now("gone7orig01"), "the upload swapped out noted gone, though YouTube said nothing of it");
        });
    }

    /// Every page asked for so far.
    fn gone_requests() -> usize {
        FAKE_ASKED.lock().unwrap().len()
    }

    /// An upload swapped in that is gone, and is among the search's fits too: asked
    /// once, never again by a stand-in (it held only the upload swapped out as tried).
    #[test]
    fn a_swapped_in_upload_gone_for_good_is_not_asked_again_as_a_stand_in() {
        let upload = gone_upload(8, "gone8orig01");
        gone_run(&[(8, upload.clone())], || {
            std::fs::write(bank().join(key_of(&upload)).with_extension("pick"), "gone8swap01").unwrap();
            gone_fits(8, &["gone8swap01", "gone8audio1"], vec![("gone8swap01", gone_age("gone8swap01")), ("gone8audio1", "echo the official audio".into())]);
            assert_eq!(gone_brought(upload.clone()), "got");
            assert_eq!(read(&key_of(&upload), "audio").as_deref(), Some("the official audio"));
            assert_eq!(gone_asked("gone8swap01"), 1, "the upload swapped in asked again as a stand-in");
            assert_eq!(gone_requests(), 2);
        });
    }

    /// A song matched by search all of whose fits are gone (five of them): each asked
    /// once, five requests in all, and nothing plays (stand-ins took the third and the
    /// fourth for untried, and asked them again).
    #[test]
    fn a_match_whose_fits_are_all_gone_asks_each_once() {
        gone_run(&[(9, gone_song(9))], || {
            let fits = ["gone9fit001", "gone9fit002", "gone9fit003", "gone9fit004", "gone9fit005"];
            gone_fits(9, &fits, fits.iter().map(|id| (*id, gone_age(id))).collect());
            let why = gone_brought(gone_song(9));
            assert!(why.starts_with("YouTube keeps this video behind an age check"), "{why}");
            for id in fits {
                assert_eq!(gone_asked(id), 1, "{id}");
            }
            assert_eq!(gone_requests(), 5);
        });
    }

    /// A song matched by search whose fits all fail for the moment (YouTube's 503): as
    /// on 7ba8d81, its two best fits three ways each (quick, thorough, again), then two
    /// more fits standing in, two ways each: ten requests at most, none marked gone.
    #[test]
    fn a_match_whose_fits_fail_for_the_moment_is_asked_ten_times_at_most() {
        gone_run(&[(11, gone_song(11))], || {
            let fits = ["gone11fit01", "gone11fit02", "gone11fit03", "gone11fit04", "gone11fit05"];
            let busy = |id: &str| gone_says(format!("ERROR: [youtube] {id}: Unable to download API page: HTTP Error 503: Service Unavailable"));
            gone_fits(11, &fits, fits.iter().map(|id| (*id, busy(id))).collect());
            assert_ne!(gone_brought(gone_song(11)), "got");
            assert_eq!([gone_asked(fits[0]), gone_asked(fits[1]), gone_asked(fits[2]), gone_asked(fits[3]), gone_asked(fits[4])], [3, 3, 2, 2, 0]);
            assert_eq!(gone_requests(), 10);
            assert!(fits.iter().all(|id| !gone_now(id)), "a fit marked gone for a moment's fault");
        });
    }

    /// The upload the listener chose for a song matched by search, gone for good: asked
    /// once (it was three times: no song matched by search was ever taken as gated), and
    /// the song says why, nothing standing in for the listener's choice (as before).
    #[test]
    fn a_chosen_upload_of_a_match_gone_for_good_is_asked_once() {
        gone_run(&[(10, gone_song(10))], || {
            std::fs::write(bank().join(key_of(&gone_song(10))).with_extension("pick"), "gone10pick1").unwrap();
            gone_fits(10, &["gone10fit01"], vec![("gone10pick1", gone_age("gone10pick1")), ("gone10fit01", "echo not the one chosen".into())]);
            let why = gone_brought(gone_song(10));
            assert!(why.starts_with("YouTube keeps this video behind an age check"), "{why}");
            assert_eq!(gone_asked("gone10pick1"), 1, "the chosen upload asked again");
            assert_eq!(gone_requests(), 1);
        });
    }

    /// A moment's fault never marks an upload gone (it would never be asked again this
    /// session): only yt-dlp's words that it is, through `gone_for_good` alone.
    #[test]
    fn only_words_that_an_upload_is_gone_mark_it_gone() {
        let busy = [
            "ERROR: [youtube] tempfault01: This video is unavailable. Please try again later.",
            "ERROR: [youtube] tempfault02: Unable to download API page: HTTP Error 503: Service is unavailable",
            "ERROR: [youtube] tempfault03: 503: Service is unavailable",
            "ERROR: [youtube] tempfault04: Unable to download webpage: connection terminated",
            "ERROR: [youtube] tempfault05: Unable to download API page: HTTP Error 500: Internal Server Error",
            "ERROR: [youtube] tempfault06: Video unavailable. This content isn't available, try again later.",
        ];
        let gone = [
            "ERROR: [youtube] realgone001: Video unavailable. This video has been removed by the uploader",
            "ERROR: [youtube] realgone002: Video unavailable. This video is no longer available because the YouTube account associated with this video has been terminated.",
            "ERROR: [youtube] realgone003: Private video. Sign in if you've been granted access to this video",
            "ERROR: [youtube] realgone004: Sign in to confirm your age. This video may be inappropriate for some users.",
            "ERROR: [youtube] realgone005: The uploader has not made this video available in your country",
            "ERROR: [youtube] realgone006: Join this channel to get access to members-only content like this video",
            "ERROR: [youtube] realgone007: This video is unavailable",
        ];
        for error in busy {
            assert!(!gone_for_good(error), "{error}");
        }
        for error in gone {
            assert!(gone_for_good(error), "{error}");
        }
        // As fill reads them, by the fake download: marked or not.
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(60), Duration::from_secs(60)));
        let id_of = |error: &str| error.split(' ').nth(2).unwrap().trim_end_matches(':').to_owned();
        *FAKE_PAGES.lock().unwrap() = busy.iter().chain(&gone).map(|error| (id_of(error), gone_says(error.to_string()))).collect();
        for error in busy.iter().chain(&gone) {
            let cache = job(&format!("mark-{}", id_of(error)));
            fill(&cache, &Source::Video(id_of(error), None), true);
            let _ = std::fs::remove_file(&cache.path);
        }
        FAKE_PAGES.lock().unwrap().clear();
        *GUARD_WAITS.lock().unwrap() = None;
        for error in busy {
            assert!(!gone_now(&id_of(error)), "marked gone: {error}");
        }
        for error in gone {
            assert!(gone_now(&id_of(error)), "not marked gone: {error}");
        }
    }

    /// A stand-in from SoundCloud, as one found while YouTube limited noobify is kept.
    fn stand_in_here(key: &str, kept: bool) {
        let _ = std::fs::create_dir_all(bank());
        let base = bank().join(key);
        std::fs::write(base.with_extension("audio"), "soundcloud's audio").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), "soundcloud:42").unwrap();
        std::fs::write(base.with_extension("temp"), if kept { KEPT } else { "" }).unwrap();
        banked(|set| set.insert(key.to_owned()));
        temps(|t| t.insert(key.to_owned(), kept));
    }

    // (One test, as the fake download and YouTube's gate are shared by all of them.)
    #[cfg(windows)]
    #[test]
    fn while_youtube_limits_noobify_only_its_downloads_wait_and_its_copies_come_after() {
        let _lock = crate::limits::tests::lock();
        let song = |id: &str| Source::Video(id.into(), Some(("Artist - Song".into(), 200)));

        // A download under way when YouTube starts limiting noobify: let go of, nothing
        // kept of what had come, and waiting (nothing noted against the song).
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        *FAKE_DOWNLOAD.lock().unwrap() = Some(format!("echo some audio & {HANGS}"));
        let coming = crate::pool::spawn(move || bring(song("dlcutshort1")));
        let begun = std::time::Instant::now();
        while read("yt_dlcutshort1", "audio").is_none_or(|a| a.is_empty()) && begun.elapsed() < STOPPED_BY {
            std::thread::sleep(Duration::from_millis(20));
        }
        crate::limits::tests::hold(&crate::limits::YOUTUBE_MEDIA);
        assert!(matches!(coming.join().unwrap(), Brought::Waiting));
        assert!(begun.elapsed() < STOPPED_BY);
        while running("yt_dlcutshort1").is_some() && begun.elapsed() < STOPPED_BY {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(read("yt_dlcutshort1", "audio").is_none() && read("yt_dlcutshort1", "ok").is_none(), "a part kept");

        // Still limited: a YouTube song is not asked for (one that doesn't say which
        // song it is can't even have a stand-in looked for), a SoundCloud song comes.
        let asked = ASKED.lock().unwrap().len();
        assert!(matches!(bring(Source::Video("dlnowords01".into(), None)), Brought::Waiting));
        assert_eq!(ASKED.lock().unwrap().len(), asked, "YouTube was asked while it limited noobify");
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo soundcloud's own song".into());
        assert!(matches!(bring(Source::Video("soundcloud:777".into(), None)), Brought::Got));
        assert_eq!(read("sc_777", "audio").as_deref(), Some("soundcloud's own song"));
        // A stand-in here is the song for now: nothing to do.
        stand_in_here("yt_dlstandin01", false);
        assert!(matches!(bring(song("dlstandin01")), Brought::Here));
        // ...and, wanted on this PC, it is kept until YouTube's copy takes its place.
        assert_eq!(read("yt_dlstandin01", "temp").as_deref(), Some(KEPT));

        // YouTube answers: its copy comes beside the stand-in, and takes its place.
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo youtube's audio".into());
        assert!(matches!(bring(song("dlstandin01")), Brought::Got));
        assert_eq!(read("yt_dlstandin01", "audio").as_deref(), Some("youtube's audio"));
        assert!(read("yt_dlstandin01", "temp").is_none() && read("yt_dlstandin01", "swap").is_none() && read("yt_dlstandin01", "swapok").is_none());
        assert_ne!(read("yt_dlstandin01", "id").as_deref(), Some("soundcloud:42"));
        assert!(own_audio("yt_dlstandin01") && !is_stand_in("yt_dlstandin01"));

        // One playing its stand-in keeps it to the end: the copy waits beside it, and
        // takes its place the next time the song starts.
        stand_in_here("yt_dlplaying01", true);
        *PLAYING.lock().unwrap() = Some("yt_dlplaying01".into());
        let held = Streaming::hold("yt_dlplaying01".into());
        assert!(matches!(bring(song("dlplaying01")), Brought::Got));
        assert_eq!(read("yt_dlplaying01", "audio").as_deref(), Some("soundcloud's audio"));
        tidy_stand_ins();
        assert_eq!(read("yt_dlplaying01", "audio").as_deref(), Some("soundcloud's audio"));
        assert!(read("yt_dlplaying01", "swapok").is_some());
        drop(held);
        drop_stand_in(&song("dlplaying01"), true);
        assert_eq!(read("yt_dlplaying01", "audio").as_deref(), Some("youtube's audio"));
        assert!(!is_stand_in("yt_dlplaying01") && read("yt_dlplaying01", "temp").is_none());
        *PLAYING.lock().unwrap() = None;

        // A stand-in found only for playing (not wanted on this PC) is let go of once
        // YouTube answers; a kept one is not, while its copy hasn't come.
        stand_in_here("yt_dlplayonly1", false);
        stand_in_here("yt_dlkeptonly1", true);
        tidy_stand_ins();
        assert!(read("yt_dlplayonly1", "audio").is_none() && !here_now("yt_dlplayonly1"));
        assert_eq!(read("yt_dlkeptonly1", "audio").as_deref(), Some("soundcloud's audio"));
        assert!(is_stand_in("yt_dlkeptonly1"));
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        for key in ["sc_777", "yt_dlstandin01", "yt_dlplaying01", "yt_dlkeptonly1"] {
            forget_stand_in(key);
        }
    }

    /// A song's own audio is never thrown away for another: a song matched to another
    /// upload since keeps what it has until the new match is whole (then that takes its
    /// place in one step), and only audio marked on disk as a stand-in is let go of as
    /// one, whatever is remembered.
    /// Choosing another version of a song keeps what is here until the chosen one is
    /// whole beside it: a download that fails (YouTube limiting noobify, an upload gone)
    /// leaves the song as it was, still banked and marked whole, with the choice kept;
    /// one that comes takes its place in one step, or, while the song plays, as it
    /// starts again. (The old way threw the song's audio away first, and a failed
    /// download left it with nothing.)
    #[cfg(windows)]
    #[test]
    fn a_chosen_version_takes_the_old_ones_place_only_once_whole() {
        let _lock = crate::limits::tests::lock();
        let _ = std::fs::create_dir_all(bank());
        let track = Track { uri: "spotify:track:chooseversion000001".into(), name: "Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        let key = key_of(&source_for(&track, true).unwrap());
        let base = bank().join(&key);
        std::fs::write(base.with_extension("audio"), "the old version").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), "oldversion01").unwrap();
        banked(|set| set.insert(key.clone()));
        *PLAYING.lock().unwrap() = None;

        // YouTube limiting noobify: nothing asked, nothing lost, the choice kept.
        crate::limits::tests::hold(&crate::limits::YOUTUBE_MEDIA);
        assert!(pick_now(&track, Some("newversion01".into())).is_err());
        assert_eq!(read(&key, "audio").as_deref(), Some("the old version"));
        assert_eq!(read(&key, "pick").and_then(|p| p.lines().last().map(str::to_owned)).as_deref(), Some("newversion01"));
        assert!(read(&key, "ok").is_some() && read(&key, "stale").is_some() && here_now(&key));

        // YouTube answers but the download fails: the old one stays, whole and banked.
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        assert!(pick_now(&track, Some("newversion01".into())).is_err());
        assert_eq!(read(&key, "audio").as_deref(), Some("the old version"));
        assert_eq!(read(&key, "id").as_deref(), Some("oldversion01"));
        assert!(read(&key, "ok").is_some() && read(&key, "swap").is_none() && read(&key, "swapok").is_none() && own_audio(&key));
        assert_eq!(read(&key, "pick").and_then(|p| p.lines().last().map(str::to_owned)).as_deref(), Some("newversion01"));
        assert!(read(&key, "stale").is_some(), "the choice is fetched again the next time the song is wanted");

        // It comes: in the old one's place at once.
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo the new version".into());
        assert!(pick_now(&track, Some("newversion01".into())).is_ok());
        assert_eq!(read(&key, "audio").as_deref(), Some("the new version"));
        assert!(read(&key, "ok").is_some() && read(&key, "stale").is_none() && read(&key, "swap").is_none() && read(&key, "swapok").is_none() && own_audio(&key));

        // Chosen while the song plays: it waits beside it, and takes its place as the
        // song starts again.
        *PLAYING.lock().unwrap() = Some(key.clone());
        let held = Streaming::hold(key.clone());
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo the third version".into());
        assert!(pick_now(&track, Some("thirdversion1".into())).is_ok());
        assert_eq!(read(&key, "audio").as_deref(), Some("the new version"));
        assert!(swap_waits(&track) && read(&key, "stale").is_some());
        drop(held);
        swap_as_it_starts(&key);
        assert_eq!(read(&key, "audio").as_deref(), Some("the third version"));
        assert!(!swap_waits(&track) && read(&key, "stale").is_none() && read(&key, "ok").is_some() && own_audio(&key));
        *PLAYING.lock().unwrap() = None;
        *FAKE_DOWNLOAD.lock().unwrap() = None;
    }

    /// A music video's title saying it is the cleaned-up cut puts it behind the video
    /// proper, however much more played; one saying it is the explicit cut comes ahead,
    /// but only on the artist's own channel or VEVO: a fan's re-upload saying so never
    /// outranks the real video. A word the song's own title or artist has counts for
    /// nothing ("Clean" by Taylor Swift, Clean Bandit, "Dirty Laundry").
    #[test]
    fn a_videos_title_words_say_which_cut_it_is_guarded() {
        let video = |name: &str, channel: &str, plays: u64| super::video_likely("Kendrick Lamar", "HUMBLE.", 177, &Track { name: name.into(), artists: channel.into(), duration_ms: 184_000, ..Default::default() }, plays);
        let proper = video("Kendrick Lamar - HUMBLE.", "KendrickLamarVEVO", 100_000_000);
        for clean in ["Kendrick Lamar - HUMBLE. (Clean)", "Kendrick Lamar - HUMBLE. (Censored)", "HUMBLE. (Radio Edit)", "HUMBLE. [TV Edit]", "HUMBLE. - Bleeped"] {
            assert!(video(clean, "KendrickLamarVEVO", 1_000_000_000) < proper, "{clean}");
        }
        // The cut as it was made, on the artist's own channel or VEVO, comes first...
        for made in ["Kendrick Lamar - HUMBLE. (Explicit)", "HUMBLE. (Uncensored)", "HUMBLE. (Dirty)", "HUMBLE. (Unrated Version)"] {
            assert!(video(made, "KendrickLamarVEVO", 20_000_000) > proper, "{made}");
            assert!(video(made, "Kendrick Lamar", 20_000_000) > proper, "{made}");
            // ...and a fan's re-upload saying so, as played, never does.
            assert!(video(made, "Rap Uploads HD", 100_000_000) < proper, "{made}");
            assert_eq!(super::video_words("Kendrick Lamar", "HUMBLE.", made, false), 0.0, "{made}");
        }
        // ("Uncensored" is not "censored".)
        assert!(super::video_words("Kendrick Lamar", "HUMBLE.", "HUMBLE. (Uncensored)", true) > 0.0);
        // Words of the song's own.
        assert_eq!(super::video_words("Taylor Swift", "Clean", "Taylor Swift - Clean (Official Video)", true), 0.0);
        assert_eq!(super::video_words("Clean Bandit", "Rather Be", "Clean Bandit - Rather Be ft. Jess Glynne (Official Video)", true), 0.0);
        assert!(super::video_words("Clean Bandit", "Rather Be", "Clean Bandit - Rather Be (Clean)", true) < 0.0);
        assert_eq!(super::video_words("Carrie Underwood", "Dirty Laundry", "Carrie Underwood - Dirty Laundry (Official Video)", true), 0.0);
        // Nothing said: as before.
        assert_eq!(super::video_words("Kendrick Lamar", "HUMBLE.", "Kendrick Lamar - HUMBLE. (Official Video)", true), 0.0);
    }

    /// The matcher raised to 4 (YouTube Music's explicit records again): a song banked
    /// under 3 is looked at afresh, but one whose version was chosen by hand keeps it,
    /// its audio untouched and nothing searched for it; it is only noted as seen by the matcher now.
    #[test]
    fn a_hand_picked_version_survives_the_m4_rematch() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        assert_eq!(MATCHER, "m5");
        let names = [Mark::Explicit, Mark::Clean, Mark::Unknown].map(|mark| match_name("Artist - Song", 200, mark));
        assert!(names.iter().all(|n| n.starts_with("match6 ")) && names[0] != names[1] && names[1] != names[2] && names[0] != names[2], "{names:?}");
        let _ = std::fs::create_dir_all(bank());
        let key = "sp-m4pickkept0001";
        let base = bank().join(key);
        let source = Source::Match("Artist - Song".into(), 200, key.into(), Mark::Unknown);
        std::fs::write(base.with_extension("audio"), "the version chosen").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), "pickedvid01").unwrap();
        std::fs::write(base.with_extension("q"), "m3 Artist - Song").unwrap();
        std::fs::write(base.with_extension("pick"), "pickedvid01").unwrap();
        banked(|set| set.insert(key.to_owned()));
        let cache = ensure(source);
        assert!(cache.done.load(Ordering::Relaxed));
        assert_eq!(read(key, "audio").as_deref(), Some("the version chosen"));
        assert_eq!(read(key, "pick").as_deref(), Some("pickedvid01"));
        assert!(read(key, "stale").is_none());
        assert_eq!(read(key, "q").as_deref(), Some("m5 Artist - Song"));
        for ext in ["audio", "ok", "id", "q", "pick"] {
            let _ = std::fs::remove_file(base.with_extension(ext));
        }
        banked(|set| set.remove(key));
    }

    /// A banked song with its search's answer kept (as a search found it), its notes
    /// beside it: the old upload's id, its music video's note, tempo and map.
    fn banked_match(key: &str, query: &str, secs: u32, id: &str, asked: &str, answer: &[&str]) -> Source {
        let _ = std::fs::create_dir_all(bank());
        let base = bank().join(key);
        std::fs::write(base.with_extension("audio"), "the old match").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), id).unwrap();
        std::fs::write(base.with_extension("q"), asked).unwrap();
        for ext in ["video", "info", "map"] {
            std::fs::write(base.with_extension(ext), format!("worked out from {id}")).unwrap();
        }
        let page = kept_file(&match_name(query, secs, Mark::Unknown));
        let _ = std::fs::create_dir_all(page.parent().unwrap());
        std::fs::write(page, serde_json::to_vec(&(crate::now_secs(), answer)).unwrap()).unwrap();
        banked(|set| set.insert(key.to_owned()));
        Source::Match(query.into(), secs, key.into(), Mark::Unknown)
    }

    fn unbank(key: &str) {
        let base = bank().join(key);
        for ext in ["audio", "ok", "id", "q", "video", "info", "map", "pick", "stale", "swap", "swapid", "swapok", "loud"] {
            let _ = std::fs::remove_file(base.with_extension(ext));
        }
        banked(|set| set.remove(key));
    }

    /// The matcher raised: a banked song the search now matches to another upload has
    /// that upload brought in by the look itself, and in its place at once when nothing
    /// plays it, with no second time the song is wanted (it used to wait for two more
    /// plays, the old match heard meanwhile). What was worked out from the old upload
    /// (its music video's note, tempo, key, map) goes with it.
    #[cfg(windows)]
    #[test]
    fn a_recheck_brings_the_new_match_in_at_once() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let (key, query) = ("sp-recheckswap01", "Artist - Recheck Swap");
        let source = banked_match(key, query, 200, "oldmatch002", &format!("m3 {query}"), &["newmatch002"]);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo the new match".into());
        recheck_now(key, query, 200, Mark::Unknown, &format!("{MATCHER} {query}"));
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        assert_eq!(read(key, "audio").as_deref(), Some("the new match"));
        assert_eq!(read(key, "id").as_deref(), Some("newmatch002"));
        assert_eq!(read(key, "q"), Some(format!("{MATCHER} {query}")));
        assert!(read(key, "ok").is_some() && own_audio(key));
        for ext in ["stale", "swap", "swapid", "swapok", "video", "info", "map"] {
            assert!(read(key, ext).is_none(), "{ext} left behind");
        }
        assert!(!ENSURED.lock().unwrap().contains(&key.to_owned()), "brought in with no second ensure");
        drop(source);
        unbank(key);
    }

    /// A look that finds the same upload leaves the audio, and all that was worked out
    /// from it, as it was: nothing downloaded. Nor is a version chosen by hand touched.
    #[cfg(windows)]
    #[test]
    fn a_recheck_with_the_same_answer_or_a_hand_pick_changes_nothing() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let (key, query) = ("sp-rechecksame01", "Artist - Recheck Same");
        banked_match(key, query, 200, "samematch01", &format!("m3 {query}"), &["samematch01"]);
        let (picked, picked_query) = ("sp-recheckpick01", "Artist - Recheck Pick");
        banked_match(picked, picked_query, 200, "pickedvid02", &format!("m3 {picked_query}"), &["othermatch2"]);
        std::fs::write(bank().join(picked).with_extension("pick"), "pickedvid02").unwrap();
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo not this".into());
        recheck_now(key, query, 200, Mark::Unknown, &format!("{MATCHER} {query}"));
        recheck_now(picked, picked_query, 200, Mark::Unknown, &format!("{MATCHER} {picked_query}"));
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        for (key, id, query) in [(key, "samematch01", query), (picked, "pickedvid02", picked_query)] {
            assert_eq!(read(key, "audio").as_deref(), Some("the old match"), "{key}");
            assert_eq!(read(key, "id").as_deref(), Some(id));
            assert_eq!(read(key, "q"), Some(format!("{MATCHER} {query}")));
            for ext in ["stale", "swap", "swapid", "swapok"] {
                assert!(read(key, ext).is_none(), "{key}: {ext}");
            }
            for ext in ["video", "info", "map"] {
                assert!(read(key, ext).is_some(), "{key}: {ext} kept");
            }
            assert!(!SENT.lock().unwrap().iter().any(|(k, _)| k == key), "{key}: nothing downloaded");
        }
        assert_eq!(read(picked, "pick").as_deref(), Some("pickedvid02"));
        unbank(key);
        unbank(picked);
    }

    /// A new match that came whole while its song played takes its place the next time
    /// that same song is loaded, without another song played first (the last song
    /// started stays the "song playing" after it ends, which used to keep it out); but
    /// never while a song is playing from the old file.
    #[cfg(windows)]
    #[test]
    fn a_waiting_swap_lands_on_the_same_songs_next_load_never_under_it() {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let (key, query) = ("sp-sameloadswap1", "Artist - Same Load");
        let source = banked_match(key, query, 200, "oldmatch003", &format!("{MATCHER} {query}"), &["newmatch003"]);
        let base = bank().join(key);
        std::fs::write(base.with_extension("swap"), "the new match").unwrap();
        std::fs::write(base.with_extension("swapid"), "newmatch003").unwrap();
        std::fs::write(base.with_extension("swapok"), "").unwrap();
        std::fs::write(base.with_extension("stale"), "").unwrap();
        *PLAYING.lock().unwrap() = Some(key.into());

        // Being played from its file: it waits beside it.
        let held = Streaming::hold(key.into());
        let _ = ensure(source.clone());
        assert_eq!(read(key, "audio").as_deref(), Some("the old match"));
        assert!(read(key, "swapok").is_some() && read(key, "stale").is_some());
        drop(held);

        // Ended (still the last song started): its next load takes the new one.
        let _ = ensure(source);
        assert_eq!(read(key, "audio").as_deref(), Some("the new match"));
        assert_eq!(read(key, "id").as_deref(), Some("newmatch003"));
        for ext in ["stale", "swap", "swapid", "swapok", "video", "info", "map"] {
            assert!(read(key, ext).is_none(), "{ext} left behind");
        }
        *PLAYING.lock().unwrap() = None;
        unbank(key);
    }

    #[cfg(windows)]
    #[test]
    fn a_songs_own_audio_goes_only_for_a_whole_copy() {
        let _lock = crate::limits::tests::lock();
        let _ = std::fs::create_dir_all(bank());
        let key = "sp-rematchsong01";
        let base = bank().join(key);
        let source = Source::Match("Artist - Song".into(), 200, key.into(), Mark::Unknown);
        std::fs::write(base.with_extension("audio"), "the old match").unwrap();
        std::fs::write(base.with_extension("ok"), "").unwrap();
        std::fs::write(base.with_extension("id"), "oldmatch001").unwrap();
        std::fs::write(base.with_extension("q"), format!("{MATCHER} Artist - Song")).unwrap();
        std::fs::write(base.with_extension("pick"), "newmatch001").unwrap();
        std::fs::write(base.with_extension("stale"), "").unwrap();
        banked(|set| set.insert(key.to_owned()));

        // YouTube limiting noobify: the song plays what it has, nothing thrown away.
        crate::limits::tests::hold(&crate::limits::YOUTUBE_MEDIA);
        let cache = ensure(source.clone());
        assert!(cache.done.load(Ordering::Relaxed));
        assert_eq!(read(key, "audio").as_deref(), Some("the old match"));
        assert!(read(key, "ok").is_some() && read(key, "stale").is_some() && here_now(key));

        // YouTube answers but the new match is cut short: the old one stays.
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        *FAKE_DOWNLOAD.lock().unwrap() = Some("exit 1".into());
        assert!(!matches!(swap_in(source.clone()), Brought::Got));
        assert_eq!(read(key, "audio").as_deref(), Some("the old match"));
        assert!(read(key, "ok").is_some() && read(key, "swap").is_none());

        // It comes whole while the song plays: it waits beside it, and takes its place
        // the next time the song starts.
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo the new match".into());
        *PLAYING.lock().unwrap() = Some(key.into());
        let held = Streaming::hold(key.into());
        assert!(matches!(swap_in(source.clone()), Brought::Got));
        assert_eq!(read(key, "audio").as_deref(), Some("the old match"));
        drop(held);
        *PLAYING.lock().unwrap() = None;
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        let _ = ensure(source);
        assert_eq!(read(key, "audio").as_deref(), Some("the new match"));
        assert!(read(key, "stale").is_none() && read(key, "swapok").is_none() && read(key, "ok").is_some() && own_audio(key));

        // Remembered as a stand-in, but not marked as one on disk: the audio stays.
        let own = "ownaudio001";
        std::fs::write(bank().join(own).with_extension("audio"), "youtube's own").unwrap();
        std::fs::write(bank().join(own).with_extension("ok"), "").unwrap();
        banked(|set| set.insert(own.to_owned()));
        temps(|t| t.insert(own.to_owned(), false));
        tidy_stand_ins();
        assert_eq!(read(own, "audio").as_deref(), Some("youtube's own"));
        assert!(read(own, "ok").is_some() && own_audio(own));
    }

    /// A song here from SoundCloud for now is said so, counts as here, and is still to
    /// be brought in as far as a download goes.
    #[test]
    fn a_stand_in_is_marked_and_counted() {
        let key = "yt_mkstandin01";
        stand_in_here(key, false);
        let t = Track { uri: "youtube:mkstandin01".into(), name: "Artist - Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        assert!(banked_stand_in(&t) && is_banked(&t) && !is_own(&t));
        let (tally, failed) = crate::downloads::tally([&t]);
        assert_eq!((tally.done, tally.stand_ins, tally.failed, failed.len()), (1, 1, 0, 0));
        keep_stand_in(key);
        assert_eq!(read(key, "temp").as_deref(), Some(KEPT));
        forget_stand_in(key);
        assert!(!banked_stand_in(&t) && !is_banked(&t));
    }

    /// No internet is told from a song YouTube won't give: the first waits, and isn't
    /// noted against the song (see `downloads`).
    #[test]
    fn being_offline_is_not_the_song_failing() {
        let offline = "ERROR: [youtube] abc: Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed> (caused by TransportError)";
        assert!(offline_error(offline));
        assert!(reason(offline).contains("offline"));
        let gone = "ERROR: [youtube] Zz0Zz0Zz0Zz: Video unavailable. This video is unavailable";
        assert!(!offline_error(gone));
        assert_eq!(reason(gone), "This video was taken down");
    }

    #[test]
    fn chapters_in_descriptions() {
        let mix = "Thanks for listening!\n\nTracklist:\n00:00 Burial - Archangel\n03:58 Four Tet - Lush\n[1:02:03] Floating Points - Silhouettes\nFollow me on IG @someone";
        assert_eq!(super::chapters_in(mix, 4_000_000), vec![(0, "Burial - Archangel".into()), (238_000, "Four Tet - Lush".into()), (3_723_000, "Floating Points - Silhouettes".into())]);
        let numbered = "1. Song One 0:00\n2. Song Two 4:10\n3) Song Three 8:45";
        assert_eq!(super::chapters_in(numbered, 0).iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Song One", "Song Two", "Song Three"]);
        let colons = "00:00: adjustors1k - ID\n2:59: JaWh - ID\n7:33: Kettama - Picanya 2400";
        assert_eq!(super::chapters_in(colons, 3_568_331), vec![(0, "adjustors1k - ID".into()), (179_000, "JaWh - ID".into()), (453_000, "Kettama - Picanya 2400".into())]);
        // A lone time, or times out of order, aren't a tracklist.
        assert!(super::chapters_in("Recorded live 21:30 at the club", 0).is_empty());
        assert!(super::chapters_in("05:00 a\n01:00 b\n09:00 c", 0).is_empty());
        // Nor are times past the end of the mix.
        assert!(super::chapters_in("00:00 a\n10:00 b\n20:00 c", 900_000).is_empty());
    }

    #[test]
    fn one_video_wanting_a_sign_in_is_not_the_whole_computer_refused() {
        use super::note_refusal;
        use crate::limits::Why;
        let bot = "ERROR: [youtube] a: Sign in to confirm you're not a bot.";
        let mut gated = Vec::new();
        assert_eq!(note_refusal(&mut gated, "a", bot, 1000), None);
        // The same video again is still that video's.
        assert_eq!(note_refusal(&mut gated, "a", bot, 1100), None);
        // Another video within ten minutes: the computer.
        assert_eq!(note_refusal(&mut gated, "b", bot, 1200), Some(Why::Bot));
        // Long after, a refusal is one video's again.
        assert_eq!(note_refusal(&mut gated, "c", bot, 5000), None);
        assert_eq!(note_refusal(&mut Vec::new(), "d", "ERROR: [youtube] d: HTTP Error 429: Too Many Requests", 0), Some(Why::TooMany));
        assert_eq!(note_refusal(&mut Vec::new(), "e", "ERROR: [youtube] e: Video unavailable", 0), None);
        // A playlist's placeholders for videos that are gone aren't songs.
        let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        assert!(super::gone(&j(r#"{"id":"aaaaaaaaaaa","title":"[Deleted video]","channel":null,"duration":null}"#)));
        assert!(super::gone(&j(r#"{"id":"aaaaaaaaaaa","title":"[Private video]","channel":null,"duration":null}"#)));
        assert!(!super::gone(&j(r#"{"id":"aaaaaaaaaaa","title":"Redbone","channel":"Childish Gambino","duration":327}"#)));
        assert!(!super::gone(&j(r#"{"id":"aaaaaaaaaaa","title":"[Official Video]","channel":"X","duration":200}"#)));
    }

    #[test]
    fn soundcloud_api_answers_say_what_plays() {
        let hls = |protocol: &str, snipped: bool| serde_json::json!({"format": {"protocol": protocol}, "snipped": snipped});
        let track = |id: u64, policy: &str, codes: Vec<serde_json::Value>| serde_json::json!({"id": id, "title": "T", "user": {"username": "U"}, "policy": policy, "duration": 214000, "playback_count": 9, "permalink_url": format!("https://soundcloud.com/u/t{id}"), "artwork_url": "https://i1.sndcdn.com/artworks-x-large.jpg", "media": {"transcodings": codes}});
        let v = serde_json::json!({"collection": [
            track(1, "MONETIZE", vec![hls("hls", false)]),
            track(2, "MONETIZE", vec![hls("ctr-encrypted-hls", false), hls("cbc-encrypted-hls", false)]),
            track(3, "SNIP", vec![hls("hls", true)]),
            track(4, "BLOCK", vec![hls("progressive", false)]),
        ]});
        let (found, answers) = super::sound_api_tracks(&v);
        assert_eq!(answers, vec![("1".into(), true), ("2".into(), false), ("3".into(), false), ("4".into(), false)]);
        assert_eq!(found.len(), 1);
        let (t, plays) = &found[0];
        assert_eq!((t.uri.as_str(), t.duration_ms, *plays), ("soundcloud:1", 214000, 9));
        assert_eq!(t.art_big.as_deref(), Some("https://i1.sndcdn.com/artworks-x-t500x500.jpg"));
    }

    use super::credits;

    #[test]
    fn a_short_name_has_to_stand_where_a_credit_does() {
        for title in ["ye - cash cow (remix)", "cash cow - ye remix", "kanye west & ye mashup", "like that remix (ft. ye)", "ye"] {
            assert!(credits(title, "ye"), "{title}");
        }
        for title in ["ye samaa samaa hai ye pyar dj remix", "ye aankhen ye mast remix", "zikiri ye zarza remix", "mera dil ye pukare aaja dj remix", "yeat remix"] {
            assert!(!credits(title, "ye"), "{title}");
        }
    }

    #[test]
    fn a_song_is_matched_by_any_of_its_artists() {
        let fit = |name: &str, by: &str, secs: f64| super::fit_of("¥$, Kanye West, Ty Dolla $ign", "BURN", 111, name, by, secs, 1e6);
        assert!(fit("Kanye West & Ty Dolla $ign – BURN (Lyrics)", "musicismylife", 112.0).is_some());
        // Another song of the same name, by nobody credited.
        assert!(fit("yama✕WurtS - BURN", "yama", 137.0).is_none());
        assert!(fit("Usher - Burn (Official Video)", "Usher", 120.0).is_none());
    }

    /// "One Dance" (Drake, Wizkid, Kyla, 2:54), as the catalogue's record is matched:
    /// a piano cover by a karaoke act, and records named as the song by cover acts, all
    /// on "- Topic" channels, lose by far to the uploads of the song itself, whether the
    /// channel comes with " - Topic" (as YouTube Music names it) or without (as
    /// YouTube's search gives it).
    #[test]
    fn covers_on_a_topic_channel_lose_to_the_song_itself() {
        let fit = |name: &str, by: &str, length: f64, plays: f64| super::fit_of("Drake, Wizkid, Kyla", "One Dance", 174, name, by, length, plays);
        let real = [
            fit("One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Dymnd", 177.0, 50.7e6),
            fit("One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Drake Media", 175.0, 48.5e6),
            fit("Drake - One Dance (Lyrics) ft. Wizkid & Kyla", "Billion Stars", 175.0, 447.8e6),
        ];
        let least = real.iter().map(|f| f.expect("the song itself fits")).fold(f32::MAX, f32::min);
        assert!(least > 0.85, "{real:?}");
        for topic in [" - Topic", ""] {
            let covers = [
                ("piano", fit("One Dance (Piano Version) [Originally performed by Drake feat. Kyla & Wizkid] (feat. Kyla & Wizkid)", &format!("Karaoke Studio Sessions{topic}"), 174.0, 125.0)),
                ("Vchenay", fit("One Dance", &format!("Vchenay{topic}"), 171.0, 14e3)),
                ("8-bit", fit("One Dance", &format!("8-Bit Misfits{topic}"), 174.0, 1e4)),
            ];
            for (which, cover) in covers {
                assert!(cover.is_none_or(|c| c < least - 0.25), "{which}{topic}: {cover:?} against {least}");
            }
        }
    }

    /// The label's own "- Topic" channel keeps its mark when it is named for any of the
    /// song's artists, or several of them; and a word that marks a cover down doesn't
    /// when the song's own title or artist has it ("Piano Man").
    #[test]
    fn the_artists_own_topic_channel_and_a_song_named_so_keep_their_mark() {
        let fit = |by: &str| super::fit_of("Drake, Wizkid, Kyla", "One Dance", 174, "One Dance", by, 174.0, 1e6).unwrap();
        // (Title, credit, length and a million plays: 0.30 + 0.30 + 0.20 + 0.067; the label's own, 0.25 more.)
        let label = 0.30 + 0.30 + 0.20 + 6.0 / 90.0 + 0.25;
        for by in ["Drake - Topic", "Drake & Wizkid - Topic", "Drake, Wizkid - Topic", "Wizkid - Topic", "Kyla - Topic", "Drake feat. Wizkid - Topic"] {
            assert!((fit(by) - label).abs() < 0.01, "{by}: {}", fit(by));
        }
        assert!(fit("Karaoke Studio Sessions - Topic") < 0.6);
        let piano = super::fit_of("Billy Joel", "Piano Man", 339, "Piano Man", "Billy Joel - Topic", 339.0, 1e7).unwrap();
        assert!((piano - (0.80 + 7.0 / 90.0 + 0.25)).abs() < 0.01, "{piano}");
        // (Its live take is still marked down.)
        assert!(super::fit_of("Billy Joel", "Piano Man", 339, "Piano Man (Live)", "Billy Joel - Topic", 339.0, 1e7).unwrap() < piano - 0.1);
        let quartet = super::fit_of("Vitamin String Quartet", "Viva La Vida", 240, "Viva La Vida", "Vitamin String Quartet - Topic", 240.0, 1e6).unwrap();
        assert!((quartet - label).abs() < 0.01, "{quartet}");
        // A quartet playing someone else's song, by its channel alone.
        let covered = super::fit_of("Coldplay", "Viva La Vida", 240, "Viva La Vida (Coldplay)", "Vitamin String Quartet", 240.0, 1e6).unwrap();
        let elsewhere = super::fit_of("Coldplay", "Viva La Vida", 240, "Viva La Vida (Coldplay)", "Some Uploader", 240.0, 1e6).unwrap();
        assert!((elsewhere - covered - 0.25).abs() < 0.001, "{covered} against {elsewhere}");
    }

    /// Matching stands without YouTube Music: with no "Songs" answer at all (as once
    /// `ytm_songs` is retired), "One Dance" is still matched from YouTube's own uploads,
    /// the song itself first and the covers after it.
    #[test]
    fn searched_matches_from_youtubes_uploads_alone_without_youtube_music() {
        use super::tests_web::{matched, video};
        let web = vec![
            video("Uva3ynLVKXg", "One Dance (Piano Version) [Originally performed by Drake feat. Kyla & Wizkid] (feat. Kyla & Wizkid)", "Karaoke Studio Sessions", "2:54", "125 views"),
            video("KrgalYMImJE", "One Dance", "Vchenay", "2:51", "14,000 views"),
            video("Tb5R8HcCK-M", "One Dance", "8-Bit Misfits", "2:54", "10,000 views"),
            video("ki0Ocze98U8", "Drake - One Dance (Lyrics) ft. Wizkid & Kyla", "Billion Stars", "2:55", "447,800,000 views"),
            video("FOqKN-ouAUE", "One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Drake Media", "2:55", "48,500,000 views"),
            video("mym4sKoAnKs", "One Dance (feat. WizKid & Kyla) - Drake (Official Audio)", "Dymnd", "2:57", "50,700,000 views"),
        ];
        let real = ["mym4sKoAnKs", "FOqKN-ouAUE", "ki0Ocze98U8"];
        for mark in [Mark::Unknown, Mark::Explicit, Mark::Clean] {
            let ids = matched("Drake, Wizkid, Kyla - One Dance", 174, web.clone(), None, mark);
            assert!(real.contains(&ids[0].as_str()), "{ids:?}");
            let last_real = ids.iter().rposition(|id| real.contains(&id.as_str())).unwrap();
            for cover in ["Uva3ynLVKXg", "KrgalYMImJE", "Tb5R8HcCK-M"] {
                assert!(ids.iter().position(|id| id == cover).is_none_or(|at| at > last_real), "{cover}: {ids:?}");
            }
        }
    }

    /// A channel named with a word that marks a video down ("Live Nation", "Dance
    /// Music") puts up records too: only a video's title is looked at for those.
    #[test]
    fn a_labels_channel_name_marks_nothing_down() {
        let fit = |by: &str| super::fit_of("Coldplay", "Viva La Vida", 240, "Coldplay - Viva La Vida", by, 240.0, 1e6).unwrap();
        let plain = fit("Some Uploader");
        for by in ["Live Nation", "Dance Music", "Loop Records", "Reverb Records", "Festival Records", "Clean Cuts", "Demo Tapes"] {
            assert!((fit(by) - plain).abs() < 0.001, "{by}: {} against {plain}", fit(by));
        }
        // A cover act's channel still is.
        assert!(fit("Piano Covers Club") < plain - 0.2);
    }

    /// A band named with such a word ("Live", "Clean Bandit") is not marked down for
    /// its own name in the title, but its live take or clean edit is.
    #[test]
    fn a_bands_name_is_not_its_videos_word() {
        let live = |name: &str| super::fit_of("Live", "Lightning Crashes", 325, name, "Some Uploader", 325.0, 1e6).unwrap();
        let record = live("Live - Lightning Crashes");
        assert!((live("Live - Lightning Crashes (Live)") - (record - 0.15)).abs() < 0.001);
        assert!((live("Live - Lightning Crashes - Live at Woodstock") - (record - 0.15)).abs() < 0.001);
        let clean = |name: &str| super::fit_of("Clean Bandit", "Rather Be", 227, name, "Some Uploader", 227.0, 1e6).unwrap();
        let record = clean("Clean Bandit - Rather Be");
        assert!((clean("Clean Bandit - Rather Be (Clean)") - (record - 0.35)).abs() < 0.001);
        // Without the band named in it, the word in brackets is the video's.
        let named_by_channel = |name: &str| super::fit_of("Live", "Lightning Crashes", 325, name, "Live", 325.0, 1e6).unwrap();
        assert!(named_by_channel("Lightning Crashes (Live)") < named_by_channel("Lightning Crashes") - 0.1);
        // And a song named with the word keeps it: "Dance Monkey".
        let dance = super::fit_of("Tones And I", "Dance Monkey", 210, "Tones And I - Dance Monkey (Official Video)", "Some Uploader", 210.0, 1e6).unwrap();
        let other = super::fit_of("Tones And I", "Dance Monkey", 210, "Tones And I - Dance Monkey (Official Video)", "Other Uploader", 210.0, 1e6).unwrap();
        assert!((dance - other).abs() < 0.001 && dance > 0.95, "{dance}");
    }

    /// The record cleaned up for radio ("Clean", "Radio Edit", "Edited", "Censored")
    /// loses to the one as it was made, even on the artist's own channel.
    #[test]
    fn the_record_as_it_was_made_comes_before_the_cleaned_up_one() {
        let fit = |name: &str, by: &str| super::fit_of("Kendrick Lamar", "HUMBLE.", 177, name, by, 177.0, 1.6e9).unwrap();
        let made = fit("HUMBLE.", "Kendrick Lamar - Topic");
        let uploaded = fit("Kendrick Lamar - HUMBLE. (Official Audio)", "Some Uploader");
        for edit in ["(Clean)", "(Radio Edit)", "(Edited)", "[Censored]", "- Clean Version"] {
            let cleaned = fit(&format!("HUMBLE. {edit}"), "Kendrick Lamar - Topic");
            assert!(cleaned < made - 0.3 && cleaned < uploaded - 0.1, "{edit}: {cleaned} against {made}, {uploaded}");
        }
    }

    /// An artist's name written plainly still credits the song: "ASAP Rocky" for
    /// "A$AP Rocky", "Rosalia" for "Rosalía", "Pink" for "P!nk", "Tiesto" for "Tiësto".
    #[test]
    fn an_artist_written_plainly_is_still_the_artist() {
        let same = |artist: &str, title: &str, secs: u32, as_written: &str, plainly: &str| {
            let fit = |name: &str| super::fit_of(artist, title, secs, &format!("{name} - {title} (Official Audio)"), "Some Uploader", secs as f64, 1e6);
            let (a, b) = (fit(as_written).unwrap(), fit(plainly).unwrap());
            assert!((a - b).abs() < 0.001, "{plainly}: {b} against {a}");
            // (And by the channel's name alone.)
            let by = |by: &str| super::fit_of(artist, title, secs, title, by, secs as f64, 1e6).unwrap();
            assert!((by(as_written) - by(plainly)).abs() < 0.001, "{plainly} as the channel");
        };
        same("A$AP Rocky", "Praise The Lord", 205, "A$AP Rocky", "ASAP Rocky");
        same("Rosalía", "Malamente", 150, "ROSALÍA", "ROSALIA");
        same("P!nk", "So What", 215, "P!nk", "Pink");
        same("Tiësto", "The Business", 164, "Tiësto", "Tiesto");
        // On its own "- Topic" channel, written plainly: the label's own still.
        let topic = |by: &str| super::fit_of("Rosalía", "Malamente", 150, "Malamente", by, 150.0, 1e6).unwrap();
        assert!((topic("ROSALIA - Topic") - topic("ROSALÍA - Topic")).abs() < 0.001 && topic("ROSALIA - Topic") > 1.05);
    }

    #[test]
    fn whole_words_are_counted() {
        assert_eq!(super::times_said("Live - Lightning Crashes (Live)", "live"), 2);
        assert_eq!(super::times_said("One Dance [8-Bit Version]", "8-bit"), 1);
        assert_eq!(super::times_said("Delivery", "live"), 0);
        assert_eq!(super::times_said("Originally Performed by Drake", "originally performed"), 1);
    }

    #[test]
    fn a_longer_name_only_has_to_be_whole_words() {
        assert!(credits("mf doom doomsday remix", "mf doom"));
        assert!(credits("drake type beat", "drake"));
        assert!(!credits("drakeo the ruler remix", "drake"));
    }

    #[test]
    fn a_music_video_is_known_by_what_youtube_says_not_by_its_title() {
        use crate::video::Kind;
        // An official video titled with the song's name alone is still a video.
        assert!(super::own_picture("Kendrick Lamar - HUMBLE.", Some(Kind::Video)));
        // The label's audio is the record, whatever the title says.
        assert!(!super::own_picture("HUMBLE. (Official Video)", Some(Kind::Record)));
        // Filed as music videos, but the record with a still or its words.
        assert!(!super::own_picture("Cardi B - WAP feat. Megan Thee Stallion [Official Audio]", Some(Kind::Video)));
        assert!(!super::own_picture("Cardi B - WAP [Official Lyric Video]", Some(Kind::Video)));
        // Where YouTube has no word, the title is what there is.
        assert!(super::own_picture("Kendrick Lamar - HUMBLE. (Official Video)", None));
        assert!(!super::own_picture("Kendrick Lamar - HUMBLE.", None));
        assert!(!super::own_picture("HUMBLE. (Lyric Video)", Some(Kind::Other)));
    }

    #[test]
    fn a_clock_is_read_in_seconds() {
        assert_eq!(super::clock_secs("4:13"), Some(253.0));
        assert_eq!(super::clock_secs(" 1:02:03 "), Some(3723.0));
        assert_eq!(super::clock_secs("593M views"), None);
    }
}

/// Every request of YouTube passes its gate (see `limits`).
#[cfg(test)]
pub(crate) mod gate_tests {
    use super::*;
    use crate::limits;

    /// Requests that got as far as yt-dlp or YouTube's web service, by service.
    static REACHED: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

    pub(crate) fn reached(service: &'static str) {
        REACHED.lock().unwrap().push(service);
    }

    fn reached_of(service: &str) -> usize {
        REACHED.lock().unwrap().iter().filter(|s| **s == service).count()
    }

    /// The music check's verdict is beta.8's, word for word, and the player answer
    /// `video::kind` already has gives the very same verdict: kept, it changes no
    /// entry, only saves the check. A refusal says nothing either way.
    #[test]
    fn a_player_answer_in_hand_gives_the_checks_own_verdict() {
        let beta8 = |v: &Value| -> Option<bool> {
            if v["videoDetails"]["musicVideoType"].is_string() {
                return Some(true);
            }
            Some(v["microformat"]["microformatDataRenderer"]["category"].as_str()? == "Music")
        };
        let answers = [
            serde_json::json!({ "videoDetails": { "musicVideoType": "MUSIC_VIDEO_TYPE_OMV" } }),
            serde_json::json!({ "videoDetails": { "musicVideoType": "MUSIC_VIDEO_TYPE_PODCAST_EPISODE" } }),
            serde_json::json!({ "videoDetails": {}, "microformat": { "microformatDataRenderer": { "category": "Music" } } }),
            serde_json::json!({ "videoDetails": {}, "microformat": { "microformatDataRenderer": { "category": "Gaming" } } }),
            serde_json::json!({ "playabilityStatus": { "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you're not a bot" } }),
        ];
        for v in &answers {
            assert_eq!(filed_said(v), beta8(v), "{v}");
        }
        // Kept from an answer in hand: the filter then decides as the check would have,
        // asking nothing.
        let _lock = limits::tests::lock();
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        player_answered("inhandyes01", &answers[2]);
        player_answered("inhandno001", &answers[3]);
        player_answered("inhandnone1", &answers[4]);
        let kept = CHECKS.with(|checks, _| checks.clone());
        let now = crate::now_secs();
        CHECKS.with(|checks, _| {
            *checks = crate::limits::Hour::default();
            (0..CHECKS_AN_HOUR).for_each(|_| checks.add(now));
        });
        let ids = ["inhandyes01", "inhandno001", "inhandnone1"].map(String::from);
        let mut yes: Vec<String> = music_among(&ids).into_iter().collect();
        yes.sort();
        // (The refusal's video is unknown: with no checks left it passes, as in beta.8.)
        assert_eq!(yes, ["inhandnone1", "inhandyes01"]);
        CHECKS.with(|checks, _| *checks = kept);
    }

    /// With the suggestions' checks spent (only the songs' twenty left) or every one of
    /// the hour's spent, the music filter asks nothing and lets every video not known
    /// through, as in beta.8: no entry of Home, a crate, a playlist, a radio or a
    /// search is cut for want of a check. (They all go through `music_among`.)
    #[test]
    fn with_the_checks_spent_nothing_unchecked_is_cut() {
        let _lock = limits::tests::lock();
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        let kept = CHECKS.with(|checks, _| checks.clone());
        let now = crate::now_secs();
        let tracks: Vec<Track> = ["spentchk001", "spentchk002", "spentchk003"].iter().map(|id| Track { uri: format!("youtube:{id}"), ..Default::default() }).collect();
        for used in [CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS, CHECKS_AN_HOUR] {
            CHECKS.with(|checks, _| {
                *checks = crate::limits::Hour::default();
                (0..used).for_each(|_| checks.add(now));
            });
            let reached = reached_of("YouTube");
            assert_eq!(music_only(tracks.clone()).len(), 3, "{used} checks used: entries were cut");
            assert_eq!(music_among(&["spentchk004".to_owned()]).len(), 1);
            assert_eq!(reached_of("YouTube"), reached, "nothing asked");
            assert_eq!(CHECKS.with(|checks, _| checks.count()), used);
        }
        CHECKS.with(|checks, _| *checks = kept);
    }

    /// With only some checks left, the videos they don't reach are shown, as all are
    /// with none left; one asked about is left out only when YouTube says it isn't
    /// music, or it couldn't be checked while others could (beta.8's rule).
    #[test]
    fn checks_running_short_leave_the_unasked_shown() {
        let _lock = limits::tests::lock();
        let ids: Vec<String> = ["shortchk001", "shortchk002", "shortchk003", "shortchk004", "shortchk005"].iter().map(|s| s.to_string()).collect();
        let said = |id: &str| match id {
            "shortchk001" => Some(Some(true)),
            "shortchk002" => Some(Some(false)),
            "shortchk003" => Some(None),
            _ => panic!("{id} asked past the checks left"),
        };
        let shown = music_among_with(&ids, 3, said);
        let mut shown: Vec<_> = shown.into_iter().collect();
        shown.sort();
        assert_eq!(shown, ["shortchk001", "shortchk004", "shortchk005"]);
        // Checks that run out while asking (another list spent them meanwhile) leave
        // what they didn't reach shown too.
        let ids: Vec<String> = ["shortchk011", "shortchk012", "shortchk013"].iter().map(|s| s.to_string()).collect();
        let said = |id: &str| match id {
            "shortchk011" => Some(Some(false)),
            "shortchk012" => Some(None),
            _ => None,
        };
        let mut shown: Vec<_> = music_among_with(&ids, 3, said).into_iter().collect();
        shown.sort();
        assert_eq!(shown, ["shortchk013"]);
    }

    /// `filed_as_music` itself refuses to spend the last `CHECKS_KEPT_FOR_SONGS` (20)
    /// checks reserved for playing songs, even when called directly without `music_among`'s
    /// pre-filter.
    #[test]
    fn filed_as_music_keeps_the_last_twenty_checks_for_songs() {
        let _lock = limits::tests::lock();
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        struct RestoreChecks(crate::limits::Hour);
        impl Drop for RestoreChecks {
            fn drop(&mut self) {
                CHECKS.with(|checks, _| *checks = std::mem::take(&mut self.0));
            }
        }
        let _restore = RestoreChecks(CHECKS.with(|checks, _| checks.clone()));
        let now = crate::now_secs();
        let ceiling = CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS;
        // One below the reserve ceiling: `filed_as_music` may take that final list check.
        CHECKS.with(|checks, _| {
            *checks = crate::limits::Hour::default();
            (0..ceiling - 1).for_each(|_| checks.add(now));
        });
        assert!(filed_as_music("reservechk01").is_some(), "one check left before reserve: allowed");
        assert_eq!(CHECKS.with(|checks, _| checks.count()), ceiling);
        // At the reserve ceiling (40/60 spent, 20 kept for songs): `filed_as_music` returns
        // None and spends neither a check nor a YouTube call.
        let reached = reached_of("YouTube");
        assert_eq!(filed_as_music("reservechk02"), None, "must not spend the last {CHECKS_KEPT_FOR_SONGS} checks reserved for songs");
        assert_eq!(CHECKS.with(|checks, _| checks.count()), ceiling);
        assert_eq!(reached_of("YouTube"), reached, "no YouTube check reached at the reserve ceiling");
    }

    /// When every player check in a batch returns `None` (network/service outage),
    /// `music_among_with` fails open and keeps all checked tracks without caching them.
    #[test]
    fn music_among_keeps_all_tracks_when_every_check_fails() {
        let _lock = limits::tests::lock();
        let ids: Vec<String> = ["downchk0001", "downchk0002"].iter().map(|s| (*s).to_owned()).collect();
        let mut shown: Vec<String> = music_among_with(&ids, 2, |_| Some(None)).into_iter().collect();
        shown.sort();
        assert_eq!(shown, ["downchk0001", "downchk0002"], "outage (every check returned None) must fail open and keep all tracks");
        assert_eq!(filed_known("downchk0001"), None);
        assert_eq!(filed_known("downchk0002"), None);
    }

    /// The checks kept for the song playing (the last twenty of the hour's) go to it
    /// alone: anything else (a song to come, a shelf's rows) asks from the first forty
    /// only. A song takes `CHECKS_A_SONG` an hour at most from either, retries
    /// included, and past them leaves the rest to the next.
    #[test]
    fn the_kept_checks_go_to_the_song_playing_four_a_song() {
        let _lock = limits::tests::lock();
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        let kept = CHECKS.with(|checks, _| checks.clone());
        let now = crate::now_secs();
        // Only the songs' twenty are left.
        CHECKS.with(|checks, _| {
            *checks = crate::limits::Hour::default();
            (0..CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS).for_each(|_| checks.add(now));
        });
        let used = || CHECKS.with(|checks, _| checks.count());
        let at_first = used();
        // Not the song playing (a song to come, a shelf's rows): not one of them.
        let ids: Vec<String> = (0..6).map(|i| format!("listedkd{i:03}")).collect();
        ask_candidate_kinds(&ids.iter().collect::<Vec<_>>(), Spend::Listed);
        assert!(crate::video::kind("listedown01", Spend::Listed).is_none());
        assert_eq!(used(), at_first, "only the song playing may take the kept checks");
        assert_eq!(checks_left_for(Spend::Listed), 0);
        // The song playing: its own upload, then its video's candidates, four in all.
        let song = "spotify:track:keptcheckssong1";
        assert!(crate::video::kind("keptown0001", Spend::Playing(song)).is_none());
        let candidates: Vec<String> = (0..6).map(|i| format!("keptcand{i:03}")).collect();
        ask_candidate_kinds(&candidates.iter().collect::<Vec<_>>(), Spend::Playing(song));
        assert_eq!(used(), at_first + CHECKS_A_SONG, "the song's four, not seven");
        // Its retries count toward the same four: none left for it.
        assert_eq!(checks_left_for(Spend::Playing(song)), 0);
        assert!(crate::video::kind("keptown0002", Spend::Playing(song)).is_none());
        assert!(crate::video::kind("keptcand005", Spend::Playing(song)).is_none());
        assert_eq!(used(), at_first + CHECKS_A_SONG);
        // The next song still has its own.
        let next = "youtube:keptcheckssong2";
        assert_eq!(checks_left_for(Spend::Playing(next)), CHECKS_A_SONG);
        assert_eq!(checks_left(0), CHECKS_KEPT_FOR_SONGS - CHECKS_A_SONG);
        assert!(crate::video::kind("keptnext001", Spend::Playing(next)).is_none());
        assert_eq!(used(), at_first + CHECKS_A_SONG + 1);
        // Nor from the first forty, free again: its four count wherever they came from.
        CHECKS.with(|checks, _| checks.times.clear());
        assert!(crate::video::kind("keptown0003", Spend::Playing(song)).is_none());
        assert_eq!(used(), 0);
        assert_eq!(checks_left_for(Spend::Playing(next)), CHECKS_A_SONG - 1);
        CHECKS.with(|checks, _| *checks = kept);
    }

    /// A song's share is the hour's own: read back from the hour's file after a restart,
    /// a song that took its four takes none, and an hour on it has them again.
    #[test]
    fn a_songs_four_checks_hold_across_a_restart() {
        let dir = std::env::temp_dir().join(format!("noobify-test-song-checks-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join("youtube-checks.json");
        let (song, other, now) = ("youtube:restartsong1", "spotify:track:restartsong2", 1_000 * 3600);
        let mut hour = crate::limits::Hour::default();
        for _ in 0..CHECKS_A_SONG {
            assert!(take_song_check(&mut hour, now, song));
        }
        assert!(!take_song_check(&mut hour, now, song), "its four are taken");
        hour.write(&file);
        // Opened again ten minutes on: still taken, while another song has its own.
        let mut back = crate::limits::Hour::read(&file, now + 600, CHECKS_AN_HOUR);
        assert_eq!(back.count(), CHECKS_A_SONG);
        assert!(!take_song_check(&mut back, now + 600, song));
        assert!(take_song_check(&mut back, now + 600, other));
        // An hour on, the song's are gone from the file as read.
        let mut later = crate::limits::Hour::read(&file, now + 3600, CHECKS_AN_HOUR);
        assert_eq!(later.count_for(song), 0);
        assert!(take_song_check(&mut later, now + 3600, song));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Kept to IPv4 (see `health`), every yt-dlp that asks YouTube is told so where all of
    /// them are made; SoundCloud is asked as ever.
    #[test]
    fn yt_dlp_is_kept_to_ipv4_for_youtube_alone() {
        assert_eq!((over(true, true), over(true, false), over(false, true)), (Some("--force-ipv4"), None, None));
        let src = include_str!("youtube.rs").replace("\r\n", "\n");
        assert_eq!(src.matches("let mut c = tool(\"yt-dlp\");\n    c.args(YT_DLP_ONLY).args(over(pass.of_youtube(), health::ipv4_only()));").count(), 1);
    }

    /// While YouTube (and SoundCloud) limit noobify, nothing anyone can do asks either:
    /// every way in is turned away at the gate, before yt-dlp or a request.
    #[test]
    fn nothing_reaches_youtube_while_it_limits_noobify() {
        let _lock = limits::tests::lock();
        limits::tests::hold(&limits::YOUTUBE_MEDIA);
        limits::tests::hold(&limits::YOUTUBE_BROWSE);
        limits::tests::hold(&limits::SOUNDCLOUD);
        let (reached_before, turned_before) = (reached_of("YouTube") + reached_of("SoundCloud"), limits::tests::turned("YouTube") + limits::tests::turned("YouTube browse"));
        let song = Track { uri: "youtube:zzzzzzzzzz1".into(), name: "Artist - Song".into(), artists: "Artist".into(), duration_ms: 200_000, ..Default::default() };
        // What a click, a search, a pasted link, a page, Dig and the radio ask for.
        assert!(search("gate test words").is_empty());
        assert!(search_counted("gate test words").is_empty());
        assert!(search_recent("gate test words").is_empty());
        assert!(open("https://www.youtube.com/watch?v=zzzzzzzzzz2").is_err());
        assert!(open("https://www.youtube.com/playlist?list=PLgatetest").is_err());
        assert!(playlist_counted("https://www.youtube.com/playlist?list=PLgatetest").is_empty());
        assert!(playlists("gate test topic").is_empty());
        assert!(long_mixes("gate test topic").is_empty());
        assert!(mix("zzzzzzzzzz3").is_empty());
        assert!(chapters("zzzzzzzzzz4").is_empty());
        assert!(music_videos("gate test words").is_none_or(|v| v.is_empty()));
        assert!(search_songs("gate test words").is_empty());
        assert!(official_videos("Gate Artist", "Gate Song", 200, Spend::Playing("youtube:gatetest")).is_none_or(|(v, _)| v.is_empty()));
        assert!(music_only(vec![song.clone()]).len() <= 1);
        assert!(crate::captions::fetch("zzzzzzzzzz5", "").is_none());
        assert!(crate::video::kind("zzzzzzzzzz6", Spend::Playing("youtube:zzzzzzzzzz6")).is_none());
        assert!(sound_search("gate test words", 5).is_empty());
        // The song itself, as a click on it starts it (and the bank fetches it). (Not
        // `ensure` itself, which keeps what comes in the song bank of the profile.)
        let Err(NotAsked::Why(why)) = download(&Source::Video("zzzzzzzzzz7".into(), Some(("Artist - Song".into(), 200))), false, true, None, &mut Vec::new(), None, &|| false) else { panic!("asked while YouTube limited noobify") };
        assert!(why.contains("YouTube is limiting noobify"), "{why}");
        assert!(download(&Source::Match("Artist - Song".into(), 200, "sp-gatetest".into(), Mark::Unknown), true, true, None, &mut Vec::new(), None, &|| false).is_err());
        assert!(download(&Source::Video("soundcloud:123".into(), None), false, true, None, &mut Vec::new(), None, &|| false).is_err());
        assert!(matches!(bring(Source::Match("Artist - Song".into(), 200, "sp-gatetest".into(), Mark::Unknown)), Brought::Waiting));
        assert_eq!(reached_of("YouTube") + reached_of("SoundCloud"), reached_before, "something reached YouTube or SoundCloud past the gate");
        assert!(limits::tests::turned("YouTube") + limits::tests::turned("YouTube browse") > turned_before + 10);
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        limits::tests::open(&limits::YOUTUBE_BROWSE);
        limits::tests::open(&limits::SOUNDCLOUD);
    }

    /// While YouTube holds noobify off for real (a refusal's hold, not a pretended one),
    /// the listener's own song asks nothing of it: no try of their own, for a matched
    /// record or a video, and no yt-dlp started for YouTube. (It was one try a song.)
    #[test]
    fn a_real_hold_keeps_even_the_listeners_own_song_from_youtube() {
        let _lock = limits::tests::lock();
        limits::tests::hold(&limits::YOUTUBE_MEDIA);
        limits::tests::hold(&limits::SOUNDCLOUD);
        let reached = reached_of("YouTube");
        let attempts = limits::e2e_counts::attempts("YouTube");
        let sources = [
            Source::Match("Holdtest Artist - Holdtest Song".into(), 200, "sp-holdtest01".into(), Mark::Unknown),
            Source::Video("holdtest001".into(), Some(("Holdtest Artist - Holdtest Video".into(), 200))),
        ];
        for source in sources {
            let key = key_of(&source);
            let cache = ensure_for(source, true, true);
            let until = std::time::Instant::now() + Duration::from_secs(30);
            while !cache.done.load(Ordering::Relaxed) && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(cache.done.load(Ordering::Relaxed), "{key} was never given up on");
            assert_eq!(cache.bytes.load(Ordering::Relaxed), 0);
            assert!(!SENT.lock().unwrap().iter().any(|(k, by)| *k == key && *by == "YouTube"), "{key} was asked of YouTube");
            let why = cache.why.lock().unwrap().clone();
            assert!(why.contains("YouTube") && why.contains("SoundCloud"), "{why}");
            for ext in ["audio", "q", "ok", "id"] {
                let _ = std::fs::remove_file(bank().join(&key).with_extension(ext));
            }
        }
        assert_eq!(limits::e2e_counts::attempts("YouTube"), attempts, "a request of YouTube passed its gate");
        assert_eq!(reached_of("YouTube"), reached, "the listener's song reached YouTube while it held noobify off");
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        limits::tests::open(&limits::SOUNDCLOUD);
    }

    /// With nothing found that fits the song, what YouTube puts first is played, but never
    /// kept as its match for the month; a match that fits is.
    #[test]
    fn a_guess_at_a_song_nothing_fits_is_played_but_never_kept() {
        use super::tests_web::{matched_kept, video};
        let query = "Guesstest Artist - Guesstest Song";
        let others = vec![video("guessvid001", "Something Else Entirely", "Nobody", "9:59", "12 views"), video("guessvid002", "Another Thing", "Nobody", "1:01", "3 views")];
        for mark in [Mark::Unknown, Mark::Clean, Mark::Explicit] {
            let (ids, kept) = matched_kept(query, 200, others.clone(), Some(Vec::new()), mark);
            assert_eq!(ids, ["guessvid001"], "{mark:?}");
            assert!(!kept, "{mark:?}: a guess was kept for the month");
        }
        let (ids, kept) = matched_kept(query, 200, vec![video("guessvid003", "Guesstest Song", "Guesstest Artist", "3:20", "5,000 views")], Some(Vec::new()), Mark::Unknown);
        assert!(ids == ["guessvid003"] && kept, "{ids:?}");
    }

    /// A song's mark goes with it to its match: explicit, said by Spotify to be clean, or
    /// not known; the same words are searched for either way.
    #[test]
    fn a_songs_mark_goes_with_it_to_its_match() {
        for (explicit, clean, want) in [(true, false, Mark::Explicit), (false, true, Mark::Clean), (false, false, Mark::Unknown)] {
            let track = Track { uri: "spotify:track:marktest0000000000000a".into(), name: "Song".into(), artists: "Artist".into(), duration_ms: 200_000, explicit, clean, ..Default::default() };
            assert!(matches!(source_for(&track, true), Some(Source::Match(q, 200, _, mark)) if q == "Artist - Song" && mark == want), "{want:?}");
        }
    }

    /// While YouTube refuses this computer a song's match is only what was found before:
    /// nothing found meanwhile is kept as it for the month, and nothing is asked.
    #[test]
    fn a_match_is_never_kept_while_youtube_refuses() {
        let _lock = limits::tests::lock();
        limits::tests::hold(&limits::YOUTUBE_MEDIA);
        limits::tests::hold(&limits::SOUNDCLOUD);
        let query = "Poisontest Artist - Poisontest Song";
        let name = match_name(query, 200, Mark::Unknown);
        let _ = std::fs::remove_file(kept_file(&name));
        assert!(searched(query, 200, Mark::Unknown).is_empty());
        assert!(!kept_file(&name).exists(), "a match was kept while YouTube refused");
        // What was found before is had as it was, without asking.
        drop(kept_anew(&name, |_: &Vec<String>| false, || vec!["poisonyt001".to_owned()]));
        let reached = reached_of("YouTube") + reached_of("SoundCloud");
        assert_eq!(searched(query, 200, Mark::Unknown), ["poisonyt001"]);
        assert_eq!(reached_of("YouTube") + reached_of("SoundCloud"), reached);
        let _ = std::fs::remove_file(kept_file(&name));
        limits::tests::open(&limits::YOUTUBE_MEDIA);
        limits::tests::open(&limits::SOUNDCLOUD);
    }

    /// A video that wanted a sign-in is asked for again once YouTube is back, or ten
    /// minutes on, whichever is first.
    #[test]
    fn a_videos_sign_in_is_asked_again_once_youtube_is_back_or_ten_minutes_on() {
        let _lock = limits::tests::lock();
        let now = crate::now_secs();
        GATED.lock().unwrap().extend([("gatedvid001".to_owned(), now), ("gatedvid002".to_owned(), now - 601)]);
        let video = |id: &str| Source::Video(id.into(), None);
        assert!(gated(&video("gatedvid001")));
        assert!(!gated(&video("gatedvid002")), "ten minutes on, it is asked again");
        lifted();
        assert!(!gated(&video("gatedvid001")), "YouTube back: it is asked again");
        assert!(GATED.lock().unwrap().is_empty());
    }

    /// A version picked on SoundCloud comes while YouTube refuses this computer (it is
    /// SoundCloud's to send); one picked on YouTube waits.
    #[cfg(windows)]
    #[test]
    fn a_version_picked_on_soundcloud_comes_while_youtube_refuses() {
        let _lock = limits::tests::lock();
        limits::tests::hold(&limits::YOUTUBE_MEDIA);
        limits::tests::open(&limits::SOUNDCLOUD);
        assert!(matches!(swap_in(Source::Video("swapyt00001".into(), None)), Brought::Waiting));
        *FAKE_DOWNLOAD.lock().unwrap() = Some("echo soundcloud's audio".into());
        // (However long a fake download takes to start on a busy PC.)
        *GUARD_WAITS.lock().unwrap() = Some((Duration::from_secs(60), Duration::from_secs(60)));
        let _ = std::fs::create_dir_all(bank());
        let source = Source::Video("soundcloud:150001".into(), None);
        let key = key_of(&source);
        let got = swap_in(source);
        *FAKE_DOWNLOAD.lock().unwrap() = None;
        *GUARD_WAITS.lock().unwrap() = None;
        let said = match &got { Brought::Here => "here".to_owned(), Brought::Got => "got".to_owned(), Brought::Failed(why) => why.clone(), _ => "waiting".to_owned() };
        assert!(matches!(got, Brought::Got), "SoundCloud's version waited on YouTube: {said}");
        for ext in ["swap", "swapid", "swapok", "audio", "ok"] {
            let _ = std::fs::remove_file(bank().join(&key).with_extension(ext));
        }
        limits::tests::open(&limits::YOUTUBE_MEDIA);
    }

    /// Nothing outside the gate starts yt-dlp or asks YouTube's servers itself: every
    /// way to YouTube is `yt_dlp` or `ask_youtube`, which take the gate's pass. (Its
    /// covers, from its picture servers, are plain pictures, not what it limits.)
    #[test]
    fn nothing_but_the_gate_asks_youtube() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut seen = 0;
        // (Built from parts, so this test's own words aren't taken for what it looks for.)
        let ytdlp = format!("tool(\"{}\")", "yt-dlp");
        let spawned = format!("Command::new(\"{}", "yt-dlp");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            let mut within = String::new();
            for (n, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                if let Some(rest) = code.strip_prefix("fn ").or_else(|| code.strip_prefix("pub fn ")).or_else(|| code.strip_prefix("pub(crate) fn ")) {
                    within = rest.split(['(', '<']).next().unwrap_or_default().to_owned();
                }
                let at = format!("{name}:{} (in {within})", n + 1);
                let allowed = name == "youtube.rs" && (within == "yt_dlp" || within == "keep_current");
                assert!(!line.contains(&ytdlp) || allowed, "{at}: yt-dlp is started only by `youtube::yt_dlp`, with the gate's pass: {line}");
                assert!(!line.contains(&spawned), "{at}: {line}");
                let host = ["youtube.com/", "youtu.be/", "googlevideo.com"].iter().any(|h| line.contains(h));
                let asks = [".post(", ".get(", "http::get", "http::post", ".call()", "send_json"].iter().any(|w| line.contains(w));
                let gate = name == "youtube.rs" && within == "ask_youtube";
                assert!(!(host && asks) || gate, "{at}: YouTube is asked only through `youtube::ask_youtube`, with the gate's pass: {line}");
            }
        }
        assert!(seen > 40);
    }

    /// Once YouTube is back, every stand-in goes but the one playing (it plays to its
    /// end, and goes the next time its song starts) and one still arriving.
    #[test]
    fn stand_ins_are_let_go_of_once_youtube_is_back_but_not_mid_song() {
        let kept = vec!["sp-c".to_owned(), "sp-a".into(), "sp-playing".into(), "sp-arriving".into()];
        assert_eq!(stand_ins_to_let_go(kept, Some("sp-playing"), &["sp-arriving".into()]), ["sp-a", "sp-c"]);
        assert!(stand_ins_to_let_go(Vec::new(), None, &[]).is_empty());
    }

    /// What YouTube says to yt-dlp of this computer, as yt-dlp prints it.
    const COMPUTER_REFUSED: [&str; 4] = [
        "ERROR: [youtube] jNQXAC9IVRw: Sign in to confirm you\u{2019}re not a bot. Use --cookies-from-browser or --cookies for the authentication. See  https://github.com/yt-dlp/yt-dlp/wiki/FAQ#how-do-i-pass-cookies-to-yt-dlp  for how to manually pass cookies. Also see  https://github.com/yt-dlp/yt-dlp/wiki/Extractors#exporting-youtube-cookies  for tips on effectively exporting YouTube cookies",
        "ERROR: [youtube] jNQXAC9IVRw: Sign in to confirm you're not a bot. This helps protect our community. Learn more",
        "ERROR: [youtube] jNQXAC9IVRw: Unable to download API page: HTTP Error 429: Too Many Requests (caused by <HTTPError 429: Too Many Requests>)",
        "ERROR: unable to download video data: HTTP Error 429: Too Many Requests",
    ];

    /// What YouTube says to yt-dlp of one video alone, or yt-dlp of itself: never this
    /// computer refused.
    const NOT_REFUSED: [&str; 9] = [
        "ERROR: [youtube] aaaaaaaaaaa: Video unavailable. This video has been removed by the uploader",
        "ERROR: [youtube] aaaaaaaaaaa: Video unavailable. This video is no longer available because the YouTube account associated with this video has been terminated.",
        "ERROR: [youtube] aaaaaaaaaaa: Private video. Sign in if you've been granted access to this video",
        "ERROR: [youtube] aaaaaaaaaaa: Sign in to confirm your age. This video may be inappropriate for some users. Use --cookies-from-browser or --cookies for the authentication.",
        "ERROR: [youtube] aaaaaaaaaaa: The uploader has not made this video available in your country",
        "ERROR: [youtube] aaaaaaaaaaa: Requested format is not available. Use --list-formats for a list of available formats",
        "ERROR: unable to download video data: HTTP Error 403: Forbidden",
        "ERROR: [youtube] aaaaaaaaaaa: Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed> (caused by TransportError('<urlopen error [Errno 11001] getaddrinfo failed>'))",
        "ERROR: [youtube] aaaaaaaaaaa: This live event will begin in 3 hours.",
    ];

    #[test]
    fn only_what_is_the_computers_closes_the_gate() {
        use crate::limits::Why;
        for (n, error) in COMPUTER_REFUSED.iter().enumerate() {
            // (A bot check is the computer's from the second video in ten minutes.)
            let mut gated = vec![("another".to_owned(), 0)];
            assert!(note_refusal(&mut gated, &format!("v{n}"), error, 10).is_some(), "{error}");
        }
        assert_eq!(note_refusal(&mut Vec::new(), "x", COMPUTER_REFUSED[2], 0), Some(Why::TooMany));
        for error in NOT_REFUSED {
            // Not even from a second video, nor a tenth.
            let mut gated = Vec::new();
            for n in 0..10 {
                assert_eq!(note_refusal(&mut gated, &format!("v{n}"), error, 10 + n), None, "{error}");
            }
        }
        // A format of one of its clients that yt-dlp worked its way round is only a
        // warning, and the song came: nothing is said of it at all (see `fill`, which
        // takes only an error, and only when nothing came).
        let warned = "WARNING: [youtube] aaaaaaaaaaa: tv client https formats require a GVS PO Token which was not provided. They will be skipped as they may yield HTTP Error 403.";
        assert!(refusal_of(warned).is_none());
    }

    #[test]
    fn the_probe_asks_yt_dlp_and_tells_back_from_still_refused() {
        use crate::limits::Probe;
        // The audio found: it answers (whatever yt-dlp warned of on its way).
        let warned = "WARNING: [youtube] jNQXAC9IVRw: web client https formats require a GVS PO Token which was not provided.\n";
        assert_eq!(probed(true, "jNQXAC9IVRw 251\n", warned), Probe::Back);
        assert_eq!(probed(true, "jNQXAC9IVRw 140\r\n", ""), Probe::Back);
        // Refused in the ways that are the computer's.
        for error in COMPUTER_REFUSED {
            assert_eq!(probed(false, "", &format!("{warned}{error}\n")), Probe::Refused(None), "{error}");
        }
        // Anything else is no answer: it lengthens nothing, and is asked again soon.
        for error in NOT_REFUSED {
            assert_eq!(probed(false, "", error), Probe::NoAnswer, "{error}");
        }
        assert_eq!(probed(false, "", ""), Probe::NoAnswer);
        // yt-dlp said nothing of the video's audio: no answer, not back.
        assert_eq!(probed(true, "", ""), Probe::NoAnswer);
        assert_eq!(probed(true, "jNQXAC9IVRw NA\n", ""), Probe::NoAnswer);
    }

    /// The checks of what a video is have an allowance of their own over the last 60
    /// minutes, the songs played keep the last of it, and once YouTube Music's player
    /// refuses one none are asked for an hour.
    #[test]
    fn the_checks_are_kept_to_their_allowance() {
        let start = 1_000 * 3600 + 3540; // 0:59, a minute before the clock's hour.
        let mut checks = crate::limits::Hour::default();
        assert_eq!(checks_left_at(&checks, start), CHECKS_AN_HOUR);
        // What is suggested takes all but the songs' share, and no more.
        let mut taken = 0;
        while take_check(&mut checks, start, CHECKS_KEPT_FOR_SONGS) {
            taken += 1;
        }
        assert_eq!(taken, CHECKS_AN_HOUR - CHECKS_KEPT_FOR_SONGS);
        // The songs played still have theirs, to the last.
        for _ in 0..CHECKS_KEPT_FOR_SONGS {
            assert!(take_check(&mut checks, start + 30, 0));
        }
        assert!(!take_check(&mut checks, start + 30, 0));
        // The clock's hour turning gives none back: the last 60 minutes count.
        assert_eq!(checks_left_at(&checks, start + 60), 0);
        // Refused: none until its hour is out, even once the others have gone by.
        checks.hold_until(start + 3600 + 600);
        checks.times.clear();
        assert_eq!(checks_left_at(&checks, start + 3600 + 599), 0);
        assert_eq!(checks_left_at(&checks, start + 3600 + 600), CHECKS_AN_HOUR);
        assert!(CHECKS_AN_HOUR * 2 < 300, "the checks alone must stay far under what YouTube lets a guest have");
    }
}

#[cfg(test)]
mod playlists_fallback_tests {
    use super::*;

    /// The playlists yt-dlp lists when the search itself found none are checked for
    /// being music as the search's own are: a list whose cover is a video that is not
    /// music is left out of "Playlists from this crate", by either way.
    #[test]
    fn playlists_listed_by_yt_dlp_are_checked_for_music_too() {
        crate::dig::counts::with_fixtures(|| {
            // (The fixtures' player: a video whose id ends in d, e or f is not music.)
            let list = |n: usize, video: &str| Card { id: format!("https://www.youtube.com/playlist?list=PLfallback{n}"), name: format!("List {n}"), art: Some(format!("https://i.ytimg.com/vi/{video}/hqdefault.jpg")), ..Default::default() };
            let lists = || vec![list(0, "fallbackaa0"), list(1, "fallbackaad"), list(2, "fallbackaa1"), list(3, "fallbackaaf")];
            let names = |cards: Vec<Card>| cards.into_iter().map(|c| c.name).collect::<Vec<_>>();
            let (_, direct) = crate::dig::counts::counted(crate::dig::counts::new_run(), "crates", || playlists_from(lists(), || panic!("found: yt-dlp is not asked")));
            assert_eq!(names(direct), ["List 0", "List 2"]);
            let (_, fallen_back) = crate::dig::counts::counted(crate::dig::counts::new_run(), "crates", || playlists_from(Vec::new(), lists));
            assert_eq!(names(fallen_back), ["List 0", "List 2"]);
            // (Neither found any: nothing, and nothing checked.)
            assert!(playlists_from(Vec::new(), Vec::new).is_empty());
        });
    }
}

#[cfg(test)]
mod channel_tests {
    use super::*;

    /// Only a real link counts as one: text that would read to yt-dlp as one of its
    /// options (`--exec=…`) never does, whatever host it names.
    #[test]
    fn a_link_starts_with_its_scheme() {
        for yes in ["https://www.youtube.com/watch?v=dQw4w9WgXcQ", "https://youtu.be/dQw4w9WgXcQ", "http://soundcloud.com/a/b", "https://music.youtube.com/playlist?list=PL_aBc", "https://on.soundcloud.com/abc", "https://WWW.YouTube.com/watch?v=x", "https://m.youtube.com/watch?v=x"] {
            assert!(is_link(yes), "{yes}");
        }
        for no in ["--exec=calc youtube.com/", "-o C:/x youtu.be/", "--batch-file=x soundcloud.com/", "youtube.com/watch?v=x", " https://youtu.be/x", "https://evil.com/?youtube.com/", "https://evil.com/youtu.be/x", "https://notyoutube.com/watch", "https://youtube.com.evil.com/x", "https://youtube.com@evil.com/x", "https://evil.com:x@youtube.com/x", "ftp://youtube.com/x"] {
            assert!(!is_link(no), "{no}");
        }
    }

    /// A song on this PC plays at once, however fast noobify has been asking YouTube.
    #[test]
    fn a_local_file_never_waits_on_youtubes_pace() {
        assert!(!asks_youtube(&Source::File("C:/Music/song.flac".into())));
        assert!(!asks_youtube(&Source::File("D:/rips/track 01.mp3".into())));
        assert!(asks_youtube(&Source::Video("dQw4w9WgXcQ".into(), None)));
        // A SoundCloud upload is fetched from SoundCloud, so YouTube's pace isn't its own.
        assert!(!asks_youtube(&Source::Video("soundcloud:12345".into(), None)));
    }

    /// A channel's Videos tab as yt-dlp lists it (`-J --flat-playlist --playlist-end 30`),
    /// cut to four uploads, with a premiere added that isn't out yet.
    const LISTING: &str = include_str!("fixtures/youtube-channel.json");
    const LINK: &str = "https://www.youtube.com/channel/UCq4EQ23BlIg0vRf4hG9YqZw";

    #[test]
    fn a_channel_listing_is_read() {
        let v: Value = serde_json::from_str(LISTING).unwrap();
        let c = channel_listing(&v, LINK);
        assert_eq!(c.name, "zerofourtwozero");
        assert_eq!(c.followers, Some(40000));
        // Its square picture at its largest, and its banner at the smallest size that is
        // still sharp across a page.
        assert!(c.art.as_deref().is_some_and(|a| a.contains("=s900-")), "{:?}", c.art);
        assert!(c.banner.as_deref().is_some_and(|b| b.contains("=w1060-")), "{:?}", c.banner);
        // The premiere, with no length yet, is left out; the uploads are in order.
        let ids: Vec<&str> = c.tracks.iter().map(|t| t.uri.as_str()).collect();
        assert_eq!(ids, ["youtube:uHF5iVDiCNk", "youtube:nTjcMcKurNE", "youtube:73JgMomJ1Ps", "youtube:Gp9s45GgIB0"]);
        let first = &c.tracks[0];
        assert_eq!((first.name.as_str(), first.duration_ms), ("music saves us", 1_032_000));
        // The listing doesn't name the channel for each upload: each one knows it anyway,
        // so its artist link leads back here.
        assert!(c.tracks.iter().all(|t| t.artists == "zerofourtwozero" && t.channel == LINK));
        assert_eq!(channel_of(first).as_deref(), Some(LINK));
        // Opened by its handle, it is the same channel, known by its id.
        let by_handle = channel_listing(&v, "https://www.youtube.com/@zerofourtwozero");
        assert_eq!(by_handle.link, LINK);
        assert!(by_handle.tracks.iter().all(|t| t.channel == LINK));
        // A listing that doesn't say its id (only a handle) is known by the link it
        // was asked for.
        let mut bare = v.clone();
        bare.as_object_mut().unwrap().remove("channel_id");
        bare.as_object_mut().unwrap().remove("channel_url");
        assert_eq!(channel_listing(&bare, "https://www.youtube.com/@zerofourtwozero").link, "https://www.youtube.com/@zerofourtwozero");
    }

    #[test]
    fn an_uploads_channel_is_kept_from_its_listing() {
        // yt-dlp's search and playlist entries name the channel by its id.
        let entry = serde_json::json!({ "id": "_ZUwO-8DNFA", "title": "ukg into dreaming♡", "channel": "zerofourtwozero", "channel_id": "UCq4EQ23BlIg0vRf4hG9YqZw", "duration": 1722.0 });
        assert_eq!(track(&entry).unwrap().channel, LINK);
        // YouTube's own search names it in the uploader's link.
        let row = serde_json::json!({ "videoId": "_ZUwO-8DNFA", "title": { "runs": [{ "text": "ukg into dreaming♡" }] }, "ownerText": { "runs": [{ "text": "zerofourtwozero", "navigationEndpoint": { "browseEndpoint": { "browseId": "UCq4EQ23BlIg0vRf4hG9YqZw" } } }] } });
        assert_eq!(listed(&row, "ownerText").unwrap().channel, LINK);
        // A SoundCloud track names its uploader's profile.
        let sc = serde_json::json!({ "id": "123456", "title": "A set", "uploader": "someone", "uploader_url": "https://soundcloud.com/someone", "extractor_key": "Soundcloud", "duration": 3600.0 });
        assert_eq!(track(&sc).unwrap().channel, "https://soundcloud.com/someone");
    }

    #[test]
    fn a_channel_page_or_an_artist_page() {
        let upload = Track { uri: "youtube:_ZUwO-8DNFA".into(), name: "ukg into dreaming♡".into(), artists: "zerofourtwozero".into(), channel: LINK.into(), ..Default::default() };
        // An upload whose artist is whoever put it up: their channel.
        assert_eq!(channel_of(&upload).as_deref(), Some(LINK));
        // One listed before channels were kept: found by the upload itself.
        let older = Track { channel: String::new(), ..upload.clone() };
        assert_eq!(channel_of(&older).as_deref(), Some("youtube:_ZUwO-8DNFA"));
        // An upload whose record is known: its artists are the record's, not the channel.
        let known = Track { artists: "Some Artist".into(), uploader: "zerofourtwozero".into(), ..upload.clone() };
        assert_eq!(channel_of(&known), None);
        let credited = Track { artist_id: "deezer:248".into(), ..upload.clone() };
        assert_eq!(channel_of(&credited), None);
        // A record, or a Spotify song: never a channel.
        assert_eq!(channel_of(&Track { uri: "deezer:487484152".into(), artists: "Odyssey".into(), ..Default::default() }), None);
        assert_eq!(channel_of(&Track { uri: "spotify:track:x".into(), artists: "Odyssey".into(), artist_id: "abc".into(), ..Default::default() }), None);
        // SoundCloud's uploads too.
        let sc = Track { uri: "soundcloud:123".into(), artists: "someone".into(), channel: "https://soundcloud.com/someone".into(), ..Default::default() };
        assert_eq!(channel_of(&sc).as_deref(), Some("https://soundcloud.com/someone"));
    }

    #[test]
    fn a_channel_that_is_gone_is_told_apart() {
        assert_eq!(channel_failure("ERROR: [youtube:tab] UCq4EQ23BlIg0vRf4hG9YqZw: This channel does not exist."), CHANNEL_GONE);
        assert_eq!(channel_failure("ERROR: [youtube:tab] UCx: This account has been terminated for a violation of YouTube's Terms of Service."), CHANNEL_GONE);
        assert_eq!(channel_failure("SoundCloud answered 404"), CHANNEL_GONE);
        // Anything else is said as it was: being offline, or YouTube limiting noobify, passes.
        let offline = "ERROR: [youtube:tab] UCx: Unable to download API page: <urlopen error [Errno 11001] getaddrinfo failed>";
        assert_eq!(channel_failure(offline), offline);
        let limited = crate::limits::words("YouTube", 30);
        assert_eq!(channel_failure(&limited), limited);
        assert!(crate::limits::is_limit_words(&limited, "YouTube") && !crate::limits::is_limit_words(offline, "YouTube"));
    }

    #[test]
    fn a_soundcloud_profile_is_read() {
        let user = serde_json::json!({ "id": 42, "username": "someone", "avatar_url": "https://i1.sndcdn.com/avatars-abc-large.jpg", "followers_count": 1234, "visuals": { "visuals": [{ "visual_url": "https://i1.sndcdn.com/visuals-abc-t2480x520.jpg" }] } });
        let tracks = vec![Track { uri: "soundcloud:1".into(), name: "A set".into(), artists: "someone".into(), ..Default::default() }];
        let c = sound_profile_listing(&user, tracks, "https://soundcloud.com/someone");
        assert_eq!((c.name.as_str(), c.followers), ("someone", Some(1234)));
        assert_eq!(c.art.as_deref(), Some("https://i1.sndcdn.com/avatars-abc-t500x500.jpg"));
        assert!(c.banner.is_some());
        assert_eq!(c.tracks[0].channel, "https://soundcloud.com/someone");
    }
}

#[cfg(test)]
mod more_like_tests {
    use super::*;

    /// "More like" starts from the newest YouTube video liked (the list is newest
    /// first), passing over SoundCloud songs, records and songs on this PC, which no mix
    /// can start from.
    #[test]
    fn more_like_starts_from_the_newest_liked_youtube_video() {
        let t = |uri: &str| Track { uri: uri.into(), ..Default::default() };
        let saved = [t("deezer:1"), t("local:C:/a.mp3"), t("discogs:2"), t("soundcloud:9"), t("youtube:newer000001"), t("youtube:older000001")];
        assert_eq!(more_like(&saved).map(|t| t.uri.as_str()), Some("youtube:newer000001"));
        assert!(more_like(&[t("deezer:1"), t("soundcloud:9")]).is_none());
    }

    /// Normal levels to -14 LUFS and never turns a peak past -1 dBFS (so no limiter
    /// ever touches it); Loud keeps -11 LUFS with up to 4 dB for its limiter; Off and
    /// silence are left alone.
    #[test]
    fn normalization_levels_each_way_and_normal_never_passes_minus_one() {
        use crate::config::Level;
        let near = |a: Option<f32>, b: f32| assert!(a.is_some_and(|a| (a - b).abs() < 1e-4), "{a:?} vs {b}");
        // A loud master (-8 LUFS, peak +0.5): turned down to the target.
        near(level_gain(-8.0, 0.5, Level::Normal), -6.0);
        near(level_gain(-8.0, 0.5, Level::Loud), -3.0);
        // A quiet, open recording (-20 LUFS, peak -3): Normal stops at -1 dBFS (+2 dB),
        // Loud lets its limiter take up to 4 dB (+6 dB).
        near(level_gain(-20.0, -3.0, Level::Normal), 2.0);
        near(level_gain(-20.0, -3.0, Level::Loud), 6.0);
        // With room under its peak, Normal reaches -14 exactly.
        near(level_gain(-18.0, -10.0, Level::Normal), 4.0);
        // Whatever comes in, Normal's peak ends at -1 dBFS or under.
        for lufs in [-40.0f32, -30.0, -23.0, -18.0, -14.0, -11.0, -6.0, -2.0] {
            for peak in [-20.0f32, -9.0, -3.0, -1.0, 0.0, 1.5] {
                let db = level_gain(lufs, peak, Level::Normal).unwrap();
                assert!(peak + db <= -1.0 + 1e-4, "{lufs} {peak}: {db}");
                assert!(db <= (-14.0 - lufs).max(-15.0) + 1e-4);
                let loud = level_gain(lufs, peak, Level::Loud).unwrap();
                assert!(peak + loud <= 3.0 + 1e-4 && loud <= (-11.0 - lufs).clamp(-15.0, 12.0) + 1e-4);
            }
        }
        // Off, and silence, are left as they are.
        assert_eq!(level_gain(-8.0, 0.5, Level::Off), None);
        assert_eq!(level_gain(-20.0, -3.0, Level::Off), None);
        assert_eq!(level_gain(-70.0, -40.0, Level::Normal), None);
        assert_eq!(level_gain(-70.0, -40.0, Level::Loud), None);
    }
}

#[cfg(test)]
mod coldstart_tests {
    use super::*;

    /// A Spotify song as a page lists it, banked whole already (so that, asked for, it
    /// is found here and nothing is fetched or searched: no test reaches YouTube).
    fn banked_spotify_song(id: &str) -> (Track, String) {
        let track = Track { uri: format!("spotify:track:{id}"), name: format!("Coldstart {id}"), artists: "Someone".into(), duration_ms: 200_000, ..Default::default() };
        let source = source_for(&track, true).expect("a song with a name is matched");
        let key = key_of(&source);
        let _ = std::fs::create_dir_all(bank());
        let base = bank().join(&key);
        std::fs::write(base.with_extension("audio"), b"audio").unwrap();
        std::fs::write(base.with_extension("ok"), b"").unwrap();
        if let Source::Match(query, ..) = &source {
            std::fs::write(base.with_extension("q"), format!("{MATCHER} {query}")).unwrap();
        }
        (track, key)
    }

    fn ensured(key: &str) -> usize {
        ENSURED.lock().unwrap().iter().filter(|k| *k == key).count()
    }

    /// A Spotify song takes its audio from the bank or YouTube, so it is got ready like
    /// any other (see `playfirst`), whoever is signed in; saving one as a file fetches it.
    #[test]
    fn spotify_songs_are_fetched_ahead() {
        // (Saving is turned away while YouTube refuses: the gates are this test's.)
        let _gates = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        let (track, key) = banked_spotify_song("0c0ld5tart0premium0ahead");
        assert!(source_for(&track, true).as_ref().is_some_and(from_youtube), "a Spotify song never got ready");
        fetch_for_saving(&track);
        assert_eq!(ensured(&key), 1, "a Spotify song not fetched to be saved");
    }

    /// The song being played joining a download begun for the bank (a hover, a page
    /// warmed) promotes it: it is the song's now, with the listener's turn and the
    /// song's time budget, and never waits behind background work.
    #[test]
    fn the_song_played_promotes_a_download_begun_for_the_bank() {
        let key = "yt_coldstartpromote0001".to_owned();
        let background = Arc::new(Cache { path: std::env::temp_dir().join("noobify-test-coldstart-promote.audio"), ..Default::default() });
        ACTIVE.lock().unwrap().push((key.clone(), background.clone()));
        assert!(!background.playing.load(Ordering::Relaxed) && time_left(&background).is_none());
        let joined = ensure_for(Source::Video("coldstartpromote0001".into(), None), true, true);
        assert!(Arc::ptr_eq(&joined, &background), "a second download of the same song");
        assert!(background.playing.load(Ordering::Relaxed), "not promoted");
        assert!(background.listener.load(Ordering::Relaxed), "no listener's turn");
        let left = time_left(&background).expect("a time budget");
        assert!(left <= PLAYING_BUDGET && left > PLAYING_BUDGET - Duration::from_secs(5));
        ACTIVE.lock().unwrap().retain(|(k, _)| *k != key);
    }

    /// A download let go of that hasn't cleared out (stuck in a step that can't be cut
    /// short) is waited out for a moment only: coming back to the song never spins on
    /// it unboundedly (the old `running` looped until it cleared, however long).
    #[test]
    fn coming_back_to_a_song_never_waits_long_for_its_old_download_to_clear() {
        let key = "coldstartstuck0001".to_owned();
        let stuck = Arc::new(Cache { cancel: AtomicBool::new(true), ..Default::default() });
        ACTIVE.lock().unwrap().push((key.clone(), stuck.clone()));
        let began = std::time::Instant::now();
        assert!(running_within(&key, Duration::from_millis(300)).is_none());
        assert!(began.elapsed() < Duration::from_secs(3), "waited {:?}", began.elapsed());
        assert!(!ACTIVE.lock().unwrap().iter().any(|(_, c)| Arc::ptr_eq(c, &stuck)), "still listed: a fresh one would wait on it");
        assert_eq!(CLEARING_MOST, Duration::from_secs(3));
    }

    /// The song being played is tried only while there is time left before the player
    /// gives up on it, so a song that can't be had says why itself, inside the limit;
    /// a download for the bank alone has no such budget.
    #[test]
    fn tries_for_the_song_played_fit_inside_the_players_limit() {
        assert!(PLAYING_BUDGET + SHORTEST_TRY <= Duration::from_secs(60), "the budget must fit inside player::LIMIT");
        let bank_only = Cache::default();
        assert!(time_for_a_try(&bank_only) && time_left(&bank_only).is_none());
        let late = Cache::default();
        promote(&late, false);
        *late.deadline.lock().unwrap() = Some(std::time::Instant::now() + Duration::from_secs(2));
        assert!(!time_for_a_try(&late), "a try begun with 2 s left would be cut off by the player");
        let fresh = Cache::default();
        promote(&fresh, false);
        assert!(time_for_a_try(&fresh));
        let left = time_left(&fresh).unwrap();
        assert!(left <= PLAYING_BUDGET && left > PLAYING_BUDGET - Duration::from_secs(5));
    }
}

/// A song's match as `searched` makes it, with YouTube's search and YouTube Music's
/// "Songs" answering what a test says: for the tests here and `ytm_songs`'s.
#[cfg(test)]
pub(crate) mod tests_web {
    use serde_json::{Value, json};
    use std::sync::Mutex;

    /// A row of YouTube's own search.
    pub(crate) fn video(id: &str, title: &str, by: &str, length: &str, views: &str) -> Value {
        json!({ "videoRenderer": { "videoId": id, "title": { "runs": [{ "text": title }] }, "ownerText": { "runs": [{ "text": by }] }, "lengthText": { "simpleText": length }, "viewCountText": { "simpleText": views } } })
    }

    thread_local! {
        /// Whether music videos are on for what this thread matches (`None`: as Settings
        /// has it), apart from every other test's.
        pub(crate) static VIDEOS: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    }

    /// Runs `f` with music videos `on` for this thread's matches.
    pub(crate) fn with_videos<R>(on: bool, f: impl FnOnce() -> R) -> R {
        let was = VIDEOS.replace(Some(on));
        let out = f();
        VIDEOS.set(was);
        out
    }

    static WEB: Mutex<Vec<Value>> = Mutex::new(Vec::new());
    static SONGS: Mutex<Option<Vec<Value>>> = Mutex::new(None);
    /// Every address `matched` asked, the last time.
    pub(crate) static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn answers(url: &str, _: Option<&Value>) -> Option<Value> {
        ASKED.lock().unwrap().push(url.to_owned());
        if url.starts_with("https://www.youtube.com/youtubei/v1/search") {
            return Some(json!({ "contents": WEB.lock().unwrap().clone() }));
        }
        if url.starts_with("https://music.youtube.com/youtubei/v1/search") {
            return SONGS.lock().unwrap().clone().map(|rows| json!({ "contents": rows }));
        }
        None
    }

    /// What `searched` matches "artist - title" of `secs` seconds to, with YouTube's
    /// search answering `web` and YouTube Music's "Songs" `songs` (`None`: no answer),
    /// the song marked as `mark` says; kept for the month. SoundCloud is held, so nothing
    /// else comes in; what this run keeps is its own, and thrown away.
    pub(crate) fn matched(query: &str, secs: u32, web: Vec<Value>, songs: Option<Vec<Value>>, mark: super::Mark) -> Vec<String> {
        let (ids, kept) = matched_kept(query, secs, web, songs, mark);
        assert!(kept, "{query} ({mark:?}): not kept");
        ids
    }

    /// `matched`, and whether the match was kept for the month.
    pub(crate) fn matched_kept(query: &str, secs: u32, web: Vec<Value>, songs: Option<Vec<Value>>, mark: super::Mark) -> (Vec<String>, bool) {
        let (ids, kept, _) = matched_asking(query, secs, web, songs, mark);
        (ids, kept)
    }

    /// `matched_kept`, and what it asked for (`ASKED`), read before the next test here
    /// can begin: read after, another's start may have emptied it already.
    pub(crate) fn matched_asking(query: &str, secs: u32, web: Vec<Value>, songs: Option<Vec<Value>>, mark: super::Mark) -> (Vec<String>, bool, Vec<String>) {
        answering(web, songs, || {
            let ids = super::searched(query, secs, mark);
            let search = super::kept_file(&format!("search EgIQAQ%3D%3D {}", query.to_lowercase()));
            assert!(search.exists(), "the search wasn't kept");
            let _ = std::fs::remove_file(search);
            let kept = std::fs::remove_file(super::kept_file(&super::match_name(query, secs, mark))).is_ok();
            (ids, kept, ASKED.lock().unwrap().clone())
        })
    }

    /// Runs `f` with YouTube's search answering `web` and YouTube Music's "Songs" `songs`
    /// (`None`: no answer), SoundCloud held, and what it keeps kept apart as this run's
    /// own (for `f` to throw away).
    pub(crate) fn answering<R>(web: Vec<Value>, songs: Option<Vec<Value>>, f: impl FnOnce() -> R) -> R {
        let _lock = crate::limits::tests::lock();
        crate::limits::tests::open(&crate::limits::YOUTUBE_MEDIA);
        crate::limits::tests::hold(&crate::limits::SOUNDCLOUD);
        *WEB.lock().unwrap() = web;
        *SONGS.lock().unwrap() = songs;
        ASKED.lock().unwrap().clear();
        super::ANSWERED.lock().unwrap().clear();
        *super::ANSWERS.lock().unwrap() = Some(answers);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let tag = crate::limits::Tag { run: 0x0e00_0000_0000 | (nanos & 0xffff_ffff), ..Default::default() };
        let out = crate::limits::with_tag(tag, f);
        *super::ANSWERS.lock().unwrap() = None;
        crate::limits::tests::open(&crate::limits::SOUNDCLOUD);
        out
    }
}
