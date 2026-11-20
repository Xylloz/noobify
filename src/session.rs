//! The streaming session. Spotify only lets its own player identity stream audio and
//! use the radio service, so this signs in separately from the Web API (which uses
//! the user's own developer app). The approval is remembered on disk afterwards.

use crate::config;
use librespot_core::{Session, SessionConfig, authentication::Credentials, cache::Cache};
use librespot_oauth::OAuthClientBuilder;
use std::path::PathBuf;

const REDIRECT_URI: &str = "http://127.0.0.1:5588/login";
const SCOPES: &[&str] = &["streaming", "user-read-playback-state", "user-modify-playback-state", "user-read-currently-playing"];

fn cache() -> Result<Cache, String> {
    Cache::new(Some(config::dir().join("session")), None::<PathBuf>, None, None).map_err(|e| e.to_string())
}

/// Forgets the remembered playback approval.
pub fn forget() {
    let _ = std::fs::remove_dir_all(config::dir().join("session"));
}

/// Connects, reusing the remembered approval when there is one, then `signed_in`: the
/// token of a sign-in made as Spotify's own player, which is as good as an approval.
/// (Asking in the browser again for the same player is what Spotify answers with its
/// "Something went wrong" page.) `asking` is called just before the browser is opened
/// for a fresh approval, which only a sign-in through one's own developer app needs.
pub async fn open(asking: impl Fn(), signed_in: Option<String>) -> Result<Session, String> {
    let cache = cache()?;
    if let Some(saved) = cache.credentials() {
        let session = Session::new(SessionConfig::default(), Some(cache.clone()));
        if session.connect(saved, true).await.is_ok() {
            return Ok(session);
        }
    }
    if let Some(token) = signed_in {
        let session = Session::new(SessionConfig::default(), Some(cache.clone()));
        if session.connect(Credentials::with_access_token(token), true).await.is_ok() {
            return Ok(session);
        }
    }
    asking();
    let client_id = SessionConfig::default().client_id;
    let token = tokio::task::spawn_blocking(move || {
        OAuthClientBuilder::new(&client_id, REDIRECT_URI, SCOPES.to_vec())
            .open_in_browser()
            .with_custom_message("<h2>Noobify can now play music.</h2>You can close this tab.")
            .build()
            .and_then(|c| c.get_access_token())
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;
    let session = Session::new(SessionConfig::default(), Some(cache));
    session
        .connect(Credentials::with_access_token(token.access_token), true)
        .await
        .map_err(|e| format!("Could not connect to Spotify: {e}"))?;
    Ok(session)
}
