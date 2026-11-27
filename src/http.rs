//! The one web client noobify asks the open web through (covers, the catalogue,
//! lyrics, MusicBrainz, Discogs, Last.fm). ureq waits for ever unless told otherwise,
//! and a server that takes a request and never answers would hold whatever waits on it
//! for the rest of the session: a cover worker that stops drawing covers, a search
//! whose spinner never ends. Every request here gives up in time instead.

use std::net::ToSocketAddrs;
use std::sync::OnceLock;
use std::time::Duration;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout, Transport};

/// How long a connection may take to open.
const CONNECT: Duration = Duration::from_secs(8);
/// How long a whole request may take, answer included. Everything asked this way is a
/// small answer or a cover image, which a working server sends well within this.
const WHOLE: Duration = Duration::from_secs(20);

/// The shared client. One agent also means one pool of open connections, so asking
/// the same site twice doesn't connect twice.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| agent_with(ureq::Agent::config_builder().timeout_connect(Some(CONNECT)).timeout_global(Some(WHOLE)).build()))
}

/// A client of these settings. Every client is made here, for how it looks names up
/// (see `Lookup`).
pub fn agent_with(config: ureq::config::Config) -> ureq::Agent {
    ureq::Agent::with_parts(config, Watch(DefaultConnector::new()), Lookup { probe: false })
}

/// The one client that asks while offline: `net`'s own check of whether the internet
/// is back (Windows' test page, nothing else). What it finds is `net`'s to judge, so it
/// tells nothing on the way.
pub fn probe_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder().max_redirects(0).http_status_as_error(false).timeout_connect(Some(CONNECT)).timeout_global(Some(Duration::from_secs(10))).build();
    ureq::Agent::with_parts(config, DefaultConnector::new(), Lookup { probe: true })
}

/// Connects as ureq does, telling `net` what each connection found: a site reached, or
/// the internet not (see `net::ureq_failure`).
#[derive(Debug)]
struct Watch(DefaultConnector);

impl Connector<()> for Watch {
    type Out = Box<dyn Transport>;

    fn connect(&self, details: &ConnectionDetails, chained: Option<()>) -> Result<Option<Self::Out>, ureq::Error> {
        let made = self.0.connect(details, chained);
        let host = details.uri.host().unwrap_or_default();
        match &made {
            Ok(Some(_)) => crate::net::reached(host),
            Err(e) => {
                if let Some(how) = crate::net::ureq_failure(e) {
                    crate::net::failed(host, how);
                }
            }
            Ok(None) => {}
        }
        made
    }
}

pub fn get(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    agent().get(url)
}

pub fn post(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    agent().post(url)
}

/// Finds a site's addresses as ureq itself does, giving up when the request's time is
/// up, but on a kept thread (see `pool`): ureq's own starts a new thread for every
/// lookup with a time limit, which every request here has, and each thread that comes
/// and goes leaves memory behind.
///
/// Every request to the internet starts here, so here is where being offline is kept
/// to: while `net` says nothing goes out (offline, working offline, a sealed test run),
/// a site other than this PC's own is refused at once, unasked (see `offline`).
#[derive(Debug)]
struct Lookup {
    /// `net`'s own check, the one request that goes while offline.
    probe: bool,
}

/// What a request refused while offline fails with.
pub fn offline() -> ureq::Error {
    ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::NotConnected, crate::net::OFFLINE))
}

/// Whether a request failed because it was refused while offline (see `Lookup`).
pub fn was_offline(e: &ureq::Error) -> bool {
    matches!(e, ureq::Error::Io(e) if e.kind() == std::io::ErrorKind::NotConnected && e.to_string() == crate::net::OFFLINE)
}

impl Resolver for Lookup {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let bad = || ureq::Error::BadUri(uri.to_string());
        let addr = DefaultResolver::host_and_port(uri.scheme().ok_or_else(bad)?, uri.authority().ok_or_else(bad)?).ok_or_else(bad)?;
        let host = uri.host().unwrap_or_default().to_owned();
        if !self.probe && !crate::net::allows(&host) {
            return Err(offline());
        }
        let found = match self.look_up(addr, timeout) {
            Ok(found) => found,
            Err(e) => {
                // (A lookup that failed is the first sign of a PC gone offline.)
                if let (false, Some(how)) = (self.probe, crate::net::ureq_failure(&e)) {
                    crate::net::failed(&host, how);
                }
                return Err(e);
            }
        };
        let mut out = self.empty();
        for addr in config.ip_family().keep_wanted(found.into_iter()).take(16) {
            out.push(addr);
        }
        if out.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(out) }
    }
}

impl Lookup {
    fn look_up(&self, addr: String, timeout: NextTimeout) -> Result<Vec<std::net::SocketAddr>, ureq::Error> {
        Ok(if timeout.after.is_not_happening() {
            addr.to_socket_addrs()?.collect()
        } else {
            let (tx, rx) = std::sync::mpsc::sync_channel(1);
            crate::pool::spawn(move || tx.send(addr.to_socket_addrs().map(Iterator::collect)).ok());
            match rx.recv_timeout(*timeout.after) {
                Ok(found) => found?,
                Err(_) => return Err(ureq::Error::Timeout(timeout.reason)),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Names looked up again and again, as every request does: found as ureq finds
    /// them, without a new thread each time.
    #[test]
    fn lookups_run_on_kept_threads() {
        let uri: ureq::http::Uri = "http://localhost:9/".parse().unwrap();
        let timeout = NextTimeout { after: ureq::unversioned::transport::time::Duration::from_secs(5), reason: ureq::Timeout::Resolve, per_read: None, per_write: None };
        let config = ureq::config::Config::default();
        let found = Lookup { probe: false }.resolve(&uri, &config, timeout).unwrap();
        assert!(!found.is_empty() && found.iter().all(|a| a.port() == 9 && a.ip().is_loopback()));
        let before = crate::pool::made_here();
        for _ in 0..100 {
            Lookup { probe: false }.resolve(&uri, &config, timeout).unwrap();
        }
        // (Only the threads made for these lookups: other tests use the pool meanwhile.
        // A thread may still be on its way back from one as the next starts: the bound
        // leaves room for that.)
        let made = crate::pool::made_here() - before;
        assert!(made < 50, "{made} threads for 100 lookups");
    }
}
