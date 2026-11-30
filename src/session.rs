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
/// How long one way of connecting may take. librespot bounds reaching Spotify's access
/// point (5 seconds a try), but not finding one (`apresolve`, over HTTP) nor waiting
/// for its welcome once reached: a point that takes the connection and never answers
/// held `open` for good, and with it the player, which does one thing at a time (no
/// Play, Pause or YouTube song after it). Six points tried, twice each, fit in this.
const CONNECT_WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// `connecting`, given up after `wait`.
async fn within<T, E: std::fmt::Display>(wait: std::time::Duration, connecting: impl std::future::Future<Output = Result<T, E>>) -> Result<T, String> {
    match tokio::time::timeout(wait, connecting).await {
        Ok(done) => done.map_err(|e| e.to_string()),
        Err(_) => Err(format!("Spotify didn't answer within {} seconds", wait.as_secs())),
    }
}

pub async fn open(token: Result<String, String>) -> Result<Session, String> {
    let saved = saved();
    if let Some(saved) = &saved {
        let session = Session::new(SessionConfig::default(), None);
        if within(CONNECT_WAIT, session.connect(saved.clone(), false)).await.is_ok() {
            remember(&session, Some(saved));
            return Ok(session);
        }
    }
    let session = Session::new(SessionConfig::default(), None);
    within(CONNECT_WAIT, session.connect(Credentials::with_access_token(token?), false)).await.map_err(|e| format!("Could not connect to Spotify: {e}"))?;
    remember(&session, saved.as_ref());
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connection that never answers is given up, and says so; one that answers in
    /// time is taken as it is, its failure as it was said.
    #[test]
    fn a_connection_that_never_answers_is_given_up() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let wait = std::time::Duration::from_millis(50);
        let hung = rt.block_on(within(wait, std::future::pending::<Result<(), String>>()));
        assert_eq!(hung, Err("Spotify didn't answer within 0 seconds".to_owned()));
        assert_eq!(rt.block_on(within(wait, async { Ok::<_, String>(7) })), Ok(7));
        assert_eq!(rt.block_on(within(wait, async { Err::<(), _>("refused") })), Err("refused".to_owned()));
        assert!(CONNECT_WAIT.as_secs() >= 6 * 2 * 2, "six access points, two tries of a few seconds each");
    }
}
