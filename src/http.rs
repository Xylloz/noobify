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
pub(crate) const CONNECT: Duration = Duration::from_secs(8);
/// How long a whole request may take, answer included. Everything asked this way is a
/// small answer or a cover image, which a working server sends well within this.
const WHOLE: Duration = Duration::from_secs(20);

/// The shared client. One agent also means one pool of open connections, so asking
/// the same site twice doesn't connect twice.
pub fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| agent_with(ureq::Agent::config_builder().timeout_connect(Some(CONNECT)).timeout_global(Some(WHOLE))))
}

/// A client of these settings. Every client is made here, for how it looks names up
/// (see `Lookup`) and for what it may ask while offline (see `Gate`).
pub fn agent_with(config: ureq::config::ConfigBuilder<ureq::typestate::AgentScope>) -> ureq::Agent {
    ureq::Agent::with_parts(config.middleware(Gate).build(), Watch(DefaultConnector::new()), Lookup { probe: false })
}

/// Every request to the internet passes here, one over a connection kept open from
/// before as much as one that opens a new one: while `net` says nothing goes out
/// (offline, working offline, a sealed test run), a site other than this PC's own is
/// refused at once, unasked (see `offline`). (Kept at the lookup alone, a connection
/// still open from just before "Work offline" was turned on carried requests on.)
struct Gate;

impl ureq::middleware::Middleware for Gate {
    fn handle(&self, request: ureq::http::Request<ureq::SendBody>, next: ureq::middleware::MiddlewareNext) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
        if !crate::net::allows(request.uri().host().unwrap_or_default()) {
            return Err(offline());
        }
        next.handle(request)
    }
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

/// Who noobify says it is to every site it asks: its name, its version, and where to
/// find it (MusicBrainz asks for a way to reach whoever made a client; the relay reads
/// the version from it, see relay/src/stats.js `versionFrom`).
pub const USER_AGENT: &str = concat!("noobify/", env!("NOOBIFY_VERSION"), " ( https://noobify.xyz )");

/// `text` made safe to put in an address's path or query (RFC 3986): letters, digits
/// and `-` `_` `.` `~` as they are, every other byte of its UTF-8 as `%XX`.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn get(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    agent().get(url)
}

pub fn post(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    agent().post(url)
}

pub fn put(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithBody> {
    agent().put(url)
}

pub fn delete(url: &str) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    agent().delete(url)
}

/// Finds a site's addresses as ureq itself does, giving up when the request's time is
/// up, but on a kept thread (see `pool`): ureq's own starts a new thread for every
/// lookup with a time limit, which every request here has, and each thread that comes
/// and goes leaves memory behind.
///
/// Being offline is kept to here too (see `Gate`): a site other than this PC's own is
/// refused at once while `net` says nothing goes out, a redirect's next hop included.
#[derive(Debug)]
struct Lookup {
    /// `net`'s own check, the one request that goes while offline.
    probe: bool,
}

/// What a request refused while offline fails with.
pub fn offline() -> ureq::Error {
    ureq::Error::Io(std::io::Error::new(std::io::ErrorKind::NotConnected, crate::net::OFFLINE))
}

impl Resolver for Lookup {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let bad = || ureq::Error::BadUri(uri.to_string());
        let addr = DefaultResolver::host_and_port(uri.scheme().ok_or_else(bad)?, uri.authority().ok_or_else(bad)?).ok_or_else(bad)?;
        let host = uri.host().unwrap_or_default().to_owned();
        // (Asked again here, for a redirect's next hop as much as the first.)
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
    #[test]
    fn text_is_encoded_as_rfc_3986_says() {
        assert_eq!(super::encode("AZaz09-_.~"), "AZaz09-_.~");
        assert_eq!(super::encode("Childish Gambino & co/x?y=z#1+%"), "Childish%20Gambino%20%26%20co%2Fx%3Fy%3Dz%231%2B%25");
        assert_eq!(super::encode("Beyonc\u{e9} \u{5b87}\u{591a}\u{7530}"), "Beyonc%C3%A9%20%E5%AE%87%E5%A4%9A%E7%94%B0");
        assert_eq!(super::encode(""), "");
    }

    #[test]
    fn noobify_names_itself_with_its_version_and_where_to_find_it() {
        let version = super::USER_AGENT.strip_prefix("noobify/").and_then(|v| v.strip_suffix(" ( https://noobify.xyz )")).unwrap();
        assert_eq!(version, crate::update::CURRENT);
    }

    use super::*;

    /// A request over a connection kept open from before is refused while this thread
    /// is offline as much as one over a new one: the gate is passed by every request,
    /// not only those that look a name up.
    #[test]
    fn a_kept_connection_carries_nothing_while_offline() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let served = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = served.clone();
        std::thread::spawn(move || {
            for stream in server.incoming().take(1) {
                let mut stream = stream.unwrap();
                let mut buf = [0u8; 2048];
                // (One connection, kept open: every request on it is answered.)
                while let Ok(n) = stream.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok");
                }
            }
        });
        let agent = agent_with(ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))));
        // "localhost" stands in for a site: this PC's own addresses always pass, so the
        // gate is asked about a name `net` refuses below.
        let url = format!("http://localhost:{port}/");
        assert_eq!(agent.get(&url).call().unwrap().body_mut().read_to_string().unwrap(), "ok");
        assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), 1);
        crate::net::offline_here();
        crate::net::refuse_loopback_here();
        let refused = agent.get(&url).call();
        assert!(matches!(&refused, Err(ureq::Error::Io(e)) if e.to_string().contains(crate::net::OFFLINE)), "{refused:?}");
        assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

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
