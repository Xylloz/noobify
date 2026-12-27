use crate::config;
use librespot_oauth::{OAuthClient, OAuthClientBuilder, OAuthToken};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Must be registered as a redirect URI on the user's Spotify developer app.
pub const REDIRECT_URI: &str = "http://127.0.0.1:8989/login";

/// Read-only, besides playing: noobify changes nothing on the Spotify account (a song
/// liked here is liked here, see `App::set_liked`; nothing is added to its playlists or
/// sent to its other players), so it asks to change nothing.
const SCOPES: &[&str] = &[
    "streaming",
    "user-read-private",
    "playlist-read-private",
    "playlist-read-collaborative",
    "user-library-read",
    "user-read-recently-played",
    "user-top-read",
    "user-follow-read",
    "user-read-playback-state",
];

/// Signing in as Spotify's own player, the way the playback session already does:
/// no developer app, so no Client ID to make and no list of allowed accounts. Spotify
/// does not offer this to other apps; it may stop working whenever they change it.
pub fn player_id() -> String {
    librespot_core::SessionConfig::default().client_id
}

/// Whether this could be the Client ID of a developer app: 32 letters and digits.
pub fn is_client_id(text: &str) -> bool {
    text.len() == 32 && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Where Spotify's own player expects the sign-in to come back to.
const PLAYER_REDIRECT_URI: &str = "http://127.0.0.1:5588/login";

struct Tok {
    access: String,
    refresh: String,
    expires: Instant,
}

pub struct Auth {
    client_id: String,
    tok: Mutex<Tok>,
}

fn client(client_id: &str, browser: bool) -> Result<OAuthClient, String> {
    let back = if client_id == player_id() { PLAYER_REDIRECT_URI } else { REDIRECT_URI };
    let mut b = OAuthClientBuilder::new(client_id, back, SCOPES.to_vec())
        .with_custom_message("<h2>Noobify is signed in.</h2>You can close this tab.");
    if browser {
        b = b.open_in_browser();
    }
    b.build().map_err(|e| e.to_string())
}

/// Ends a browser sign-in that is still waiting (the listener went back to noobify
/// instead): its listener is called as the browser would, with no code, so it stops
/// and frees its port for the next try.
pub fn cancel_login(client_id: &str) {
    let back = if client_id == player_id() { PLAYER_REDIRECT_URI } else { REDIRECT_URI };
    let Some(addr) = back.strip_prefix("http://").and_then(|r| r.split('/').next()).and_then(|a| a.parse::<std::net::SocketAddr>().ok()) else { return };
    if let Ok(mut s) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(1)) {
        use std::io::Write;
        let _ = s.write_all(b"GET /login?error=cancelled HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    }
}

/// Held from asking Spotify for a new token until the new refresh token is saved.
/// Spotify replaces the refresh token each time, so noobify closing in between (as
/// an update's setup closes it) would leave a saved one Spotify no longer accepts.
/// The update waits for this (see `update::finish`).
pub static EXCHANGING: Mutex<()> = Mutex::new(());

/// Spotify itself turned the saved sign-in down (access removed, or the token
/// replaced), as opposed to not being reachable: only then must one sign in again.
pub fn refused(why: &str) -> bool {
    why.contains("invalid_grant") || why.contains("invalid_client")
}

impl Auth {
    /// Full browser sign-in (authorization code + PKCE). Blocks until approved.
    pub fn login(client_id: &str) -> Result<Arc<Auth>, String> {
        let t = client(client_id, true)?.get_access_token().map_err(|e| e.to_string())?;
        Ok(Self::from_token(client_id, t, ""))
    }

    /// Signed in from the stored refresh token without asking Spotify first: the
    /// access token is got the first time one is needed (see `token`), so noobify
    /// opens signed in at once, with or without a network.
    pub fn saved(client_id: &str, refresh: &str) -> Arc<Auth> {
        Arc::new(Auth { client_id: client_id.to_owned(), tok: Mutex::new(Tok { access: String::new(), refresh: refresh.to_owned(), expires: Instant::now() }) })
    }

    /// Silent sign-in from a stored refresh token.
    pub fn resume(client_id: &str, refresh: &str) -> Result<Arc<Auth>, String> {
        let _exchanging = EXCHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let t = client(client_id, false)?.refresh_token(refresh).map_err(|e| e.to_string())?;
        Ok(Self::from_token(client_id, t, refresh))
    }

    fn from_token(client_id: &str, t: OAuthToken, old_refresh: &str) -> Arc<Auth> {
        let tok = Self::store(t, old_refresh);
        Arc::new(Auth { client_id: client_id.to_owned(), tok: Mutex::new(tok) })
    }

    fn store(t: OAuthToken, old_refresh: &str) -> Tok {
        // Spotify rotates refresh tokens; keep the old one if none came back.
        let refresh = if t.refresh_token.is_empty() { old_refresh.to_owned() } else { t.refresh_token };
        let saved = refresh.clone();
        config::update(|c| c.refresh_token = saved);
        Tok { access: t.access_token, refresh, expires: t.expires_at }
    }

    /// No Spotify account at all: noobify as a YouTube player. Nothing is ever asked of
    /// Spotify; whatever would need it is told that it is not connected.
    pub fn none() -> Arc<Auth> {
        Arc::new(Auth { client_id: String::new(), tok: Mutex::new(Tok { access: String::new(), refresh: String::new(), expires: Instant::now() }) })
    }

    pub fn connected(&self) -> bool {
        !self.client_id.is_empty()
    }

    /// A valid access token, refreshed when close to expiry.
    pub fn token(&self) -> Result<String, String> {
        if !self.connected() {
            return Err("Spotify is not connected".into());
        }
        let mut tok = self.tok.lock().unwrap();
        if tok.expires > Instant::now() + Duration::from_secs(60) {
            return Ok(tok.access.clone());
        }
        let _exchanging = EXCHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let t = client(&self.client_id, false)?
            .refresh_token(&tok.refresh)
            .map_err(|e| crate::said::with_details("Couldn't renew your Spotify sign-in. Check your internet connection; if it keeps happening, sign in again from the account menu.", e))?;
        let old = tok.refresh.clone();
        *tok = Self::store(t, &old);
        Ok(tok.access.clone())
    }
}

#[cfg(test)]
mod scope_tests {
    /// Nothing asked of Spotify changes the account or asks for PII: exact allowlist only.
    #[test]
    fn only_reading_and_playing_is_asked_for() {
        assert_eq!(
            super::SCOPES,
            &[
                "streaming",
                "user-read-private",
                "playlist-read-private",
                "playlist-read-collaborative",
                "user-library-read",
                "user-read-recently-played",
                "user-top-read",
                "user-follow-read",
                "user-read-playback-state",
            ],
        );
    }
}
