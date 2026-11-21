//! The settings page: every choice in one place, one line each.

use crate::views::chip;
use crate::{App, config, dig, theme, update, youtube};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, pos2, vec2};
use std::sync::atomic::Ordering;

/// The page is a column this wide in the middle of the tile.
const WIDTH: f32 = 680.0;

fn heading(ui: &mut Ui, title: &str) {
    let p = theme::pal();
    ui.add_space(20.0);
    ui.label(RichText::new(title).size(11.5).family(theme::bold()).color(p.accent));
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, p.border);
    ui.add_space(2.0);
}

/// One setting: its name and a few words about it on the left, its control on the
/// right. Controls are laid out from the right edge, so the last one added is leftmost.
fn row(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, 0.64, name, about, control);
}

/// The same for a control that needs more room: a row of choices.
fn row_wide(ui: &mut Ui, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    line(ui, 0.36, name, about, control);
}

fn line(ui: &mut Ui, share: f32, name: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let p = theme::pal();
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        ui.set_min_height(if about.is_empty() { 28.0 } else { 38.0 });
        ui.vertical(|ui| {
            ui.set_width(ui.available_width() * share);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(RichText::new(name).size(13.5).color(p.text));
            if !about.is_empty() {
                ui.label(RichText::new(about).size(11.5).color(p.dim));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// A one-line text box for a saved setting. What is typed is held until Enter or
/// until the box is left; then it is given back, if it differs from what was saved.
pub(crate) fn field(ui: &mut Ui, id: &str, saved: &str, hint: &str, secret: bool) -> Option<String> {
    let id = egui::Id::NULL.with(("setting", id));
    let mut text = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| saved.to_owned());
    let width = (ui.available_width() - 8.0).clamp(90.0, 220.0);
    let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text(hint).password(secret).desired_width(width).background_color(theme::pal().hover));
    if resp.lost_focus() {
        ui.data_mut(|d| d.remove::<String>(id));
        return (text.trim() != saved).then(|| text.trim().to_owned());
    }
    if resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    }
    None
}

/// An on/off switch. True when it was clicked.
fn switch(ui: &mut Ui, on: bool) -> bool {
    let p = theme::pal();
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let t = ui.ctx().animate_bool_with_time(resp.id, on, 0.12);
    ui.painter().rect_filled(rect, 10.0, p.hover.lerp_to_gamma(p.accent, t));
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    ui.painter().circle_filled(pos2(x, rect.center().y), 7.0, p.dim.lerp_to_gamma(p.bg, t));
    resp.clicked()
}

/// One of several: a chip per choice, in reading order. The one clicked, if any.
fn choice(ui: &mut Ui, names: &[&str], now: usize) -> Option<usize> {
    let mut picked = None;
    for (i, name) in names.iter().enumerate().rev() {
        if chip(ui, name, i == now) && i != now {
            picked = Some(i);
        }
    }
    picked
}

/// Opens a folder in the file manager.
fn reveal(folder: &std::path::Path) {
    let _ = std::fs::create_dir_all(folder);
    let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(folder).spawn();
}

/// Which list is unfolded under its line.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Unfolded {
    #[default]
    None,
    Equaliser,
    Passed,
    Hidden,
}

impl App {
    pub(crate) fn settings_ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
        // `--settings 400` shows the page scrolled that far down, for looking at it.
        if let Some(down) = std::env::args().skip_while(|a| a != "--settings").nth(1).and_then(|n| n.parse::<f32>().ok()) {
            area = area.vertical_scroll_offset(down);
        }
        area.show(ui, |ui| {
            let width = WIDTH.min(ui.available_width() - 20.0);
            let side = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(side);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.settings_body(ui, &ctx);
                    ui.add_space(24.0);
                });
            });
        });
    }

    fn unfold(&mut self, which: Unfolded) {
        self.unfolded = if self.unfolded == which { Unfolded::None } else { which };
    }

    fn settings_body(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = theme::pal();
        // Read once per frame drawn: other threads change it too (the folder picker).
        let cfg = config::load();
        ui.add_space(6.0);
        ui.label(RichText::new("Settings").size(26.0).family(theme::bold()).color(p.text));

        heading(ui, "PLAYBACK");
        row(ui, "Even out volume", "Each song is measured once and played at the same loudness.", |ui| {
            if switch(ui, cfg.level_volume) {
                youtube::set_levelling(!cfg.level_volume);
                config::update(|c| c.level_volume = !cfg.level_volume);
            }
        });
        row(ui, "Keep playing when the queue ends", "Similar songs are added.", |ui| {
            if switch(ui, cfg.autoplay) {
                config::update(|c| c.autoplay = !cfg.autoplay);
            }
        });
        if cfg.autoplay {
            row_wide(ui, "Songs it adds", "By the artist you were just playing, or by artists like them.", |ui| {
                if let Some(reach) = choice(ui, &["Mostly that artist", "A mix", "Mostly others"], cfg.reach.min(2) as usize) {
                    config::update(|c| c.reach = reach as u8);
                }
            });
        }
        row(ui, "Keyboard media keys", "Play, next and previous. Changes when noobify next starts.", |ui| {
            if switch(ui, cfg.media_keys) {
                config::update(|c| c.media_keys = !cfg.media_keys);
            }
        });
        let (mut flip, mut bands) = (false, false);
        row(ui, "Equaliser", "", |ui| {
            flip = switch(ui, self.eq_on);
            bands = chip(ui, "Bands", self.unfolded == Unfolded::Equaliser);
        });
        if flip {
            self.eq_on = !self.eq_on;
            crate::eq::set(self.eq_on, &self.eq);
            self.eq_dirty = true;
        }
        if bands {
            self.unfold(Unfolded::Equaliser);
        }
        if self.unfolded == Unfolded::Equaliser {
            self.eq_ui(ui);
        }

        heading(ui, "SUGGESTIONS AND HOME");
        let held = dig::skipped();
        let about = match held {
            0 => "A song skipped early three times is no longer suggested.".to_owned(),
            n => format!("A song skipped early three times is no longer suggested: {n} now."),
        };
        row(ui, "Learn from skips", &about, |ui| {
            if switch(ui, cfg.skip_memory) {
                dig::set_skip_memory(!cfg.skip_memory);
                config::update(|c| c.skip_memory = !cfg.skip_memory);
            }
            if held > 0 && chip(ui, "Forget", false) {
                dig::forget_skips();
            }
        });
        let passed = dig::passed();
        let mut open = false;
        row(ui, "Not interested", "Artists, songs and crates you turned down.", |ui| {
            if passed.is_empty() {
                ui.label(RichText::new("None").size(12.0).color(p.dim));
            } else {
                open = chip(ui, &format!("{} · Show", passed.len()), self.unfolded == Unfolded::Passed);
            }
        });
        if open {
            self.unfold(Unfolded::Passed);
        }
        if self.unfolded == Unfolded::Passed && !passed.is_empty() {
            let names: Vec<(String, String)> = passed.iter().rev().map(|(_, key, label)| (key.clone(), label.clone())).collect();
            if let Some(back) = taken_back(ui, "passed", &names, "Take back") {
                dig::unpass(back.as_deref());
            }
        }
        row(ui, "Crates and scenes on Home", "Rows for digging further out, at the end of Home.", |ui| {
            if switch(ui, cfg.home_crates) {
                config::update(|c| c.home_crates = !cfg.home_crates);
                self.home_cache = None;
            }
        });

        heading(ui, "LYRICS AND VIDEO");
        row(ui, "Lyrics", "", |ui| {
            if switch(ui, self.show_lyrics) {
                self.show_lyrics = !self.show_lyrics;
                let on = self.show_lyrics;
                config::update(|c| c.lyrics = on);
            }
        });
        row_wide(ui, "Lyric highlighting", "Word by word needs exact word timing; songs without it highlight the line.", |ui| {
            if let Some(mode) = choice(ui, &["Line by line", "Word by word"], self.lyric_words.min(1) as usize) {
                self.lyric_words = mode as u8;
                config::update(|c| c.lyric_words = mode as u8);
            }
        });
        row(ui, "Music videos", "In Now Playing, for songs that have an official one.", |ui| {
            if switch(ui, self.video_on) {
                self.video_on = !self.video_on;
                let on = self.video_on;
                config::update(|c| c.video = on);
            }
        });
        row(ui, "Hold lyrics and video back", "For sound that arrives late: wireless headphones, a mixer.", |ui| {
            let mut delay = crate::output::EXTRA_DELAY_MS.load(Ordering::Relaxed);
            let slider = ui.add(egui::Slider::new(&mut delay, -300..=800).step_by(10.0).suffix(" ms"));
            if slider.changed() {
                crate::output::EXTRA_DELAY_MS.store(delay, Ordering::Relaxed);
            }
            if slider.drag_stopped() || slider.lost_focus() {
                config::update(|c| c.sound_delay = delay);
            }
        });

        heading(ui, "APPEARANCE");
        let mut theme_picked = None;
        row_wide(ui, "Theme", "Ctrl+T steps to the next one.", |ui| theme_picked = choice(ui, &theme::THEMES, cfg.theme as usize));
        if let Some(t) = theme_picked {
            self.set_theme(ctx, t as u8);
        }
        row_wide(ui, "Font", "", |ui| {
            if let Some(font) = choice(ui, &["Segoe UI", "JetBrains", "Cascadia", "Consolas"], cfg.font.min(3) as usize) {
                config::update(|c| c.font = font as u8);
                theme::install_fonts(ctx);
            }
        });
        row_wide(ui, "Visualiser", "", |ui| {
            let names = crate::scenes::LOOKS.map(|l| l.1);
            if let Some(at) = choice(ui, &names, crate::scenes::place(self.viz_style)) {
                let style = crate::scenes::LOOKS[at].0;
                self.viz_style = style;
                config::update(|c| c.viz_style = style);
            }
        });
        row(ui, "Spectrum behind the player bar", "", |ui| {
            if switch(ui, self.viz_in_bar) {
                self.viz_in_bar = !self.viz_in_bar;
                let on = self.viz_in_bar;
                config::update(|c| c.viz_in_bar = on);
            }
        });
        row(ui, "Colours follow each song", "The visualiser takes a palette that fits the song's cover, sound and feel, and brightens as the song lifts. Off: the theme's own colours.", |ui| {
            if switch(ui, cfg.drift) {
                config::update(|c| c.drift = !cfg.drift);
                crate::vibe::ON.store(!cfg.drift, Ordering::Relaxed);
            }
        });
        row(ui, "Cover behind the app", "The playing song's cover, blurred, behind the page.", |ui| {
            if let Some(at) = choice(ui, &["Off", "Now Playing", "Everywhere"], cfg.cover_wash.min(2) as usize) {
                config::update(|c| c.cover_wash = at as u8);
                crate::vibe::WASH.store(at as u8, Ordering::Relaxed);
            }
        });

        heading(ui, "STORAGE");
        let (songs, bytes) = youtube::bank_stats();
        let size = if bytes < 1_000_000_000 { format!("{} MB", bytes / 1_000_000) } else { format!("{:.1} GB", bytes as f64 / 1e9) };
        let about = format!("{songs} song{} · {size}, kept so they start at once.", if songs == 1 { "" } else { "s" });
        let mut cleared = None;
        row_wide(ui, "Song bank", &about, |ui| {
            const LIMITS: [u32; 4] = [1, 3, 10, 25];
            let now = LIMITS.iter().position(|gb| *gb == cfg.bank_gb).unwrap_or(usize::MAX);
            if let Some(i) = choice(ui, &["1 GB", "3 GB", "10 GB", "25 GB"], now) {
                config::update(|c| c.bank_gb = LIMITS[i]);
            }
            ui.add_space(10.0);
            if chip(ui, "Clear", false) {
                youtube::clear_bank();
                cleared = Some("Song bank cleared");
            }
        });
        let about = format!("{:.0} MB of 150 MB. Fetched again as you browse.", crate::art::disk_bytes() as f64 / 1e6);
        row(ui, "Covers and pages", &about, |ui| {
            if chip(ui, "Clear", false) {
                crate::art::clear_disk();
                let _ = std::fs::remove_dir_all(config::dir().join("pages"));
                cleared = Some("Saved covers and pages cleared");
            }
        });
        if let Some(what) = cleared {
            self.toast = Some((std::time::Instant::now(), what.into()));
        }
        let folder = youtube::exports();
        row(ui, "Downloads", &folder.display().to_string(), |ui| {
            if chip(ui, "Open", false) {
                reveal(&folder);
            }
            if chip(ui, "Change", false) {
                let (start, ctx) = (folder.clone(), ctx.clone());
                std::thread::spawn(move || {
                    if let Some(picked) = rfd::FileDialog::new().set_directory(&start).pick_folder() {
                        config::update(|c| c.download_dir = picked.display().to_string());
                        ctx.request_repaint();
                    }
                });
            }
        });
        let data = config::dir();
        row(ui, "noobify's own files", &data.display().to_string(), |ui| {
            if chip(ui, "Open", false) {
                reveal(&data);
            }
        });
        if !cfg.hidden.is_empty() {
            let mut open = false;
            row(ui, "Hidden from the library", "Hidden here only; nothing changes on Spotify.", |ui| {
                open = chip(ui, &format!("{} · Show", cfg.hidden.len()), self.unfolded == Unfolded::Hidden);
            });
            if open {
                self.unfold(Unfolded::Hidden);
            }
            if self.unfolded == Unfolded::Hidden {
                if let Some(back) = taken_back(ui, "hidden", &cfg.hidden, "Show again") {
                    self.unhide(ctx, back.as_deref());
                }
            }
        }

        heading(ui, "ACCOUNTS");
        {
            if self.no_spotify {
                let mut named = None;
                row(ui, "Your name", "What the corner of the title bar calls you. Kept on this computer only.", |ui| named = super::settings::field(ui, "profile-name", &cfg.profile_name, &self.profile_name(), false));
                if let Some(name) = named {
                    config::update(|c| c.profile_name = name);
                }
            }
            let about = if self.no_spotify { "Not connected.".to_owned() } else { format!("Signed in as {}.", self.user) };
            let mut out = false;
            row(ui, "Spotify", &about, |ui| out = chip(ui, if self.no_spotify { "Connect" } else { "Sign out" }, false));
            if out {
                self.sign_out();
            }
            // For whoever would rather go through an app of their own than sign in as
            // Spotify's player: only its Client ID, which is asked for nowhere else.
            let mut own = None;
            row(ui, "Own Spotify app (advanced)", &format!("Leave empty. Or the Client ID of your own Spotify developer app, with {} as its redirect URI, to sign in through it the next time.", crate::auth::REDIRECT_URI), |ui| own = field(ui, "own-app", &cfg.own_app_id, "Client ID", false));
            if let Some(text) = own {
                let text = text.trim().to_owned();
                if text.is_empty() || crate::auth::is_client_id(&text) {
                    config::update(|c| c.own_app_id = text);
                }
            }
        }
        row(ui, "YouTube", "No account needed.", |_| {});
        if crate::discord::available() {
            row(ui, "Discord status", "Shows the song you're listening to on your Discord profile while Discord is open.", |ui| {
                if switch(ui, cfg.discord) {
                    config::update(|c| c.discord = !cfg.discord);
                }
            });
        }
        let mut sound = None;
        row(ui, "SoundCloud profile", "Its likes and playlists join your library. A profile's name or a link to it.", |ui| sound = field(ui, "sc-user", &cfg.soundcloud_user, "name or link", false));
        if let Some(text) = sound {
            match youtube::sound_profile(&text) {
                Some(_) | None if text.is_empty() => config::update(|c| c.soundcloud_user.clear()),
                Some(name) => config::update(|c| c.soundcloud_user = name),
                None => self.toast = Some((std::time::Instant::now(), "That is not a SoundCloud profile name or link".into())),
            }
            (self.sc_asked, self.sc_cards) = (false, Vec::new());
        }
        if !cfg.soundcloud_user.is_empty() {
            let mut token = None;
            row(ui, "SoundCloud token", "Only for private likes and playlists: the oauth_token cookie of soundcloud.com in your browser.", |ui| token = field(ui, "sc-token", &cfg.soundcloud_token, "optional", true));
            if let Some(text) = token {
                config::update(|c| c.soundcloud_token = text);
                (self.sc_asked, self.sc_cards) = (false, Vec::new());
            }
        }

        let mut discogs = None;
        row(ui, "Discogs token", "Optional and free, made at discogs.com/settings/developers. Digging through Discogs works without it; with it more can be dug in a minute and covers come sooner.", |ui| discogs = field(ui, "discogs-token", &cfg.discogs_token, "optional", true));
        if let Some(text) = discogs {
            config::update(|c| c.discogs_token = text);
        }

        let (mut key, mut secret) = (None, None);
        row(ui, "Last.fm API key", "Adds what Last.fm's listeners play alongside a song to the songs added when the queue ends.", |ui| key = field(ui, "lastfm-key", &cfg.lastfm_key, "API key", false));
        if let Some(text) = key {
            config::update(|c| c.lastfm_key = text);
        }
        if !cfg.lastfm_key.is_empty() {
            row(ui, "Last.fm shared secret", "Needed to connect your account and scrobble.", |ui| secret = field(ui, "lastfm-secret", &cfg.lastfm_secret, "shared secret", true));
            if let Some(text) = secret {
                config::update(|c| c.lastfm_secret = text);
            }
        }
        if !cfg.lastfm_key.is_empty() && !cfg.lastfm_secret.is_empty() {
            let user = crate::lastfm::user();
            let about = user.as_ref().map_or("Not connected. Plays are sent to your profile once it is.".to_owned(), |name| format!("Connected as {name}."));
            let (mut flip, mut link) = (false, false);
            row(ui, "Scrobble to Last.fm", &about, |ui| {
                if user.is_some() {
                    flip = switch(ui, cfg.scrobble);
                }
                link = chip(ui, if user.is_some() { "Disconnect" } else { "Connect" }, false);
            });
            if flip {
                config::update(|c| c.scrobble = !cfg.scrobble);
            }
            match (link, user.is_some()) {
                (true, true) => crate::lastfm::disconnect(),
                (true, false) => {
                    // Last.fm's page opens in the browser; the account is picked up
                    // here as soon as noobify is approved on it.
                    let (tx, wake) = (self.tx.clone(), ctx.clone());
                    std::thread::spawn(move || {
                        let said = match crate::lastfm::start_connect() {
                            Err(e) => e,
                            Ok((page, token)) => {
                                crate::open_link(&page);
                                let mut done = Err("Last.fm was not approved in time. Try Connect again.".to_owned());
                                for _ in 0..40 {
                                    std::thread::sleep(std::time::Duration::from_secs(3));
                                    if let Ok(name) = crate::lastfm::finish_connect(&token) {
                                        done = Ok(format!("Connected to Last.fm as {name}"));
                                        break;
                                    }
                                }
                                done.unwrap_or_else(|e| e)
                            }
                        };
                        let _ = tx.send(crate::Msg::Toast(said));
                        wake.request_repaint();
                    });
                }
                _ => {}
            }
        }
        updates(ui, ctx, &cfg);
        let mut show = false;
        row(ui, "What's new", "What changed in this version and the ones before it.", |ui| show = chip(ui, "Show", false));
        if show {
            self.news = Some(String::new());
        }
    }
}

/// The version, what is known about a newer one, and what can be done about it.
fn updates(ui: &mut Ui, ctx: &egui::Context, cfg: &config::Config) {
    use update::State;
    heading(ui, "UPDATES");
    let state = update::state();
    let installed = update::installed();
    let about = state.words();
    row(ui, &format!("noobify {}", update::CURRENT), &about, |ui| {
        match &state {
            State::Ready(_) if chip(ui, "Restart to update", true) => update::restart(),
            State::Available(_) if installed && chip(ui, "Download", true) => update::download_now(),
            State::Available(m) if !installed && m.page.starts_with("https://") && chip(ui, "Download page", true) => ctx.open_url(egui::OpenUrl::new_tab(&m.page)),
            State::Blocked(m) if chip(ui, "Get it on GitHub", true) => ctx.open_url(egui::OpenUrl::new_tab(update::page_of(m))),
            _ => {}
        }
        let busy = matches!(state, State::Checking | State::Downloading(..));
        if !busy && state != State::Off && chip(ui, if matches!(state, State::Failed(_)) { "Try again" } else { "Check for updates" }, false) {
            update::check_now();
        }
    });
    if let State::Available(m) | State::Downloading(m, _) | State::Ready(m) = &state
        && !m.notes.trim().is_empty()
    {
        ui.label(RichText::new(m.notes.trim()).size(11.5).color(theme::pal().dim));
    }
    if state != State::Off && installed {
        row(ui, "Update automatically", "Downloads a newer version when there is one. Off: only says so.", |ui| {
            if switch(ui, cfg.update_auto) {
                let on = !cfg.update_auto;
                config::update(|c| c.update_auto = on);
            }
        });
    }
}

/// A list of things set aside (id and name), each with a button to take it back, and
/// one for all of them. `Some(Some(id))` for one, `Some(None)` for all.
fn taken_back(ui: &mut Ui, id: &str, items: &[(String, String)], word: &str) -> Option<Option<String>> {
    let p = theme::pal();
    let mut back = None;
    egui::Frame::new().fill(p.hover.gamma_multiply(0.5)).corner_radius(6).inner_margin(8).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt(id).max_height(200.0).show(ui, |ui| {
            for (key, name) in items {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(name.chars().take(60).collect::<String>()).size(12.5).color(p.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if chip(ui, word, false) {
                            back = Some(Some(key.clone()));
                        }
                    });
                });
            }
        });
        if items.len() > 1 && chip(ui, &format!("{word}: all {}", items.len()), false) {
            back = Some(None);
        }
    });
    back
}
