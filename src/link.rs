//! `noobify://play?u=<song>&t=<title>&a=<artists>`: a song to play, from the "Play on
//! noobify" page a friend's Discord status links to (relay/, `/play`). Windows hands
//! the link to noobify as `--open <link>`: a noobify already open plays it (the new one
//! passes it on and closes, `remote::show_running`), or else this one does as it starts.
//! Linux does the same, by the desktop entry `register` writes (or the one that came
//! with noobify). macOS starts no second noobify: it hands the link to the app as an
//! event, whether it was open or is opened for it (`hear`), the app saying in its
//! Info.plist that such links are its own (scripts/package-macos.sh).

use crate::api::Track;

/// `link` with its start as noobify writes it: what a link is for ("noobify://play",
/// before any "/", "?" or "#") reads the same in capitals or small letters, as it does
/// in any address, and whatever hands a link over may have written it either way
/// ("NOOBIFY://PLAY?u=…"). What follows is left as it is: a song's id minds its case.
fn own(link: &str) -> std::borrow::Cow<'_, str> {
    const START: &str = "noobify://";
    if !link.get(..START.len()).is_some_and(|s| s.eq_ignore_ascii_case(START)) {
        return link.into();
    }
    let end = link[START.len()..].find(['/', '?', '#']).map_or(link.len(), |at| START.len() + at);
    if link[..end].bytes().any(|b| b.is_ascii_uppercase()) { format!("{}{}", link[..end].to_ascii_lowercase(), &link[end..]).into() } else { link.into() }
}

/// The song in a `noobify://play` link, if it is one.
pub fn song(link: &str) -> Option<Track> {
    let link = &*own(link);
    let query = link.strip_prefix("noobify://play")?.trim_start_matches('/').strip_prefix('?')?;
    let mut t = Track::default();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value);
        match key {
            "u" => t.uri = value,
            "t" => t.name = value,
            "a" => t.artists = value,
            _ => {}
        }
    }
    (linkable(&t.uri) && !t.name.is_empty()).then_some(t)
}

/// Whether a link may carry this song for any noobify to play: one it can find (a
/// YouTube upload, a SoundCloud track, or a record on Spotify or Deezer, looked up on
/// YouTube without a Spotify account), named in letters, digits, `:`, `-` and `_` alone.
pub fn linkable(uri: &str) -> bool {
    playable(uri)
}

/// The shared list a link is to, by its id: `noobify://list?id=<id>`, from the list's
/// page, or the page's own link as pasted into Search, `<relay>/l/<id>` (with or
/// without its `https://`, the relay this noobify talks to or noobify's own site).
pub fn list_id(link: &str) -> Option<String> {
    let link = &*own(link.trim());
    let id = if let Some(query) = link.strip_prefix("noobify://list").map(|r| r.trim_start_matches('/')).and_then(|r| r.strip_prefix('?')) {
        query.split('&').find_map(|p| p.strip_prefix("id="))?
    } else {
        let bare = link.strip_prefix("https://").unwrap_or(link);
        let site = crate::along::site();
        let hosts = [site.strip_prefix("https://").or_else(|| site.strip_prefix("http://")).unwrap_or(&site), "noobify.xyz", "www.noobify.xyz"];
        let from_site = |h: &str| bare.strip_prefix(h).and_then(|r| r.strip_prefix("/l/"));
        let with_scheme = link.starts_with("https://") || link.starts_with("http://") || !link.contains("://");
        // (`http://` only for a relay of this PC's own, as tests and `wrangler dev` run.)
        let rest = if link.starts_with("http://") { link.strip_prefix(site.as_str()).and_then(|r| r.strip_prefix("/l/")) } else { hosts.iter().find_map(|h| from_site(h)) };
        rest.filter(|_| with_scheme)?.split(['?', '#']).next()?.trim_end_matches('/')
    };
    crate::share::list_id_ok(id).then(|| id.to_owned())
}

/// The shared list a link asked to open, for the window to open as it next draws (see
/// `open`).
static OPENED_LIST: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The shared list a link asked to open since last asked, if any.
pub fn take_opened_list() -> Option<String> {
    OPENED_LIST.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The playlist file `said` names, when it is one's whole path and not a link: what
/// Windows passes as `--open` for a double-click on one (see `bundle`). None for one that
/// isn't on this PC (see `elsewhere`).
pub fn bundle(said: &str) -> Option<std::path::PathBuf> {
    (names_bundle(said) && !elsewhere(said) && std::path::Path::new(said).is_absolute()).then(|| said.into())
}

fn names_bundle(said: &str) -> bool {
    if said.contains("://") {
        return false;
    }
    // Split on both `/` and `\` on every OS so mixed slashes and Windows UNC/device
    // prefixes (`/\\server/x.NOOBIFY`, `\\server\x.noobify`, `\\.\NUL.noobify`) still
    // yield their last segment by string inspection alone, never touching the network.
    let last = said.rsplit(['/', '\\']).next().unwrap_or("");
    let Some((stem, ext)) = last.rsplit_once('.') else { return false };
    !stem.is_empty() && ext.eq_ignore_ascii_case(crate::bundle::EXT)
}

/// Whether `said` is a place on another computer, or a device: told by its letters
/// alone, for only asking after such a file already sends this account's name and a
/// proof of its password to whoever runs that computer. Any program here, and any page
/// that gets Windows to open a link, can name one.
pub(crate) fn elsewhere(said: &str) -> bool {
    let slash = |b: Option<&u8>| matches!(b, Some(b'/' | b'\\'));
    let b = said.as_bytes();
    // (`\\server\share`, and Windows' own `\\?\UNC\...` and `\\.\device`.)
    slash(b.first()) && slash(b.get(1)) || mapped(said)
}

/// Files dropped or picked, told apart: (playlist files to open; ones that are on another
/// computer, which are not looked into; all else). What is elsewhere is told first, by
/// its path alone, and no file there is read to see whether it is a playlist's.
pub(crate) fn bundles_among(paths: Vec<std::path::PathBuf>) -> [Vec<std::path::PathBuf>; 3] {
    let mut told = [const { Vec::new() }; 3];
    for path in paths {
        let said = path.to_string_lossy();
        let which = match elsewhere(&said) {
            true if names_bundle(&said) => 1,
            false if crate::bundle::is_one(&path) => 0,
            _ => 2,
        };
        told[which].push(path);
    }
    told
}

/// Whether it is on a drive letter that stands for a folder on another computer.
#[cfg(windows)]
fn mapped(said: &str) -> bool {
    let mut letters = said.encode_utf16();
    let root: Vec<u16> = letters.by_ref().take(2).chain([u16::from(b'\\'), 0]).collect();
    // 4: DRIVE_REMOTE. (Windows knows without asking that computer.)
    said.as_bytes().get(1) == Some(&b':') && unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } == 4
}

#[cfg(not(windows))]
fn mapped(_: &str) -> bool {
    false
}

/// What is said to who opened a playlist file that is on another computer.
pub const COPY_FIRST: &str = "That playlist file is on a network drive. Copy it to your PC first, then open it";

/// The playlist files this noobify was asked to open, until the window takes them; one
/// it won't open is only said to be (`Err`).
static BUNDLES: std::sync::Mutex<Vec<Result<std::path::PathBuf, &'static str>>> = std::sync::Mutex::new(Vec::new());

pub fn take_bundles() -> Vec<Result<std::path::PathBuf, &'static str>> {
    std::mem::take(&mut *BUNDLES.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The link this noobify was opened with (`--open <link>`), if any.
pub fn from_args() -> Option<String> {
    crate::args::all().skip_while(|a| a != "--open").nth(1)
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    crate::along::clean(&String::from_utf8_lossy(&out), 200)
}

/// Whether any noobify can find this song: a YouTube upload, a SoundCloud track, or a
/// record on Spotify or Deezer.
pub fn playable(uri: &str) -> bool {
    matches!(SongId::of(uri), Some(SongId::YouTube(_) | SongId::SoundCloud(_) | SongId::Spotify(_) | SongId::Deezer(_)))
}

/// A song's uri, read whole: whose it is, and its id exactly as that service writes
/// them. What anyone else says a song is (a party, a link, a shared list, a playlist
/// file) is only ever taken as one of these: an id ends up in addresses asked for and
/// in names of files, so nothing in it can climb out of either ("../", "?") or be a
/// name Windows keeps for itself ("CON").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SongId<'a> {
    YouTube(&'a str),
    SoundCloud(&'a str),
    Spotify(&'a str),
    Deezer(&'a str),
    /// A song of a Discogs release ("<release>-<place>"): known here, not to a party.
    Discogs(&'a str),
    /// Someone's own file, as a party names it (see `along::PRIVATE`).
    Private(&'a str),
}

impl<'a> SongId<'a> {
    pub fn of(uri: &'a str) -> Option<SongId<'a>> {
        let number = |id: &str| (1..=20).contains(&id.len()) && !id.starts_with('0') && id.bytes().all(|b| b.is_ascii_digit());
        if let Some(id) = uri.strip_prefix("youtube:") {
            let upload = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
            // (The made up songs of the build the end-to-end tests drive: see `e2e::song`.)
            let made_up = cfg!(feature = "e2e") && id.starts_with("e2e") && id.len() <= 40 && id.bytes().all(|b| b.is_ascii_alphanumeric());
            return (upload || made_up).then_some(SongId::YouTube(id));
        }
        if let Some(id) = uri.strip_prefix("soundcloud:") {
            return number(id).then_some(SongId::SoundCloud(id));
        }
        if let Some(id) = uri.strip_prefix("spotify:track:") {
            return (id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(SongId::Spotify(id));
        }
        if let Some(id) = uri.strip_prefix("deezer:") {
            return number(id).then_some(SongId::Deezer(id));
        }
        if let Some(id) = uri.strip_prefix("discogs:") {
            let place = |n: &str| (1..=4).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
            return id.split_once('-').is_some_and(|(release, n)| number(release) && place(n)).then_some(SongId::Discogs(id));
        }
        let id = uri.strip_prefix(crate::along::PRIVATE)?;
        (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(SongId::Private(id))
    }
}

/// Carries out a `noobify://` link: `along?d=<door>&t=<title>&a=<artists>` asks a
/// friend to let this noobify listen along with them, the song they play saying which
/// party it is (see `along::knock`: the link comes from the "Ask to listen along"
/// button on their page, the listener's own say), and `along?d=<door>&k=<pass>`, from
/// a party's invite page, knocks with the link's pass; `discord?…` is Discord's answer to
/// the profile widget's Connect, or a sign-in begun on Discord's side asking to start
/// it (see `discord_link`); `list?id=<id>` opens a shared list's page (see `share`); a
/// song plays.
pub fn open(link: &str) {
    let refused = names_bundle(link) && elsewhere(link);
    if let Some(asked) = if refused { Some(Err(COPY_FIRST)) } else { bundle(link).map(Ok) } {
        BUNDLES.lock().unwrap_or_else(|e| e.into_inner()).push(asked);
        crate::remote::repaint();
        return;
    }
    let link = &*own(link);
    if link.starts_with("noobify://list") {
        if let Some(id) = list_id(link) {
            *OPENED_LIST.lock().unwrap_or_else(|e| e.into_inner()) = Some(id);
            crate::remote::repaint();
        }
        return;
    }
    if link.starts_with("noobify://discord") {
        crate::discord_link::open(link);
        return;
    }
    if let Some(query) = link.strip_prefix("noobify://along").map(|r| r.trim_start_matches('/')).and_then(|r| r.strip_prefix('?')) {
        let part = |key: &str| query.split('&').find_map(|p| p.strip_prefix(key)).map(decode);
        if let Some(door) = part("d=") {
            let song = match (part("t=").unwrap_or_default(), part("a=").unwrap_or_default()) {
                (t, a) if a.is_empty() || t.is_empty() => t,
                (t, a) => format!("{t} by {a}"),
            };
            // (`k`: the invite link's pass, which lets the knock straight in.)
            crate::along::knock(&door, &song, &part("k=").unwrap_or_default());
        }
        return;
    }
    play(link);
}

/// Plays the song in `link` now, and brings the window forward.
pub fn play(link: &str) {
    let Some(track) = song(link) else { return };
    let Some(player) = crate::remote::player() else { return };
    // Listening along is left: this song is the listener's own choice.
    crate::along::leave();
    player.play_tracks(vec![track], 0);
}

/// Tells Windows that `noobify://` links open this noobify, unless they already open
/// one (the installed copy registers itself; a copy run from a folder only fills in
/// when none has).
#[cfg(windows)]
pub fn register() {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegGetValueW, RegSetKeyValueW, RRF_RT_REG_SZ};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(r"Software\Classes\noobify\shell\open\command");
    let mut size = 0u32;
    let there = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut size) } == 0;
    if there {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let set = |sub: &str, name: Option<&str>, value: &str| {
        let (sub, value) = (wide(sub), wide(value));
        let name = name.map(wide);
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, sub.as_ptr(), name.as_ref().map_or(std::ptr::null(), |n| n.as_ptr()), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
    };
    set(r"Software\Classes\noobify", None, "URL:noobify");
    set(r"Software\Classes\noobify", Some("URL Protocol"), "");
    set(r"Software\Classes\noobify\DefaultIcon", None, &exe.display().to_string());
    set(r"Software\Classes\noobify\shell\open\command", None, &format!("\"{}\" --open \"%1\"", exe.display()));
}

/// (macOS: the app's Info.plist says so, for as long as the app is on the Mac; what
/// is left to do is hear the links, see `hear`.)
#[cfg(target_os = "macos")]
pub fn register() {}

/// Tells the desktop that `noobify://` links open this noobify (Linux), unless they
/// already open one that is still there: a desktop entry of this account's own, which
/// also puts noobify in the desktop's menu when nothing else has.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn register() {
    let Ok(exe) = std::env::current_exe() else { return };
    // (The icon that came beside the program, when there is one.)
    let icon = exe.with_file_name("noobify.png");
    let icon = if icon.is_file() { icon.to_string_lossy().into_owned() } else { "noobify".to_owned() };
    let entry = desktop::Entry { name: "noobify", exe: &exe, args: "--open %u", mime: "x-scheme-handler/noobify", icon: &icon, shown: true };
    desktop::install("noobify.desktop", &entry);
}

/// Desktop entries (Linux): how the desktop is told which program opens a kind of link.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
pub mod desktop {
    use std::path::{Path, PathBuf};

    pub struct Entry<'a> {
        pub name: &'a str,
        pub exe: &'a Path,
        /// What follows the program on its command line (`%u`: the link).
        pub args: &'a str,
        /// The kind of link it opens, as `x-scheme-handler/<scheme>`.
        pub mime: &'a str,
        pub icon: &'a str,
        /// Whether it is in the desktop's menu.
        pub shown: bool,
    }

    /// `text` as one word of an entry's `Exec` line: in quotes, with what a quote, a
    /// backtick, a dollar sign or a backslash would mean taken from them, and `%`
    /// doubled so no part of a path reads as a field code. (An entry's values are read
    /// twice, as a value and then as a command line, and a backslash means something
    /// each time: so each is written twice over.)
    pub fn quoted(text: &str) -> String {
        let mut out = String::from("\"");
        for c in text.chars() {
            match c {
                '"' | '`' | '$' => {
                    out.push_str("\\\\");
                    out.push(c);
                }
                '\\' => out.push_str("\\\\\\\\"),
                '%' => out.push_str("%%"),
                c => out.push(c),
            }
        }
        out.push('"');
        out
    }

    /// The entry's file, as the desktop reads it.
    pub fn text(e: &Entry) -> String {
        let exe = e.exe.to_string_lossy();
        format!(
            "[Desktop Entry]\nType=Application\nName={}\nComment=A music player\nExec={} {}\nTryExec={}\nIcon={}\nTerminal=false\nCategories=AudioVideo;Audio;Player;\nMimeType={};\nStartupWMClass=noobify\nNoDisplay={}\n",
            e.name,
            quoted(&exe),
            e.args,
            exe.replace('\\', "\\\\"),
            e.icon,
            e.mime,
            !e.shown
        )
    }

    /// The program an entry's text starts (its `TryExec`), if it says.
    pub fn program(text: &str) -> Option<PathBuf> {
        text.lines().find_map(|l| l.strip_prefix("TryExec=")).map(|exe| PathBuf::from(exe.replace("\\\\", "\\")))
    }

    /// Where this account's own entries are kept.
    #[cfg(all(unix, not(target_os = "macos")))]
    fn folder() -> Option<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local").join("share")))?;
        Some(data.join("applications"))
    }

    /// Whether the entry at `file` is to be written: there is none, or the program it
    /// starts is gone (noobify was moved, or that copy deleted). One that starts a
    /// noobify still there is left as it is, whichever copy that is.
    pub fn wanted(file: &Path) -> bool {
        match std::fs::read_to_string(file) {
            Ok(text) => !program(&text).is_some_and(|exe| exe.is_file()),
            Err(_) => true,
        }
    }

    /// Writes the entry as `file_name` among this account's own, when `wanted`, and has
    /// the desktop open its kind of link with it. Never in a test, nor in a test run.
    #[cfg(all(unix, not(target_os = "macos")))]
    pub fn install(file_name: &str, e: &Entry) {
        if cfg!(test) || crate::offscreen() {
            return;
        }
        let Some(dir) = folder() else { return };
        // (One that came with a package, for everyone, already says so.)
        if ["/usr/share/applications", "/usr/local/share/applications"].iter().any(|d| Path::new(d).join(file_name).is_file()) {
            return;
        }
        let file = dir.join(file_name);
        if !wanted(&file) {
            return;
        }
        if std::fs::create_dir_all(&dir).and_then(|()| crate::config::save(&file, text(e))).is_err() {
            crate::trace(&format!("link: {} could not be written", file.display()));
            return;
        }
        crate::procs::xdg_mime(file_name, e.mime);
    }
}

/// Links macOS handed over before there was a player to play them (the link noobify
/// was opened for arrives as it starts): taken up once there is (`take_early`).
#[cfg(target_os = "macos")]
static EARLY: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(Some(Vec::new()));

/// The links that arrived before noobify could carry them out; from here on they are
/// carried out as they arrive.
#[cfg(target_os = "macos")]
pub fn take_early() -> Vec<String> {
    EARLY.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default()
}

/// A link the system handed to the running noobify (macOS): Discord's (`discord-…`, a
/// friend's Join: see `discord::wake`) or one of noobify's own, carried out, with the
/// window brought forward as when a second noobify asks (`remote`).
#[cfg(target_os = "macos")]
fn handed(link: String) {
    let link = own(&link).into_owned();
    if !link.starts_with("noobify://") && !link.starts_with("discord-") {
        return;
    }
    if let Some(early) = EARLY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        early.push(link);
        return;
    }
    arrived(&link);
}

/// Carries out a link that came from outside noobify once it is running.
#[cfg(target_os = "macos")]
pub fn arrived(link: &str) {
    if link.starts_with("discord-") {
        crate::discord::wake();
    } else {
        open(link);
    }
    crate::remote::come_forward();
}

/// Has macOS hand this noobify the links it is opened with (macOS): asked for before
/// the window opens, as the link noobify is started for arrives while it starts.
#[cfg(target_os = "macos")]
pub fn hear() {
    use std::ffi::c_void;
    type Handler = extern "C" fn(*const c_void, *mut c_void, *mut c_void) -> i16;
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn AEInstallEventHandler(class: u32, id: u32, handler: Handler, refcon: *mut c_void, system: u8) -> i16;
        fn AEGetParamPtr(event: *const c_void, keyword: u32, wanted: u32, actual: *mut u32, data: *mut c_void, most: isize, size: *mut isize) -> i16;
    }
    const GURL: u32 = u32::from_be_bytes(*b"GURL");
    const DIRECT: u32 = u32::from_be_bytes(*b"----");
    const UTF8: u32 = u32::from_be_bytes(*b"utf8");
    extern "C" fn heard(event: *const c_void, _reply: *mut c_void, _refcon: *mut c_void) -> i16 {
        let mut buf = [0u8; 4096];
        let (mut kind, mut size) = (0u32, 0isize);
        // SAFETY: `event` is the event macOS is handing over; its link is copied into a
        // buffer of the size said, and no more of it is read than was written.
        let got = unsafe { AEGetParamPtr(event, DIRECT, UTF8, &mut kind, buf.as_mut_ptr().cast(), buf.len() as isize, &mut size) };
        // (One longer than the buffer is not a link of ours.)
        if got == 0 && size > 0 && size as usize <= buf.len() {
            handed(String::from_utf8_lossy(&buf[..size as usize]).into_owned());
        }
        0
    }
    // SAFETY: the handler is a function that lives as long as the program does.
    if unsafe { AEInstallEventHandler(GURL, GURL, heard, std::ptr::null_mut(), 0) } != 0 {
        crate::trace("link: macOS will not hand links to noobify");
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hear() {}

/// Serializes tests that inspect the process-global `BUNDLES` queue.
#[cfg(test)]
static BUNDLES_TEST: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    /// A song's id is only what its service writes: no path, query or device's name.
    #[test]
    fn a_songs_id_can_hold_no_path_and_no_query() {
        for evil in ["youtube:../../etc/x", "youtube:..%2f..%2fetc", "youtube:dQw4w9WgXcQ?x", "youtube:dQw4w9WgXcQ#x", "youtube:CON", "youtube:-", "soundcloud:12?x=1", "soundcloud:../1", "spotify:track:../../v1/me", "spotify:track:4uLU6hMCjMI75M1A2tKUQC?x", "deezer:3135556/../1", "deezer:0", "youtube:dQw4w9WgXc\u{0131}"] {
            assert!(!super::playable(evil), "{evil}");
        }
        for good in ["youtube:dQw4w9WgXcQ", "youtube:-_w4w9WgXcQ", "soundcloud:293", "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "deezer:3135556"] {
            assert!(super::playable(good), "{good}");
        }
    }

    /// A playlist file is opened from this PC alone: what names another computer, or a
    /// device, is never looked at, and who opened it is told what to do.
    #[test]
    fn a_playlist_file_on_another_computer_is_not_touched() {
        let _turn = super::BUNDLES_TEST.lock().unwrap_or_else(|e| e.into_inner());
        let network = [
            "\\\\server\\share\\x.noobify",
            "//server/share/x.noobify",
            "\\/server\\share/x.noobify",
            "/\\server/share\\x.noobify",
            "\\/server/x.noobify",
            "/\\server/x.NOOBIFY",
            "\\\\server\\x.noobify",
            "//server/x.noobify",
            "\\\\?\\UNC\\server\\share\\x.noobify",
            "\\\\?\\unc\\server\\share\\x.noobify",
            "\\\\?\\UNC\\server\\x.noobify",
            "//?/UNC/server/share/x.noobify",
            "//?/UNC/server/x.noobify",
            "\\\\.\\pipe\\x.noobify",
            "\\\\.\\NUL.noobify",
            "\\\\.\\UNC\\server\\share\\x.noobify",
            "\\\\.\\C:\\x.noobify",
            "\\\\?\\C:\\x.noobify",
            "\\\\?\\GLOBALROOT\\Device\\Mup\\server\\share\\x.noobify",
            "\\\\\\server\\share\\x.noobify",
            "\\\\server@SSL\\DavWWWRoot\\x.noobify",
            "\\\\127.0.0.1\\c$\\x.noobify",
            "\\\\[::1]\\share\\x.noobify",
        ];
        for said in network {
            assert!(super::elsewhere(said), "not elsewhere: {said}");
            assert_eq!(super::bundle(said), None, "{said}");
        }
        let non_bundle_network = ["\\\\server\\share", "//server/share", "\\\\server\\share\\x.mp3", "\\\\server\\share\\.noobify", "\\\\server\\share\\x.noobify\\"];
        for said in non_bundle_network {
            assert!(super::elsewhere(said), "not elsewhere: {said}");
            assert_eq!(super::bundle(said), None, "{said}");
        }
        for said in ["x.noobify", "../x.noobify", "https://server/x.noobify", "file://server/x.noobify", "/home/me/x.mp3", ""] {
            assert_eq!(super::bundle(said), None, "{said}");
        }
        let here = if cfg!(windows) { "C:\\Users\\me\\x.Noobify" } else { "/home/me/x.Noobify" };
        assert_eq!(super::bundle(here).as_deref(), Some(std::path::Path::new(here)));
        // Dropped/picked: every network playlist spelling is refused without reading it;
        // non-playlist network paths fall into the other-files bucket without reading them.
        let [parcels, refused, other] = super::bundles_among(network.iter().chain(&non_bundle_network).map(std::path::PathBuf::from).collect());
        assert!(parcels.is_empty(), "{parcels:?}");
        assert_eq!(refused.len(), network.len(), "{refused:?}");
        assert_eq!(other.len(), non_bundle_network.len(), "{other:?}");
        // As the command line and the local port hand it over.
        super::take_bundles();
        for said in non_bundle_network {
            super::open(said);
        }
        for said in network {
            super::open(said);
        }
        super::open(here);
        let took = super::take_bundles();
        assert_eq!(took.len(), network.len() + 1);
        assert!(took[..network.len()].iter().all(|t| matches!(t, Err(why) if why.contains("Copy it to your PC first"))));
        assert_eq!(took.last().unwrap().as_deref(), Ok(std::path::Path::new(here)));
    }

    /// A desktop entry starts the program where it is, whatever its path holds, and
    /// one whose program is gone is written again.
    #[test]
    fn a_desktop_entry_starts_this_noobify() {
        use super::desktop::*;
        let exe = std::path::Path::new("/home/a b/it's $HOME/100%/noobify");
        let text = text(&Entry { name: "noobify", exe, args: "--open %u", mime: "x-scheme-handler/noobify", icon: "noobify", shown: true });
        assert!(text.contains("\nExec=\"/home/a b/it's \\\\$HOME/100%%/noobify\" --open %u\n"), "{text}");
        assert!(text.contains("\nMimeType=x-scheme-handler/noobify;\n") && text.contains("\nNoDisplay=false\n"));
        assert_eq!(program(&text).as_deref(), Some(exe));
        assert_eq!(quoted(r#"a"b`c\d"#), r#""a\\"b\\`c\\\\d""#);
        let odd = std::path::Path::new(r"/home/a\b/noobify");
        assert_eq!(program(&super::desktop::text(&Entry { name: "noobify", exe: odd, args: "", mime: "x", icon: "noobify", shown: false })).as_deref(), Some(odd));
        let dir = crate::store::test_run().join("desktop-entry");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("noobify.desktop");
        let _ = std::fs::remove_file(&file);
        assert!(wanted(&file), "none yet");
        // (Any file that is there stands in for a noobify that is.)
        let here = dir.join("noobify");
        std::fs::write(&here, b"x").unwrap();
        std::fs::write(&file, super::desktop::text(&Entry { name: "noobify", exe: &here, args: "--open %u", mime: "x-scheme-handler/noobify", icon: "noobify", shown: true })).unwrap();
        assert!(!wanted(&file), "it starts a noobify that is there");
        std::fs::remove_file(&here).unwrap();
        assert!(wanted(&file), "the noobify it starts is gone");
    }

    /// A link carries a song only when it names one: what kind of song it is with
    /// nothing after it ("youtube:", "spotify:track:") was taken for a song before.
    #[test]
    fn a_link_with_no_song_named_carries_none() {
        for song in ["youtube:dQw4w9WgXcQ", "youtube:-_a45678901", "soundcloud:123456", "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "deezer:3135556"] {
            assert!(super::linkable(song), "{song}");
            assert!(super::song(&format!("noobify://play?u={song}&t=Song")).is_some_and(|t| t.uri == song), "{song}");
        }
        for none in ["youtube:", "soundcloud:", "spotify:track:", "deezer:", "youtube::", "deezer:track:", "spotify:track::", "spotify:", "spotify:album:4uLU6hMCjMI75M1A2tKUQC", ""] {
            assert!(!super::linkable(none), "{none:?}");
            assert_eq!(super::song(&format!("noobify://play?u={none}&t=Song")).map(|t| t.uri), None, "{none:?}");
        }
    }

    /// A link's start reads the same in capitals ("NOOBIFY://PLAY?…", as some programs
    /// hand it over), where before such a link was dropped; what follows keeps its case.
    #[test]
    fn a_link_written_in_capitals_is_still_noobifys() {
        assert_eq!(super::own("NOOBIFY://PLAY?u=youtube:dQw4w9WgXcQ&t=A"), "noobify://play?u=youtube:dQw4w9WgXcQ&t=A");
        assert_eq!(super::own("Noobify://List/?id=AbCdEfGh_-"), "noobify://list/?id=AbCdEfGh_-");
        assert_eq!(super::own("NOOBIFY://DISCORD"), "noobify://discord");
        for same in ["noobify://play?u=youtube:dQw4w9WgXcQ&T=A", "NOOBIFY:/play", "https://NOOBIFY.xyz/l/AbCdEfGh_-", "discord-123://JOIN", "NOOBIFYX://PLAY", "", "n\u{f6}obify://play"] {
            assert_eq!(super::own(same), same);
        }
        let song = super::song("NOOBIFY://PLAY?u=youtube:dQw4w9WgXcQ&t=Never%20Gonna&a=Rick").unwrap();
        assert_eq!((song.uri.as_str(), song.name.as_str(), song.artists.as_str()), ("youtube:dQw4w9WgXcQ", "Never Gonna", "Rick"));
        assert_eq!(super::list_id("NOOBIFY://list?id=AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id("Noobify://LIST?id=AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        // (The id's own case is not touched: another list's would be another id.)
        assert_eq!(super::list_id("NOOBIFY://LIST?ID=AbCdEfGh_-"), None);
        // Carried out as written small: a list link asked in capitals opens its list.
        super::open("NOOBIFY://LIST?id=CapsCaps_-");
        assert_eq!(super::take_opened_list().as_deref(), Some("CapsCaps_-"));
    }

    #[test]
    fn a_list_link_gives_its_id_and_nothing_else() {
        let site = crate::along::site();
        assert_eq!(super::list_id("noobify://list?id=AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id("noobify://list/?x=1&id=AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id(&format!("{site}/l/AbCdEfGh_-")).as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id(&format!("  {site}/l/AbCdEfGh_-/?from=discord#x ")).as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id("https://noobify.xyz/l/AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        assert_eq!(super::list_id("noobify.xyz/l/AbCdEfGh_-").as_deref(), Some("AbCdEfGh_-"));
        // Not a list, not its id, not this relay's.
        for not in ["noobify://list?id=AbCd", "noobify://list?id=AbCdEfGh_-/x", "noobify://play?id=AbCdEfGh_-", "https://evil.example/l/AbCdEfGh_-", "https://noobify.xyz.evil.example/l/AbCdEfGh_-", "https://noobify.xyz/l/AbCd%2FfGh_-", "https://noobify.xyz/song?u=x", "ftp://noobify.xyz/l/AbCdEfGh_-", "http://noobify.xyz/l/AbCdEfGh_-", "javascript:noobify.xyz/l/AbCdEfGh_-"] {
            assert_eq!(super::list_id(not), None, "{not}");
        }
    }

    #[test]
    fn a_play_link_gives_its_song_and_nothing_else() {
        let t = super::song("noobify://play/?u=youtube:abc_-123456&t=Mellow%20My%20Man&a=The+Roots").unwrap();
        assert_eq!((t.uri.as_str(), t.name.as_str(), t.artists.as_str()), ("youtube:abc_-123456", "Mellow My Man", "The Roots"));
        assert!(super::song("noobify://play?u=file:C:/x.mp3&t=X").is_none());
        assert!(super::song("noobify://play?u=youtube:abc_-1234%22&t=X").is_none());
        assert!(super::song("noobify://other?u=youtube:abc_-123456&t=X").is_none());
        assert!(super::song("noobify://play?u=youtube:abc_-123456").is_none());
    }
}

#[cfg(all(test, windows))]
mod win_paths;
