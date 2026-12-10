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

/// Connects the `saved` way if there is one, else (or that way refused) the `token`
/// way, each given up after `wait`; with what connected, whether it was the saved way.
/// The saved way *not answering* in time is Spotify not answering: the token way would
/// only wait as long again on the same silence, so it isn't tried, and this fails at
/// once. The saved way *refused*, or failing for a reason of its own (what was
/// remembered is stale), still leaves the token, which is asked for only then.
async fn connect_by<T, A, B>(wait: std::time::Duration, saved: Option<A>, token: impl FnOnce() -> B) -> Result<(T, bool), String>
where
    A: std::future::Future<Output = Result<T, String>>,
    B: std::future::Future<Output = Result<T, String>>,
{
    let silent = || format!("Could not connect to Spotify: Spotify didn't answer within {} seconds", wait.as_secs());
    if let Some(saved) = saved {
        match tokio::time::timeout(wait, saved).await {
            Ok(Ok(connected)) => return Ok((connected, true)),
            Ok(Err(_)) => {}
            Err(_) => return Err(silent()),
        }
    }
    match tokio::time::timeout(wait, token()).await {
        Ok(done) => done.map(|connected| (connected, false)),
        Err(_) => Err(silent()),
    }
}

pub async fn open(token: Result<String, String>) -> Result<Session, String> {
    // (Not while offline, or from a sealed run: librespot connects on its own, past
    // `http`, so it asks here first.)
    if !crate::net::allows("spotify.com") {
        return Err(crate::net::OFFLINE.into());
    }
    let saved = saved();
    let by_saved = saved.clone().map(|saved| async move {
        let session = Session::new(SessionConfig::default(), None);
        session.connect(saved, false).await.map(|_| session).map_err(|e| e.to_string())
    });
    let by_token = || async move {
        let session = Session::new(SessionConfig::default(), None);
        session.connect(Credentials::with_access_token(token?), false).await.map(|_| session).map_err(|e| format!("Could not connect to Spotify: {e}"))
    };
    let (session, _) = connect_by(CONNECT_WAIT, by_saved, by_token).await?;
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
        type Way = std::pin::Pin<Box<dyn std::future::Future<Output = Result<u8, String>>>>;
        let none = || None::<Way>;
        let silent = Err("Could not connect to Spotify: Spotify didn't answer within 0 seconds".to_owned());
        let hung = rt.block_on(connect_by(wait, none(), || std::future::pending::<Result<u8, String>>()));
        assert_eq!(hung, silent);
        assert_eq!(rt.block_on(connect_by(wait, none(), || async { Ok::<u8, String>(7) })), Ok((7, false)));
        assert_eq!(rt.block_on(connect_by(wait, none(), || async { Err::<u8, _>("refused".to_owned()) })), Err("refused".to_owned()));
        assert!(CONNECT_WAIT.as_secs() >= 6 * 2 * 2, "six access points, two tries of a few seconds each");
    }

    /// What was remembered not answering in time is Spotify not answering: the token
    /// isn't then waited on as long again. What was remembered refused (stale) still
    /// leaves the token.
    #[test]
    fn a_saved_sign_in_that_times_out_skips_the_token_and_one_refused_tries_it() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
        let wait = std::time::Duration::from_millis(50);
        type Way = std::pin::Pin<Box<dyn std::future::Future<Output = Result<u8, String>>>>;
        let asked = std::cell::Cell::new(0);
        let token = || {
            asked.set(asked.get() + 1);
            async { Ok::<u8, String>(2) }
        };
        // Timed out: the token is never asked, and it fails at once.
        let silent: Way = Box::pin(std::future::pending());
        let began = std::time::Instant::now();
        let said = rt.block_on(connect_by(wait, Some(silent), token));
        assert_eq!(said, Err("Could not connect to Spotify: Spotify didn't answer within 0 seconds".to_owned()));
        assert_eq!(asked.get(), 0, "the token was tried after the saved sign-in timed out");
        assert!(began.elapsed() < wait * 2 + std::time::Duration::from_secs(2));
        // Refused: the token is tried, and connects.
        let refused: Way = Box::pin(async { Err("Bad credentials".to_owned()) });
        assert_eq!(rt.block_on(connect_by(wait, Some(refused), token)), Ok((2, false)));
        assert_eq!(asked.get(), 1);
        // Connected the saved way: the token isn't asked for.
        let fine: Way = Box::pin(async { Ok(1) });
        assert_eq!(rt.block_on(connect_by(wait, Some(fine), token)), Ok((1, true)));
        assert_eq!(asked.get(), 1);
    }
}
