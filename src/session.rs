//! The session with Spotify as its own player would have it: what gives an artist's
//! most played songs, radio and the like, which the Web API keeps from other apps.
//! It connects with the token of the Spotify sign-in and remembers itself, sealed with
//! the other sign-ins (see `secrets`), rather than in librespot's own plain file.

use crate::config;
use librespot_core::{Session, SessionConfig, authentication::Credentials};
use librespot_protocol::authentication::AuthenticationType;

/// Forgets the remembered playback approval.
pub fn forget() {
    config::update(|c| c.spotify_session.clear());
    // (librespot's own, from before; moved over by `secrets` once sealed.)
    let _ = std::fs::remove_dir_all(config::dir().join("session"));
}

/// What the session remembered of itself the last time it connected.
fn saved() -> Option<Credentials> {
    let json = config::load().spotify_session;
    (!json.is_empty()).then(|| serde_json::from_str(&json).ok()).flatten()
}

/// Remembers how the session connected, for the next time: what Spotify gave it to
/// connect with again, as librespot would have kept it.
fn remember(session: &Session, before: Option<&Credentials>) {
    let now = Credentials { username: Some(session.username()), auth_type: AuthenticationType::AUTHENTICATION_STORED_SPOTIFY_CREDENTIALS, auth_data: session.auth_data() };
    if now.auth_data.is_empty() || before == Some(&now) {
        return;
    }
    if let Ok(json) = serde_json::to_string(&now) {
        config::update(|c| c.spotify_session = json);
    }
}

/// Connects: with what was remembered from the last time, or else with `token`, the
/// token of the Spotify sign-in, which is all the session needs.
pub async fn open(token: Result<String, String>) -> Result<Session, String> {
    let saved = saved();
    if let Some(saved) = &saved {
        let session = Session::new(SessionConfig::default(), None);
        if session.connect(saved.clone(), false).await.is_ok() {
            remember(&session, Some(saved));
            return Ok(session);
        }
    }
    let session = Session::new(SessionConfig::default(), None);
    session.connect(Credentials::with_access_token(token?), false).await.map_err(|e| format!("Could not connect to Spotify: {e}"))?;
    remember(&session, saved.as_ref());
    Ok(session)
}
