//! `noobify://play?u=<song>&t=<title>&a=<artists>`: a song to play, from the "Play on
//! noobify" page a friend's Discord status links to (relay/, `/play`). Windows hands
//! the link to noobify as `--open <link>`: a noobify already open plays it (the new one
//! passes it on and closes, `remote::show_running`), or else this one does as it starts.

use crate::api::Track;

/// The song in a `noobify://play` link, if it is one.
pub fn song(link: &str) -> Option<Track> {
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
    playable(uri) && uri.len() <= 64 && uri.chars().all(|c| c.is_ascii_alphanumeric() || ":-_".contains(c))
}

/// The shared list a link is to, by its id: `noobify://list?id=<id>`, from the list's
/// page, or the page's own link as pasted into Search, `<relay>/l/<id>` (with or
/// without its `https://`, the relay this noobify talks to or noobify's own site).
pub fn list_id(link: &str) -> Option<String> {
    let link = link.trim();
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
    ["youtube:", "soundcloud:", "spotify:track:", "deezer:"].iter().any(|p| uri.starts_with(p)) && uri.len() < 80 && !uri.chars().any(|c| c.is_control() || c.is_whitespace())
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

/// (macOS, Linux: not yet. There the system is not told, and `noobify://` links are
/// not opened by noobify.)
#[cfg(not(windows))]
pub fn register() {}

#[cfg(test)]
mod tests {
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
        let t = super::song("noobify://play/?u=youtube:abc_-1&t=Mellow%20My%20Man&a=The+Roots").unwrap();
        assert_eq!((t.uri.as_str(), t.name.as_str(), t.artists.as_str()), ("youtube:abc_-1", "Mellow My Man", "The Roots"));
        assert!(super::song("noobify://play?u=file:C:/x.mp3&t=X").is_none());
        assert!(super::song("noobify://play?u=youtube:a%22b&t=X").is_none());
        assert!(super::song("noobify://other?u=youtube:abc&t=X").is_none());
        assert!(super::song("noobify://play?u=youtube:abc").is_none());
    }
}
