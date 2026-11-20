//! The session with Spotify as its own player would have it: what gives an artist's
//! most played songs, radio and the like, which the Web API keeps from other apps.
//! It connects with the token of the Spotify sign-in and remembers itself on disk.

use crate::config;
use librespot_core::{Session, SessionConfig, authentication::Credentials, cache::Cache};
use std::path::PathBuf;

fn cache() -> Result<Cache, String> {
    Cache::new(Some(config::dir().join("session")), None::<PathBuf>, None, None).map_err(|e| e.to_string())
}

/// Forgets the remembered playback approval.
pub fn forget() {
    let _ = std::fs::remove_dir_all(config::dir().join("session"));
}

/// Connects: with what was remembered from the last time, or else with `token`, the
/// token of the Spotify sign-in, which is all the session needs.
pub async fn open(token: Result<String, String>) -> Result<Session, String> {
    let cache = cache()?;
    if let Some(saved) = cache.credentials() {
        let session = Session::new(SessionConfig::default(), Some(cache.clone()));
        if session.connect(saved, true).await.is_ok() {
            return Ok(session);
        }
    }
    let session = Session::new(SessionConfig::default(), Some(cache));
    session.connect(Credentials::with_access_token(token?), true).await.map_err(|e| format!("Could not connect to Spotify: {e}"))?;
    Ok(session)
}
