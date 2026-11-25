//! The one web client noobify asks the open web through (covers, the catalogue,
//! lyrics, MusicBrainz, Discogs, Last.fm). ureq waits for ever unless told otherwise,
//! and a server that takes a request and never answers would hold whatever waits on it
//! for the rest of the session: a cover worker that stops drawing covers, a search
//! whose spinner never ends. Every request here gives up in time instead.

use std::sync::OnceLock;
use std::time::Duration;

/// How long a connection may take to open.
const CONNECT: Duration = Duration::from_secs(8);
/// How long a whole request may take, answer included. Everything asked this way is a
/// small answer or a cover image, which a working server sends well within this.
const WHOLE: Duration = Duration::from_secs(20);

/// The shared client. One agent also means one pool of open connections, so asking
/// the same site twice doesn't connect twice.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| ureq::Agent::config_builder().timeout_connect(Some(CONNECT)).timeout_global(Some(WHOLE)).build().into())
}

pub fn get(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    agent().get(url)
}

pub fn post(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    agent().post(url)
}
