//! Windows' media panel (System Media Transport Controls): the box with the cover,
//! the song and play/skip buttons that Windows shows beside the volume flyout, in
//! Quick Settings and on the lock screen, as it does for Spotify and browsers.
//! On macOS it is Now Playing (Control Centre, the lock screen, the keyboard's media
//! keys); on Linux, MPRIS, which the desktop's own media controls and keys go by.
//!
//! Joining it also changes how media keys reach noobify: Windows hands them to the
//! player used last, so noobify no longer takes them from other players while it
//! runs (`player::set_panel` drops its own hold on them). Headset buttons come the
//! same way. Settings → Shortcuts → Media keys turns both off together.

use crate::api::Track;

pub struct Panel {
    /// None if Windows wouldn't give the media panel (the taskbar buttons still work).
    controls: Option<souvlaki::MediaControls>,
    /// Previous, Play/Pause and Next under the taskbar preview (`thumbbar`), held here
    /// beside the media panel but not tied to the Media keys setting.
    thumbbar: Option<crate::thumbbar::ThumbBar>,
    attached: bool,
    /// `player::keys_gen` when Settings were last read.
    seen: u64,
    /// The song and whether it was playing, as last told to Windows.
    shown: Option<(String, bool)>,
    /// The position last told to Windows and when, to notice a seek.
    told: Option<(std::time::Instant, u32, bool)>,
}

impl Panel {
    /// The panel for noobify's window, and its taskbar preview buttons. None when
    /// Windows gives neither (or in a test run, which must not show up there).
    pub fn new(frame: &eframe::Frame) -> Option<Self> {
        // Test runs stay out of it, unless a test is of the panel itself (--panel).
        if crate::offscreen() && !crate::args::all().any(|a| a == "--panel") {
            return None;
        }
        // Windows' panel belongs to a window; macOS's and Linux's to the program.
        #[cfg(windows)]
        let hwnd = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(handle) = frame.window_handle().ok()?.as_raw() else { return None };
            Some(handle.hwnd.get() as *mut std::ffi::c_void)
        };
        #[cfg(not(windows))]
        let hwnd = None;
        let config = souvlaki::PlatformConfig { display_name: "noobify", dbus_name: "noobify", hwnd };
        let controls = souvlaki::MediaControls::new(config).ok();
        let thumbbar = crate::thumbbar::ThumbBar::new(frame);
        if controls.is_none() && thumbbar.is_none() {
            return None;
        }
        Some(Self { controls, thumbbar, attached: false, seen: u64::MAX, shown: None, told: None })
    }

    /// Each frame: follows Settings, and tells Windows what is playing when that
    /// changes (a new song, play or pause, a seek). Costs nothing otherwise.
    pub fn sync(&mut self, track: Option<&Track>, playing: bool, pos: u32) {
        if let Some(bar) = &mut self.thumbbar {
            bar.sync(track.is_some(), playing);
        }
        let Some(controls) = &mut self.controls else { return };
        let generation = crate::player::keys_gen();
        if generation != self.seen {
            self.seen = generation;
            let want = crate::config::load().media_keys;
            if want != self.attached {
                self.attached = if want { controls.attach(press).is_ok() } else { controls.detach().map_or(true, |_| false) };
                crate::player::set_panel(self.attached);
            }
            self.shown = None;
        }
        if !self.attached {
            return;
        }
        use souvlaki::{MediaMetadata, MediaPlayback, MediaPosition};
        let Some(track) = track else {
            if self.shown.take().is_some() {
                let _ = controls.set_playback(MediaPlayback::Stopped);
            }
            return;
        };
        let now = (track.uri.clone(), playing);
        // Where the song would be had nobody moved it since it was last told.
        let jumped = self.told.is_some_and(|(when, at, was)| {
            let expected = at + if was { when.elapsed().as_millis() as u32 } else { 0 };
            expected.abs_diff(pos) > 1500
        });
        if self.shown.as_ref() == Some(&now) && !jumped {
            return;
        }
        if self.shown.as_ref().is_none_or(|(uri, _)| *uri != track.uri) {
            let cover = track.art_big.as_deref().or(track.art.as_deref()).filter(|u| u.starts_with("http"));
            let _ = controls.set_metadata(MediaMetadata {
                title: Some(&track.name),
                artist: Some(&track.artists),
                album: Some(track.album.as_str()).filter(|a| !a.is_empty()),
                cover_url: cover,
                duration: (track.duration_ms > 0).then(|| std::time::Duration::from_millis(track.duration_ms as u64)),
            });
        }
        let progress = Some(MediaPosition(std::time::Duration::from_millis(pos as u64)));
        let _ = controls.set_playback(if playing { MediaPlayback::Playing { progress } } else { MediaPlayback::Paused { progress } });
        self.shown = Some(now);
        self.told = Some((std::time::Instant::now(), pos, playing));
    }
}

/// A button in the panel, a media key or a headset button.
fn press(event: souvlaki::MediaControlEvent) {
    use souvlaki::{MediaControlEvent as E, SeekDirection};
    crate::player::drive(|player| {
        let (playing, pos) = {
            let s = crate::lock(&player.state);
            (s.playing, s.position_ms())
        };
        let by = |forward: bool, ms: u32| player.seek(if forward { pos + ms } else { pos.saturating_sub(ms) });
        match event {
            E::Play if !playing => player.toggle(),
            E::Pause | E::Stop if playing => player.toggle(),
            E::Toggle => player.toggle(),
            E::Next => player.next(),
            E::Previous => player.prev(),
            E::Seek(way) => by(way == SeekDirection::Forward, 10_000),
            E::SeekBy(way, d) => by(way == SeekDirection::Forward, d.as_millis() as u32),
            E::SetPosition(souvlaki::MediaPosition(d)) => player.seek(d.as_millis() as u32),
            _ => {}
        }
    });
}
