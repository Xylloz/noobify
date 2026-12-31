//! Listens for the phone (see `lan`): only while a phone is linked, which turns it on,
//! and the listener hasn't turned it off in Settings. Each connection has a small thread of its own, at
//! most `Limits::conns` at once and `Limits::sends` of them sending a song; a request
//! must arrive within seconds, a phone that stops reading is cut off, and files go out
//! in pieces. Turned off (or noobify closing), the port is let go of at once, every
//! connection is ended, and the Bonjour announcement is taken back.
//!
//! Only addresses of a home network, Tailscale or this computer itself are answered;
//! anything else is closed unanswered.

use crate::companion_live::{self, Hub};
use crate::lan::{self, Endpoint, Head, Keys, Nonces, Route, Verdict, Want, tailscale};
use crate::lan_index::{self, Library};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the server answers from.
pub trait Source: Send + Sync {
    fn library(&self) -> Arc<Library>;
    fn device_name(&self) -> String;
    /// A file was found not to be the one listed: look at it again.
    fn changed(&self) {}
    /// Whether a file of these content ids is one the app fetched or exported (see
    /// `origin`), asked again before a song is sent.
    fn app_made(&self, ids: &crate::origin::Ids) -> bool;
    /// What the phone hears and steers this noobify by (see `companion_live`), if it may.
    fn companion(&self) -> Option<Arc<Hub>> {
        None
    }
}

/// The server's fixed limits.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Connections at once.
    pub conns: usize,
    /// Connections at once from one address (the phone needs at most 3 for songs and
    /// 1 for another request).
    pub per_address: usize,
    /// Songs being sent at once.
    pub sends: usize,
    /// The most a request's line and headers may be.
    pub head_bytes: usize,
    /// How long a request may take to arrive.
    pub head_time: Duration,
    /// The most nonces remembered.
    pub nonces: usize,
    /// How long a phone may take nothing before it is cut off.
    pub idle: Duration,
    /// How much of a file is sent at a time.
    pub piece: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { conns: 8, per_address: 4, sends: 3, head_bytes: 8 * 1024, head_time: Duration::from_secs(10), nonces: lan::NONCES, idle: Duration::from_secs(30), piece: 64 * 1024 }
    }
}

struct Shared {
    keys: Keys,
    nonces: Mutex<Nonces>,
    source: Arc<dyn Source>,
    limits: Limits,
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    stop: AtomicBool,
    open: Mutex<HashMap<u64, TcpStream>>,
    next: AtomicU64,
    active: AtomicUsize,
    /// Connections open now, by the address they are from.
    from: Mutex<HashMap<IpAddr, usize>>,
    sending: AtomicUsize,
    /// Songs being sent just now, for Settings to say so.
    copying: AtomicUsize,
    /// Companion connections open, which count towards none of the limits above (the
    /// contract of the song copy promises the phone those).
    companions: AtomicUsize,
}

/// Companion connections at once: the phone's, and one more as it comes back before the
/// old one is found dead.
const COMPANIONS: usize = 3;

/// A running server; stopped when dropped.
pub struct Server {
    shared: Arc<Shared>,
    port: u16,
    accept: Option<std::thread::JoinHandle<()>>,
}

/// Whether a phone at `peer` is answered, on a connection whose own end is `local`:
/// this computer, a home network (the private ranges and link-local addresses), or
/// Tailscale (100.64.0.0/10) when the own end is on Tailscale too (the same range is
/// also used by internet providers, where it is no home network).
pub fn answered(peer: IpAddr, local: Option<IpAddr>) -> bool {
    let v4 = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => Some(v4),
        IpAddr::V6(v6) => v6.to_ipv4_mapped(),
    };
    match v4(peer) {
        Some(p) => p.is_loopback() || p.is_private() || p.is_link_local() || (tailscale(p) && local.and_then(v4).is_some_and(tailscale)),
        None => peer.is_loopback(),
    }
}

impl Server {
    /// Listens at `addr` (port 0: any free one) for requests signed with `keys`.
    pub fn start(addr: SocketAddr, keys: Keys, source: Arc<dyn Source>, limits: Limits, clock: Box<dyn Fn() -> u64 + Send + Sync>) -> std::io::Result<Self> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared { keys, nonces: Mutex::new(Nonces::new(limits.nonces)), source, limits, clock, stop: AtomicBool::new(false), open: Mutex::new(HashMap::new()), next: AtomicU64::new(0), active: AtomicUsize::new(0), from: Mutex::new(HashMap::new()), sending: AtomicUsize::new(0), copying: AtomicUsize::new(0), companions: AtomicUsize::new(0) });
        let s = shared.clone();
        let accept = std::thread::Builder::new().name("lan-accept".into()).spawn(move || accept_loop(listener, s))?;
        Ok(Self { shared, port, accept: Some(accept) })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// How many songs are being sent now.
    #[cfg(test)]
    pub fn copying(&self) -> usize {
        self.shared.copying.load(Ordering::Relaxed)
    }

    /// How many connections are open now.
    #[cfg(test)]
    pub fn connections(&self) -> usize {
        self.shared.active.load(Ordering::Relaxed)
    }

    /// Stops: the port is let go of, and every connection is ended, before it returns.
    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.accept.take() {
            let _ = t.join();
        }
        // (A phone listening is told that this stops, by a close of its own: its thread
        // looks at `stop` four times a second. One that takes nothing is not waited for.)
        let until = Instant::now() + Duration::from_millis(400);
        while self.shared.companions.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        for (_, s) in crate::lock(&self.shared.open).drain() {
            let _ = s.shutdown(Shutdown::Both);
        }
        // (Each connection's thread sees its socket shut and ends at once.)
        let until = Instant::now() + Duration::from_secs(2);
        while self.shared.active.load(Ordering::SeqCst) + self.shared.companions.load(Ordering::SeqCst) > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if self.accept.is_some() {
            self.halt();
        }
    }
}

fn accept_loop(listener: TcpListener, shared: Arc<Shared>) {
    while !shared.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, peer)) => take(stream, peer, &shared),
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    // (The listener is dropped here: the port is free when `halt` returns.)
}

/// A place among the connections, given back however the connection ends.
struct Slot<'a>(&'a Shared, IpAddr);

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        let mut from = crate::lock(&self.0.from);
        if let Some(n) = from.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                from.remove(&self.1);
            }
        }
        self.0.active.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A companion's place, given back however its connection ends.
struct Companion<'a>(&'a Shared);

impl Drop for Companion<'_> {
    fn drop(&mut self) {
        self.0.companions.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A place for a connection from `ip`, when there is room: in all, and from it.
fn admit(shared: &Shared, ip: IpAddr) -> bool {
    let mut from = crate::lock(&shared.from);
    let mine = from.get(&ip).copied().unwrap_or(0);
    if shared.active.load(Ordering::SeqCst) >= shared.limits.conns || mine >= shared.limits.per_address {
        return false;
    }
    from.insert(ip, mine + 1);
    shared.active.fetch_add(1, Ordering::SeqCst);
    true
}

/// 503 `busy`, written once without waiting (it fits in any socket's buffer; a phone
/// that takes nothing gets nothing), and closed: the accepting thread never waits on it.
fn busy_now(stream: &TcpStream) {
    let mut out = head_bytes(503, &[("Retry-After", "2".into()), ("Content-Type", "application/json".into())], lan::BUSY_BODY.len() as u64);
    out.extend_from_slice(lan::BUSY_BODY);
    let _ = stream.set_nonblocking(true);
    let _ = (&*stream).write(&out);
    let _ = stream.shutdown(Shutdown::Both);
}

fn take(stream: TcpStream, peer: SocketAddr, shared: &Arc<Shared>) {
    if !answered(peer.ip(), stream.local_addr().ok().map(|a| a.ip())) {
        return;
    }
    if !admit(shared, peer.ip()) {
        busy_now(&stream);
        return;
    }
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(shared.limits.idle));
    let id = shared.next.fetch_add(1, Ordering::SeqCst);
    if let Ok(clone) = stream.try_clone() {
        crate::lock(&shared.open).insert(id, clone);
    }
    let s = shared.clone();
    let ip = peer.ip();
    let started = std::thread::Builder::new().name("lan-conn".into()).spawn(move || {
        let slot = Slot(&s, ip);
        let companion = serve(&stream, &s);
        drop(slot);
        if let Some((hub, nonce)) = companion {
            let _open = Companion(&s);
            companion_live::run(&stream, &hub, nonce, &s.stop);
        }
        let _ = stream.shutdown(Shutdown::Both);
        crate::lock(&s.open).remove(&id);
    });
    if started.is_err() {
        crate::lock(&shared.open).remove(&id);
        drop(Slot(shared, peer.ip()));
    }
}

/// The request's head, read within the time and size allowed; None otherwise.
fn read_head(mut stream: &TcpStream, limits: &Limits, stop: &AtomicBool) -> Option<Vec<u8>> {
    let until = Instant::now() + limits.head_time;
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            buf.truncate(end + 4);
            return Some(buf);
        }
        let left = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero())?;
        if buf.len() >= limits.head_bytes || stop.load(Ordering::Relaxed) {
            return None;
        }
        stream.set_read_timeout(Some(left)).ok()?;
        let room = (limits.head_bytes - buf.len()).min(chunk.len());
        match stream.read(&mut chunk[..room]) {
            Ok(0) | Err(_) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        206 => "Partial Content",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        416 => "Range Not Satisfiable",
        426 => "Upgrade Required",
        503 => "Service Unavailable",
        _ => "",
    }
}

/// An answer's status line and headers, for a body of `len` bytes.
fn head_bytes(status: u16, headers: &[(&str, String)], len: u64) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} {}\r\nContent-Length: {len}\r\nCache-Control: no-store\r\nConnection: close\r\n", reason(status));
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.into_bytes()
}

/// Writes a whole answer; `proof` is the request's nonce and the keys, when proven.
fn reply(mut stream: &TcpStream, status: u16, headers: &[(&str, String)], body: &[u8], proof: Option<(&Keys, &str)>) -> std::io::Result<()> {
    let mut all: Vec<(&str, String)> = headers.to_vec();
    if body.first().is_some_and(|&b| b == b'{') {
        all.push(("Content-Type", "application/json".into()));
    }
    if let Some((keys, nonce)) = proof {
        all.push(("X-Noobify-Proof", keys.proof(nonce, status, body)));
    }
    let mut out = head_bytes(status, &all, body.len() as u64);
    out.extend_from_slice(body);
    stream.write_all(&out)?;
    stream.flush()
}

/// Answers one request. One that made the connection a companion's is given back, with
/// the phone's nonce: it goes on as that, once its place among the requests is free.
fn serve(stream: &TcpStream, shared: &Shared) -> Option<(Arc<Hub>, [u8; 16])> {
    let head = lan::parse_head(&read_head(stream, &shared.limits, &shared.stop)?)?;
    let now = (shared.clock)();
    let keys = &shared.keys;
    let nonce = match lan::check(keys, &shared.nonces, &head, now) {
        Verdict::Pass(nonce) => nonce,
        Verdict::Clock(nonce) => {
            let _ = reply(stream, 401, &[], &lan::clock_body(now), Some((keys, &nonce)));
            return None;
        }
        Verdict::Auth => {
            let _ = reply(stream, 401, &[], lan::AUTH_BODY, None);
            return None;
        }
        Verdict::Busy(nonce) => {
            let _ = reply(stream, 503, &[("Retry-After", "2".into())], lan::BUSY_BODY, Some((keys, &nonce)));
            return None;
        }
    };
    let proof = Some((keys, nonce.as_str()));
    let route = lan::route(&head.target);
    if route == Route::NotFound {
        let _ = reply(stream, 404, &[], lan::NOT_FOUND_BODY, proof);
        return None;
    }
    if head.method != "GET" {
        let _ = reply(stream, 405, &[("Allow", "GET".into())], lan::METHOD_BODY, proof);
        return None;
    }
    if route == Route::Companion {
        return companion(stream, shared, &head, &nonce);
    }
    let lib = shared.source.library();
    match route {
        Route::Ping => {
            let name: String = shared.source.device_name().chars().filter(|c| !c.is_control()).take(64).collect();
            let body = serde_json::to_vec(&serde_json::json!({"version": 1, "deviceName": name, "trackCount": lib.tracks.len()})).expect("JSON");
            let _ = reply(stream, 200, &[], &body, proof);
        }
        Route::Manifest => {
            let _ = reply(stream, 200, &[], lib.manifest(), proof);
        }
        Route::Art(hash) => match lib.arts.get(&hash).and_then(|p| read_art(p, &lib, &hash)) {
            Some((bytes, kind)) => {
                let _ = reply(stream, 200, &[("Content-Type", kind.into())], &bytes, proof);
            }
            None => {
                let _ = reply(stream, 404, &[], lan::NOT_FOUND_BODY, proof);
            }
        },
        Route::Track(id) => send_track(stream, shared, &head, &lib, &id, &nonce),
        Route::Companion | Route::NotFound => {}
    }
    None
}

/// Makes the connection a companion's: a WebSocket (RFC 6455), when it asks for one.
fn companion(mut stream: &TcpStream, shared: &Shared, head: &Head, nonce: &str) -> Option<(Arc<Hub>, [u8; 16])> {
    let proof = Some((&shared.keys, nonce));
    let Some(hub) = shared.source.companion() else {
        let _ = reply(stream, 404, &[], lan::NOT_FOUND_BODY, proof);
        return None;
    };
    let Some(accept) = companion_live::accepts(head) else {
        let _ = reply(stream, 426, &[("Upgrade", "websocket".into()), ("Sec-WebSocket-Version", "13".into())], lan::UPGRADE_BODY, proof);
        return None;
    };
    let client = lan::unhex::<16>(nonce)?;
    if shared.companions.fetch_add(1, Ordering::SeqCst) >= COMPANIONS {
        shared.companions.fetch_sub(1, Ordering::SeqCst);
        let _ = reply(stream, 503, &[("Retry-After", "2".into())], lan::BUSY_BODY, proof);
        return None;
    }
    let out = format!("HTTP/1.1 101 {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nX-Noobify-Proof: {}\r\n\r\n", reason(101), shared.keys.proof(nonce, 101, b""));
    if stream.write_all(out.as_bytes()).is_err() {
        shared.companions.fetch_sub(1, Ordering::SeqCst);
        return None;
    }
    Some((hub, client))
}

/// A cover's bytes and type, when it is still the one listed.
fn read_art(path: &Path, lib: &Library, hash: &str) -> Option<(Vec<u8>, &'static str)> {
    let (file, meta) = lan_index::open_checked(path, |p| lib.places.allows_cover(p)).ok()?;
    if meta.len() > lan::MOST_ART {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(lan::MOST_ART).read_to_end(&mut bytes).ok()?;
    let kind = lan::image_type(&bytes)?;
    (lan::hex(ring::digest::digest(&ring::digest::SHA256, &bytes).as_ref()) == hash).then_some((bytes, kind))
}

/// A sending slot, given back however the send ends.
struct Sending<'a>(&'a Shared);

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        self.0.sending.fetch_sub(1, Ordering::SeqCst);
        self.0.copying.fetch_sub(1, Ordering::SeqCst);
    }
}

fn send_track(mut stream: &TcpStream, shared: &Shared, head: &Head, lib: &Library, id: &str, nonce: &str) {
    let proof = Some((&shared.keys, nonce));
    let Some(listed) = lib.tracks.get(id) else {
        let _ = reply(stream, 404, &[], lan::NOT_FOUND_BODY, proof);
        return;
    };
    if shared.sending.fetch_add(1, Ordering::SeqCst) >= shared.limits.sends {
        shared.sending.fetch_sub(1, Ordering::SeqCst);
        let _ = reply(stream, 503, &[("Retry-After", "2".into())], lan::BUSY_BODY, proof);
        return;
    }
    shared.copying.fetch_add(1, Ordering::SeqCst);
    let _sending = Sending(shared);
    // (Asked again now, whatever the list said: where it is, and whether the app made it.)
    let opened = lan_index::open_checked(&listed.path, |p| lib.places.allows(p) && !lib.places.in_export(p));
    let Some((mut file, meta)) = opened.ok().filter(|_| !shared.source.app_made(&listed.ids)) else {
        let _ = reply(stream, 404, &[], lan::NOT_FOUND_BODY, proof);
        return;
    };
    let size = meta.len();
    if size != listed.size || lan_index::mtime_ms(&meta) != listed.mtime_ms {
        shared.source.changed();
        let _ = reply(stream, 409, &[], lan::CHANGED_BODY, proof);
        return;
    }
    let etag = lan::etag(&listed.sha256);
    let mime = lan::mime(&listed.ext).unwrap_or("audio/mpeg");
    let common = [("ETag", etag.clone()), ("Accept-Ranges", "bytes".to_owned()), ("Content-Type", mime.to_owned())];
    let (status, start, len, headers) = match lan::want(head.one("range"), head.one("if-range"), &etag, size) {
        Want::Whole => (200, 0, size, common.to_vec()),
        Want::Part(a, b) => {
            let mut h = common.to_vec();
            h.push(("Content-Range", format!("bytes {a}-{b}/{size}")));
            (206, a, b - a + 1, h)
        }
        Want::Unsatisfiable => {
            let _ = reply(stream, 416, &[("Content-Range", format!("bytes */{size}"))], b"", proof);
            return;
        }
    };
    if file.seek(SeekFrom::Start(start)).is_err() || stream.write_all(&head_bytes(status, &headers, len)).is_err() {
        return;
    }
    let mut left = len;
    let mut buf = vec![0u8; shared.limits.piece];
    while left > 0 {
        if shared.stop.load(Ordering::Relaxed) {
            return;
        }
        let want = (buf.len() as u64).min(left) as usize;
        let n = match file.read(&mut buf[..want]) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        // (A phone that takes nothing for `idle` fails this write, and is cut off.)
        if stream.write_all(&buf[..n]).is_err() {
            return;
        }
        left -= n as u64;
    }
    let _ = stream.flush();
}

// ---- Turned on and off from Settings.

/// This computer's own name, for the signed ping (never announced).
pub fn device_name() -> String {
    #[cfg(windows)]
    {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        // SAFETY: gethostname writes at most `buf.len()` bytes into `buf`.
        if unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len()) } != 0 {
            return String::new();
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        let name = String::from_utf8_lossy(&buf[..end]).into_owned();
        name.strip_suffix(".local").map(str::to_owned).unwrap_or(name)
    }
}

struct Live(Arc<Hub>);

impl Source for Live {
    fn companion(&self) -> Option<Arc<Hub>> {
        Some(self.0.clone())
    }
    fn library(&self) -> Arc<Library> {
        lan_index::current()
    }
    fn device_name(&self) -> String {
        device_name()
    }
    fn changed(&self) {
        lan_index::look_again();
    }
    fn app_made(&self, ids: &crate::origin::Ids) -> bool {
        crate::origin::listed(ids)
    }
}

/// This computer's addresses, as Settings shows them and Bonjour announces them.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Addresses {
    /// On home networks, the one the default route goes through first.
    pub home: Vec<Ipv4Addr>,
    pub tailscale: Vec<Ipv4Addr>,
}

impl Addresses {
    /// The addresses Bonjour gives out: the home ones only. Bonjour reaches no further
    /// than the home network, and a phone there that is not on Tailscale can't reach a
    /// 100.x address (the person gives it the Tailscale one, as Settings shows it).
    fn announced(&self) -> Vec<Ipv4Addr> {
        self.home.clone()
    }
}

/// Whether an interface of this name is a virtual one (containers, virtual machines),
/// whose address is no way in from the home network.
fn virtual_nic(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["docker", "veth", "virbr", "vmnet", "vbox", "virtualbox", "vmware", "vethernet", "hyper-v", "wsl", "br-", "lxc", "lxd", "podman", "cni"].iter().any(|v| name.contains(v))
}

/// The addresses, from each interface's name and IPv4 address and the address the
/// default route leaves from.
pub fn sort_addresses(nics: &[(String, Ipv4Addr)], default: Option<Ipv4Addr>) -> Addresses {
    let mut a = Addresses::default();
    for (_, ip) in nics.iter().filter(|(name, _)| !virtual_nic(name)) {
        if tailscale(*ip) {
            a.tailscale.push(*ip);
        } else if ip.is_private() {
            a.home.push(*ip);
        }
    }
    a.home.sort();
    a.home.dedup();
    // (Tailscale's own first, where it goes by its name: an internet provider may give
    // an address of the same range.)
    let named = |ip: &Ipv4Addr| nics.iter().any(|(name, of)| of == ip && name.to_ascii_lowercase().contains("tailscale"));
    a.tailscale.sort_by_key(|ip| (!named(ip), *ip));
    a.tailscale.dedup();
    if let Some(d) = default
        && let Some(at) = a.home.iter().position(|ip| *ip == d)
    {
        let first = a.home.remove(at);
        a.home.insert(0, first);
    }
    a
}

/// The address the default route leaves from: a UDP socket "connected" to an address
/// outside says which, with nothing sent.
fn default_route() -> Option<Ipv4Addr> {
    let s = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    s.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_unspecified() => Some(v4),
        _ => None,
    }
}

fn addresses_now() -> Addresses {
    let nics: Vec<(String, Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| match i.ip() {
            IpAddr::V4(v4) => Some((i.name, v4)),
            IpAddr::V6(_) => None,
        })
        .collect();
    sort_addresses(&nics, default_route())
}

/// What runs while it is on.
struct Running {
    server: Server,
    _indexer: lan_index::Indexer,
    /// Keeps the addresses (and Bonjour's records of them) up to date.
    watch: Option<std::thread::JoinHandle<()>>,
    halt: Arc<AtomicBool>,
    bonjour: Arc<Mutex<Option<(mdns_sd::ServiceDaemon, String)>>>,
}

impl Running {
    fn end(mut self) {
        self.halt.store(true, Ordering::SeqCst);
        if let Some(w) = self.watch.take() {
            let _ = w.join();
        }
        if let Some((daemon, fullname)) = crate::lock(&self.bonjour).take() {
            // (A goodbye, so phones forget it now rather than when it times out.)
            if let Ok(done) = daemon.unregister(&fullname) {
                let _ = done.recv_timeout(Duration::from_secs(1));
            }
            let _ = daemon.shutdown();
        }
        self.server.stop();
    }
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);
/// noobify is closing: nothing starts again (a turn of `apply` still waiting comes to
/// nothing).
static CLOSED: AtomicBool = AtomicBool::new(false);
/// What Settings reads each frame, held only for a moment (`RUNNING` is held while
/// starting and stopping, which may take a second).
static SHOWN: Mutex<Option<(u16, Arc<Shared>)>> = Mutex::new(None);
static TROUBLE: Mutex<Option<String>> = Mutex::new(None);
/// This computer's addresses, looked up by the watching thread, never the window's.
static ADDRESSES: Mutex<Option<Addresses>> = Mutex::new(None);

/// What Settings shows.
#[derive(Clone, Default, Debug)]
pub struct Status {
    pub on: bool,
    pub port: u16,
    pub home: Vec<Ipv4Addr>,
    pub tailscale: Vec<Ipv4Addr>,
    pub copying: usize,
    pub songs: usize,
    pub preparing: usize,
    /// The list of what the app made can't be read: nothing is offered.
    pub origin_damaged: bool,
    pub trouble: Option<String>,
}

/// What Settings shows: read from what is kept, nothing asked of the system.
pub fn status() -> Status {
    // (A test run listens to nobody: with a phone pretended, what one at home would see.)
    if companion_live::fake_phone().is_some() {
        return Status { on: true, port: lan::PORT, home: vec![Ipv4Addr::new(192, 168, 1, 20)], tailscale: vec![Ipv4Addr::new(100, 101, 102, 103)], songs: 12, ..Default::default() };
    }
    let trouble = crate::lock(&TROUBLE).clone();
    let Some((port, shared)) = crate::lock(&SHOWN).clone() else { return Status { trouble, ..Default::default() } };
    let lib = lan_index::current();
    let a = crate::lock(&ADDRESSES).clone().unwrap_or_default();
    Status { on: true, port, home: a.home, tailscale: a.tailscale, copying: shared.copying.load(Ordering::Relaxed), songs: lib.tracks.len(), preparing: lib.preparing, origin_damaged: lib.origin_damaged, trouble }
}

/// The records announced: the neutral instance name, a host name of its own
/// (`noobify-<first 8 of the public id>.local.`, never the computer's own `.local`
/// name) with this computer's IPv4 addresses `ips` as its A records, and the TXT
/// record. No AAAA record: the server listens on IPv4 only.
fn service_info(public_id: &str, port: u16, ips: &[Ipv4Addr]) -> Result<mdns_sd::ServiceInfo, String> {
    let host = format!("noobify-{}.local.", public_id.get(..8).unwrap_or(public_id));
    let txt = lan::txt(public_id);
    let props: Vec<(&str, &str)> = txt.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let ips: Vec<IpAddr> = ips.iter().map(|ip| IpAddr::V4(*ip)).collect();
    mdns_sd::ServiceInfo::new(lan::SERVICE, &lan::instance_name(public_id), &host, &ips[..], port, &props[..]).map_err(|e| e.to_string())
}

/// Announces the service by Bonjour, over IPv4 only.
fn announce(public_id: &str, port: u16, ips: &[Ipv4Addr]) -> Result<(mdns_sd::ServiceDaemon, String), String> {
    let daemon = mdns_sd::ServiceDaemon::new().map_err(|e| e.to_string())?;
    daemon.disable_interface(mdns_sd::IfKind::IPv6).map_err(|e| e.to_string())?;
    let info = service_info(public_id, port, ips)?;
    let fullname = info.get_fullname().to_owned();
    daemon.register(info).map_err(|e| e.to_string())?;
    Ok((daemon, fullname))
}

/// Why it couldn't start, in plain words (the system's own words go to the trace).
fn plain_trouble(e: &std::io::Error) -> String {
    crate::trace(&format!("lan: couldn't listen ({e})"));
    match e.kind() {
        std::io::ErrorKind::PermissionDenied => "Your computer didn't let noobify use the network. Check its firewall".to_owned(),
        std::io::ErrorKind::AddrInUse | std::io::ErrorKind::AddrNotAvailable => "Another program is using the network port. Turn this off and on again".to_owned(),
        _ => "Couldn't start. Turn this off and on again".to_owned(),
    }
}

/// Where the phone finds this computer just now, for the library sent to it (see
/// `sync`). Read from what is kept, nothing asked of the system.
pub fn endpoint() -> Endpoint {
    let st = status();
    if st.on { Endpoint::on(st.port, &st.home, &st.tailscale) } else { Endpoint::off() }
}

/// Turns of `apply` asked for and not over yet.
static APPLYING: AtomicUsize = AtomicUsize::new(0);

/// Whether it is being started or stopped just now, so `endpoint` is about to change.
pub fn applying() -> bool {
    APPLYING.load(Ordering::SeqCst) > 0
}

/// Starts it when the listener has it on and a phone is linked, and stops it otherwise,
/// off the window's thread. Called at start and whenever either changes.
pub fn apply_soon() {
    // (The tests link and unlink phones: none of them opens a port to the network.)
    if cfg!(test) {
        return;
    }
    APPLYING.fetch_add(1, Ordering::SeqCst);
    let done = || _ = APPLYING.fetch_sub(1, Ordering::SeqCst);
    let started = std::thread::Builder::new().name("lan-apply".into()).spawn(move || {
        apply();
        done();
    });
    if started.is_err() {
        done();
    }
}

fn apply() {
    // (A run nobody watches never listens: the system's firewall would ask on the
    // screen whether it may.)
    let watched = !crate::message_box::quiet();
    apply_as(|| (wanted(watched, &crate::config::load()), crate::sync::pairing_key()));
}

fn wanted(watched: bool, cfg: &crate::config::Config) -> bool {
    watched && cfg.lan_on
}

/// `apply`, with whether it is wanted and the pairing key asked of `wanted`.
fn apply_as(wanted: impl FnOnce() -> (bool, Option<[u8; 16]>)) {
    let mut running = crate::lock(&RUNNING);
    // (Under the lock, which `closing` takes after setting this: none starts after.)
    if CLOSED.load(Ordering::SeqCst) {
        return;
    }
    // (Read under the lock: of two quick changes, the last one's turn sees the last.)
    let (wanted, key) = wanted();
    *crate::lock(&SHOWN) = None;
    if let Some(r) = running.take() {
        r.end();
    }
    *crate::lock(&TROUBLE) = None;
    let (true, Some(key)) = (wanted, key) else { return };
    let source: Arc<dyn Source> = Arc::new(Live(Hub::live(key)));
    let any = |port| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
    let start = |port| Server::start(any(port), Keys::derive(&key), source.clone(), Limits::default(), Box::new(crate::now_secs));
    // (The usual port, or any free one when something else has it.)
    let server = match start(lan::PORT).or_else(|_| start(0)) {
        Ok(s) => s,
        Err(e) => {
            *crate::lock(&TROUBLE) = Some(plain_trouble(&e));
            return;
        }
    };
    let indexer = lan_index::Indexer::start();
    let (public_id, port) = (Keys::derive(&key).public_id, server.port());
    let first = addresses_now();
    *crate::lock(&ADDRESSES) = Some(first.clone());
    let bonjour = Arc::new(Mutex::new(match announce(&public_id, port, &first.announced()) {
        Ok(d) => Some(d),
        Err(e) => {
            crate::trace(&format!("lan: not announced ({e})"));
            None
        }
    }));
    let halt = Arc::new(AtomicBool::new(false));
    let (h, b) = (halt.clone(), bonjour.clone());
    let watch = std::thread::Builder::new()
        .name("lan-net".into())
        .spawn(move || {
            let mut seen = first;
            while !h.load(Ordering::SeqCst) {
                for _ in 0..50 {
                    if h.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let now = addresses_now();
                *crate::lock(&ADDRESSES) = Some(now.clone());
                if now.announced() != seen.announced()
                    && let Some((daemon, _)) = crate::lock(&b).as_ref()
                    && let Ok(info) = service_info(&public_id, port, &now.announced())
                {
                    let _ = daemon.register(info);
                }
                seen = now;
            }
        })
        .ok();
    *crate::lock(&SHOWN) = Some((port, server.shared.clone()));
    *running = Some(Running { server, _indexer: indexer, watch, halt, bonjour });
}

/// noobify is closing: everything stops, and the announcement is taken back; nothing
/// starts again.
pub fn closing() {
    CLOSED.store(true, Ordering::SeqCst);
    *crate::lock(&SHOWN) = None;
    if let Some(r) = crate::lock(&RUNNING).take() {
        r.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan_index::tests::{Scratch, found, hashed};
    use crate::lan_index::{Places, track_id};
    use std::sync::atomic::AtomicU64;

    const T: u64 = 1767225600;

    fn keys() -> Keys {
        Keys::derive(&std::array::from_fn(|i| i as u8))
    }

    struct Fixed {
        lib: Mutex<Arc<Library>>,
        changed: AtomicUsize,
        /// Content ids of what the app made.
        made: Mutex<std::collections::HashSet<String>>,
    }

    impl Source for Fixed {
        fn library(&self) -> Arc<Library> {
            crate::lock(&self.lib).clone()
        }
        fn device_name(&self) -> String {
            "Living Room".into()
        }
        fn changed(&self) {
            self.changed.fetch_add(1, Ordering::SeqCst);
        }
        fn app_made(&self, ids: &crate::origin::Ids) -> bool {
            let made = crate::lock(&self.made);
            made.contains(&ids.body) || made.contains(&ids.tail)
        }
    }

    struct Rig {
        server: Option<Server>,
        source: Arc<Fixed>,
        clock: Arc<AtomicU64>,
        _dir: Scratch,
        music: std::path::PathBuf,
    }

    /// A server over loopback on a free port, with a library of `files`.
    fn rig(files: &[(&str, &[u8])], limits: Limits) -> Rig {
        let dir = Scratch::new("srv");
        let music = dir.0.join("Music");
        std::fs::create_dir_all(&music).unwrap();
        let found: Vec<_> = files.iter().map(|(name, bytes)| found(&dir.file(&format!("Music/{name}"), bytes), &format!("local:{name}"), name)).collect();
        let lib = hashed(&found, &Places::new(&[music.clone()], &[], None));
        let source = Arc::new(Fixed { lib: Mutex::new(Arc::new(lib)), changed: AtomicUsize::new(0), made: Default::default() });
        let clock = Arc::new(AtomicU64::new(T));
        let c = clock.clone();
        let server = Server::start("127.0.0.1:0".parse().unwrap(), keys(), source.clone(), limits, Box::new(move || c.load(Ordering::SeqCst))).unwrap();
        Rig { server: Some(server), source, clock, _dir: dir, music }
    }

    impl Rig {
        fn port(&self) -> u16 {
            self.server.as_ref().unwrap().port()
        }
        fn addr(&self) -> SocketAddr {
            SocketAddr::from(([127, 0, 0, 1], self.port()))
        }
    }

    #[derive(Debug)]
    struct Got {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl Got {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
        }
    }

    fn read_answer(mut s: TcpStream) -> Got {
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut all = Vec::new();
        let _ = s.read_to_end(&mut all);
        parse_answer(&all)
    }

    fn parse_answer(all: &[u8]) -> Got {
        let end = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or_else(|| panic!("no answer: {:?}", String::from_utf8_lossy(all)));
        let text = std::str::from_utf8(&all[..end]).unwrap();
        let mut lines = text.split("\r\n");
        let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
        let headers = lines.map(|l| l.split_once(": ").unwrap()).map(|(a, b)| (a.to_owned(), b.to_owned())).collect();
        Got { status, headers, body: all[end + 4..].to_vec() }
    }

    static NONCE: AtomicU64 = AtomicU64::new(1);

    fn fresh_nonce() -> String {
        format!("{:016x}{:016x}", std::process::id(), NONCE.fetch_add(1, Ordering::SeqCst))
    }

    /// A signed request's bytes.
    fn signed(method: &str, path: &str, range: Option<&str>, time: u64, nonce: &str, extra: &str) -> Vec<u8> {
        let auth = keys().sign(method, path, range, &time.to_string(), nonce);
        let range_line = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
        format!("{method} {path} HTTP/1.1\r\nHost: x\r\nX-Noobify-Time: {time}\r\nX-Noobify-Nonce: {nonce}\r\nX-Noobify-Auth: {auth}\r\n{range_line}{extra}\r\n").into_bytes()
    }

    fn send(rig: &Rig, bytes: &[u8]) -> Got {
        let mut s = TcpStream::connect(rig.addr()).unwrap();
        s.write_all(bytes).unwrap();
        read_answer(s)
    }

    fn get(rig: &Rig, path: &str, range: Option<&str>) -> (Got, String) {
        let nonce = fresh_nonce();
        (send(rig, &signed("GET", path, range, T, &nonce, "")), nonce)
    }

    fn proven(g: &Got, nonce: &str) -> bool {
        g.header("X-Noobify-Proof").is_some_and(|p| keys().proven(nonce, g.status, &g.body, p))
    }

    fn sha(bytes: &[u8]) -> String {
        lan::hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
    }

    fn song(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 % 251) as u8).collect()
    }

    #[test]
    fn ping_and_manifest_are_proven() {
        let rig = rig(&[("a.mp3", b"aaaa"), ("b.flac", b"bbbbbb")], Limits::default());
        let (g, nonce) = get(&rig, "/v1/ping", None);
        assert_eq!(g.status, 200);
        assert!(proven(&g, &nonce));
        let ping: serde_json::Value = serde_json::from_slice(&g.body).unwrap();
        assert_eq!(ping, serde_json::json!({"version": 1, "deviceName": "Living Room", "trackCount": 2}));
        let (g, nonce) = get(&rig, "/v1/manifest", None);
        assert_eq!(g.status, 200);
        assert!(proven(&g, &nonce));
        assert_eq!(g.header("Cache-Control"), Some("no-store"));
        assert_eq!(g.header("Connection"), Some("close"));
        assert_eq!(g.body, rig.source.library().manifest(), "the list, exactly");
        let m: serde_json::Value = serde_json::from_slice(&g.body).unwrap();
        assert_eq!(m["tracks"].as_array().unwrap().len(), 2);
        // Another nonce's proof doesn't fit.
        assert!(!proven(&g, &fresh_nonce()));
    }

    #[test]
    fn every_kind_of_wrong_request_is_refused_alike() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        let n = fresh_nonce();
        let good = signed("GET", "/v1/ping", None, T, &n, "");
        let text = String::from_utf8(good.clone()).unwrap();
        let auth = keys().sign("GET", "/v1/ping", None, &T.to_string(), &n);
        let flip = format!("{}{}", &auth[..63], if auth.ends_with('0') { '1' } else { '0' });
        let other = Keys::derive(&[0xff; 16]).sign("GET", "/v1/ping", None, &T.to_string(), &n);
        let wrong: Vec<(&str, String)> = vec![
            ("a changed signature", text.replace(&auth, &flip)),
            ("another key's signature", text.replace(&auth, &other)),
            ("the signature in upper case", text.replace(&auth, &auth.to_uppercase())),
            ("no signature", text.replace(&format!("X-Noobify-Auth: {auth}\r\n"), "")),
            ("another path", text.replace("GET /v1/ping", "GET /v1/manifest")),
            ("another method", text.replace("GET /v1/ping", "HEAD /v1/ping")),
            ("a range added", text.replace("Host: x\r\n", "Host: x\r\nRange: bytes=0-\r\n")),
            ("another time", text.replace(&format!("Time: {T}"), &format!("Time: {}", T + 1))),
        ];
        for (name, req) in wrong {
            let g = send(&rig, req.as_bytes());
            assert_eq!((g.status, g.body.as_slice()), (401, lan::AUTH_BODY), "{name}");
            assert!(g.header("X-Noobify-Proof").is_none(), "{name}: nothing said to a caller whose signature is wrong");
        }
        // The good one still passes (none of the above used its nonce up)...
        assert_eq!(send(&rig, &good).status, 200);
        // ...once.
        let again = send(&rig, &good);
        assert_eq!((again.status, again.body.as_slice()), (401, lan::AUTH_BODY), "a nonce used again");
    }

    #[test]
    fn a_wrong_clock_is_told_to_the_signer_only() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        rig.clock.store(T + 301, Ordering::SeqCst);
        let (g, nonce) = get(&rig, "/v1/ping", None);
        assert_eq!(g.status, 401);
        assert_eq!(g.body, lan::clock_body(T + 301));
        assert!(proven(&g, &nonce));
        rig.clock.store(T - 300, Ordering::SeqCst);
        assert_eq!(get(&rig, "/v1/ping", None).0.status, 200, "300 s apart is still in time");
    }

    #[test]
    fn other_methods_and_paths_after_the_signature() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        let n = fresh_nonce();
        let g = send(&rig, &signed("POST", "/v1/manifest", None, T, &n, ""));
        assert_eq!((g.status, g.header("Allow")), (405, Some("GET")));
        assert!(proven(&g, &n));
        let v = crate::lan::tests::vectors();
        for p in v["paths"]["notFound"].as_array().unwrap() {
            let p = p.as_str().unwrap();
            let (g, n) = get(&rig, p, None);
            assert_eq!((g.status, g.body.as_slice()), (404, lan::NOT_FOUND_BODY), "{p}");
            assert!(proven(&g, &n), "{p}");
        }
    }

    #[test]
    fn a_track_comes_whole_and_in_parts() {
        let bytes = song(300_000);
        let rig = rig(&[("a.mp3", &bytes)], Limits::default());
        let id = track_id("local:a.mp3");
        let path = format!("/v1/track/{id}");
        let (g, _) = get(&rig, &path, None);
        assert_eq!(g.status, 200);
        assert_eq!(g.body, bytes);
        assert_eq!(g.header("ETag"), Some(lan::etag(&sha(&bytes)).as_str()));
        assert_eq!(g.header("Content-Type"), Some("audio/mpeg"));
        assert_eq!(sha(&g.body), sha(&bytes), "what arrived is what the manifest says");
        assert!(g.header("X-Noobify-Proof").is_none(), "track bytes carry no proof: the manifest's SHA-256 covers them");
        let n = bytes.len() as u64;
        for (range, a, b) in [("bytes=0-99", 0, 99), ("bytes=150000-150999", 150_000, 150_999), ("bytes=-1000", n - 1000, n - 1), ("bytes=299990-999999", 299_990, n - 1)] {
            let (g, _) = get(&rig, &path, Some(range));
            assert_eq!(g.status, 206, "{range}");
            assert_eq!(g.header("Content-Range"), Some(format!("bytes {a}-{b}/{n}").as_str()));
            assert_eq!(g.body, &bytes[a as usize..=b as usize], "{range}");
        }
        let (g, nonce) = get(&rig, &path, Some(&format!("bytes={n}-")));
        assert_eq!((g.status, g.header("Content-Range")), (416, Some(format!("bytes */{n}").as_str())));
        assert!(proven(&g, &nonce));
        // Put back together from parts: the same SHA-256.
        let mut joined = Vec::new();
        for start in (0..n).step_by(70_000) {
            let (g, _) = get(&rig, &path, Some(&format!("bytes={start}-{}", start + 69_999)));
            joined.extend(g.body);
        }
        assert_eq!(sha(&joined), sha(&bytes));
    }

    #[test]
    fn a_file_changed_between_two_parts() {
        let bytes = song(10_000);
        let rig = rig(&[("a.mp3", &bytes)], Limits::default());
        let path = format!("/v1/track/{}", track_id("local:a.mp3"));
        let etag = lan::etag(&sha(&bytes));
        let n = fresh_nonce();
        let first = send(&rig, &signed("GET", &path, Some("bytes=0-4999"), T, &n, &format!("If-Range: {etag}\r\n")));
        assert_eq!(first.status, 206);
        // Changed on disk: not the file the manifest describes.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(rig.music.join("a.mp3"), song(12_000)).unwrap();
        let n = fresh_nonce();
        let second = send(&rig, &signed("GET", &path, Some("bytes=5000-"), T, &n, &format!("If-Range: {etag}\r\n")));
        assert_eq!((second.status, second.body.as_slice()), (409, lan::CHANGED_BODY));
        assert!(proven(&second, &n));
        assert_eq!(rig.source.changed.load(Ordering::SeqCst), 1, "looked at again");
        // With the new list, an If-Range of the old ETag gets the whole new file.
        let found = vec![found(&rig.music.join("a.mp3"), "local:a.mp3", "a")];
        *crate::lock(&rig.source.lib) = Arc::new(hashed(&found, &Places::new(&[rig.music.clone()], &[], None)));
        let n = fresh_nonce();
        let g = send(&rig, &signed("GET", &path, Some("bytes=5000-"), T, &n, &format!("If-Range: {etag}\r\n")));
        assert_eq!(g.status, 200);
        assert_eq!(g.body, song(12_000));
    }

    #[test]
    fn a_file_moved_out_or_swapped_for_a_link_is_not_sent() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        let path = format!("/v1/track/{}", track_id("local:a.mp3"));
        std::fs::remove_file(rig.music.join("a.mp3")).unwrap();
        #[cfg(unix)]
        {
            let outside = rig._dir.file("Outside/secret.mp3", b"aaaa");
            std::os::unix::fs::symlink(&outside, rig.music.join("a.mp3")).unwrap();
        }
        let (g, n) = get(&rig, &path, None);
        assert_eq!((g.status, g.body.as_slice()), (404, lan::NOT_FOUND_BODY));
        assert!(proven(&g, &n));
    }

    #[test]
    fn too_many_connections_are_told_to_wait() {
        let limits = Limits { conns: 2, ..Limits::default() };
        let rig = rig(&[("a.mp3", b"aaaa")], limits);
        // Two that say nothing hold both places.
        let hold: Vec<TcpStream> = (0..2).map(|_| TcpStream::connect(rig.addr()).unwrap()).collect();
        let until = Instant::now() + Duration::from_secs(5);
        while rig.server.as_ref().unwrap().connections() < 2 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let third = TcpStream::connect(rig.addr()).unwrap();
        let g = read_answer(third);
        assert_eq!((g.status, g.body.as_slice(), g.header("Retry-After")), (503, lan::BUSY_BODY, Some("2")));
        drop(hold);
        let until = Instant::now() + Duration::from_secs(15);
        while rig.server.as_ref().unwrap().connections() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(get(&rig, "/v1/ping", None).0.status, 200, "room again once they are gone");
    }

    #[test]
    fn too_many_sends_are_told_to_wait() {
        let limits = Limits { sends: 1, idle: Duration::from_secs(5), piece: 1024, ..Limits::default() };
        let bytes = song(32 * 1024 * 1024);
        let rig = rig(&[("a.mp3", &bytes)], limits);
        let path = format!("/v1/track/{}", track_id("local:a.mp3"));
        // A slow reader holds the one send.
        let mut slow = TcpStream::connect(rig.addr()).unwrap();
        slow.write_all(&signed("GET", &path, None, T, &fresh_nonce(), "")).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while rig.server.as_ref().unwrap().copying() < 1 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (g, n) = get(&rig, &path, None);
        assert_eq!((g.status, g.body.as_slice()), (503, lan::BUSY_BODY));
        assert!(proven(&g, &n));
        // The slow reader, taking nothing, is cut off after `idle`, and the send is free.
        let until = Instant::now() + Duration::from_secs(30);
        while rig.server.as_ref().unwrap().copying() > 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(rig.server.as_ref().unwrap().copying(), 0, "a phone that stops reading is cut off");
        drop(slow);
    }

    #[test]
    fn a_request_that_never_ends_is_dropped() {
        let limits = Limits { head_time: Duration::from_millis(300), ..Limits::default() };
        let rig = rig(&[("a.mp3", b"aaaa")], limits);
        let mut s = TcpStream::connect(rig.addr()).unwrap();
        s.write_all(b"GET /v1/ping HTTP/1.1\r\nX-Noob").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut buf = Vec::new();
        let started = Instant::now();
        let _ = s.read_to_end(&mut buf);
        assert!(buf.is_empty(), "closed unanswered");
        assert!(started.elapsed() < Duration::from_secs(9));
        // Too big a head: the same.
        let mut s = TcpStream::connect(rig.addr()).unwrap();
        let _ = s.write_all(&vec![b'a'; 9000]);
        let mut buf = Vec::new();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let _ = s.read_to_end(&mut buf);
        assert!(buf.is_empty());
    }

    #[test]
    fn stops_cleanly_and_starts_again_on_the_same_port() {
        let bytes = song(4 * 1024 * 1024);
        let mut rig = rig(&[("a.mp3", &bytes)], Limits { piece: 1024, ..Limits::default() });
        let port = rig.port();
        let path = format!("/v1/track/{}", track_id("local:a.mp3"));
        // One in the middle of a send that nobody reads.
        let mut busy = TcpStream::connect(rig.addr()).unwrap();
        busy.write_all(&signed("GET", &path, None, T, &fresh_nonce(), "")).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        let server = rig.server.take().unwrap();
        let shared = server.shared.clone();
        server.stop();
        assert!(started.elapsed() < Duration::from_secs(3), "stopped at once");
        assert_eq!(shared.active.load(Ordering::SeqCst), 0, "every connection ended");
        assert!(TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], port))).is_err(), "off means no open port");
        let c = rig.clock.clone();
        let again = Server::start(SocketAddr::from(([127, 0, 0, 1], port)), keys(), rig.source.clone(), Limits::default(), Box::new(move || c.load(Ordering::SeqCst))).expect("the same port again");
        rig.server = Some(again);
        assert_eq!(get(&rig, "/v1/ping", None).0.status, 200);
        drop(busy);
    }

    #[test]
    fn only_home_tailscale_and_this_computer_are_answered() {
        let home: Option<IpAddr> = Some("192.168.1.5".parse().unwrap());
        let ts: Option<IpAddr> = Some("100.101.102.103".parse().unwrap());
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.9", "192.168.1.20", "169.254.3.4", "::1", "::ffff:192.168.1.2"] {
            assert!(answered(ip.parse().unwrap(), home), "{ip}");
        }
        for ip in ["8.8.8.8", "100.63.255.255", "100.128.0.0", "172.32.0.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!answered(ip.parse().unwrap(), home), "{ip}");
        }
        // The reviewer's way to show it: 100.64.0.0/10 from the provider's network, on
        // a connection to the home address, is not Tailscale.
        assert!(!answered("100.64.0.1".parse().unwrap(), home));
        assert!(!answered("100.64.0.1".parse().unwrap(), None));
        assert!(answered("100.64.0.1".parse().unwrap(), ts));
        assert!(answered("100.127.255.254".parse().unwrap(), ts));
    }

    #[test]
    fn at_most_four_connections_from_one_address() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        let shared = &rig.server.as_ref().unwrap().shared;
        let (one, other): (IpAddr, IpAddr) = ("192.168.1.30".parse().unwrap(), "192.168.1.31".parse().unwrap());
        let held: Vec<Slot> = (0..4).map(|_| { assert!(admit(shared, one)); Slot(shared, one) }).collect();
        assert!(!admit(shared, one), "a fifth from the same address");
        assert!(admit(shared, other), "another address still has room");
        drop(Slot(shared, other));
        drop(held);
        assert!(admit(shared, one), "room again once they are gone");
        drop(Slot(shared, one));
        // Over loopback: four idle connections, and the fifth is told to wait.
        let hold: Vec<TcpStream> = (0..4).map(|_| TcpStream::connect(rig.addr()).unwrap()).collect();
        let until = Instant::now() + Duration::from_secs(5);
        while rig.server.as_ref().unwrap().connections() < 4 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let g = read_answer(TcpStream::connect(rig.addr()).unwrap());
        assert_eq!((g.status, g.body.as_slice()), (503, lan::BUSY_BODY));
        drop(hold);
    }

    #[test]
    fn peers_that_never_read_the_busy_answer_never_hold_up_the_server() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits { conns: 1, ..Limits::default() });
        let _hold = TcpStream::connect(rig.addr()).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while rig.server.as_ref().unwrap().connections() < 1 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        // Many that are answered busy and read nothing.
        let mute: Vec<TcpStream> = (0..30).map(|_| TcpStream::connect(rig.addr()).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(300));
        let mut rig = rig;
        let t = Instant::now();
        rig.server.take().unwrap().stop();
        assert!(t.elapsed() < Duration::from_secs(3), "stopped at once: {:?}", t.elapsed());
        drop(mute);
    }

    /// The reviewer's way to show it: a full nonce list answers a signed request 503,
    /// with a proof, as every answer after the signature has one.
    #[test]
    fn a_full_nonce_list_says_busy_with_a_proof() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits { nonces: 1, ..Limits::default() });
        assert_eq!(get(&rig, "/v1/ping", None).0.status, 200);
        let (g, nonce) = get(&rig, "/v1/ping", None);
        assert_eq!((g.status, g.body.as_slice()), (503, lan::BUSY_BODY));
        assert!(proven(&g, &nonce), "busy after the signature carries a proof");
    }

    /// Asked again when a song is sent: one the app made (its list grew since the
    /// manifest), or one in a folder found to be an export, is not sent.
    #[test]
    fn the_origin_is_asked_again_before_a_song_is_sent() {
        let rig = rig(&[("a.mp3", b"a song"), ("sub/b.mp3", b"another song")], Limits::default());
        let a = format!("/v1/track/{}", track_id("local:a.mp3"));
        let b = format!("/v1/track/{}", track_id("local:sub/b.mp3"));
        assert_eq!(get(&rig, &a, None).0.status, 200);
        let ids = crate::origin::ids_of(&rig.music.join("a.mp3")).unwrap();
        crate::lock(&rig.source.made).insert(ids.body);
        let (g, n) = get(&rig, &a, None);
        assert_eq!((g.status, g.body.as_slice()), (404, lan::NOT_FOUND_BODY));
        assert!(proven(&g, &n));
        assert_eq!(get(&rig, &b, None).0.status, 200);
        std::fs::write(rig.music.join("sub").join("noobify-playlist.json"), b"{}").unwrap();
        assert_eq!(get(&rig, &b, None).0.status, 404, "an export's folder");
    }

    /// What Settings has it answer from, but for the list of songs: the real origin list.
    struct Asking(Library);

    impl Source for Asking {
        fn library(&self) -> Arc<Library> {
            Arc::new(self.0.clone())
        }
        fn device_name(&self) -> String {
            String::new()
        }
        fn app_made(&self, ids: &crate::origin::Ids) -> bool {
            crate::origin::listed(ids)
        }
    }

    /// Songs fetched from YouTube and SoundCloud, as the bank keeps them (`yt_`, `sc_`),
    /// brought into a music folder every way there is: by their own names, by new ones,
    /// with new tags in front, through links. None is in the manifest, and asked for
    /// outright, by a server whose list has them all, not one byte of them is sent.
    #[test]
    fn a_cached_youtube_or_soundcloud_song_never_leaves_over_the_network() {
        let _one = crate::origin::noting_for_test();
        crate::origin::reset_for_test();
        let dir = Scratch::new("cached");
        let (bank, music) = (dir.0.join("Music/bank"), dir.0.join("Music"));
        let (yt, sc, own) = (crate::origin::sound(1, 200_000), crate::origin::sound(2, 200_000), crate::origin::sound(3, 200_000));
        dir.file("Music/bank/yt_dQw4w9WgXcQ.audio", &yt);
        dir.file("Music/bank/sc_12345678.audio", &sc);
        crate::origin::fill_from(&[bank.clone()]);
        let tagged = |bytes: &[u8]| [b"ID3\x04\x00\x00\x00\x00\x00\x00my own title", bytes].concat();
        let brought = vec![("bank/yt_dQw4w9WgXcQ.opus", yt.clone()), ("bank/plain.mp3", sc.clone()), ("yt_dQw4w9WgXcQ.opus", yt.clone()), ("sc_12345678.m4a", sc.clone()), ("My Song.mp3", yt.clone()), ("deep/er/Another.flac", sc.clone()), ("Tagged.mp3", tagged(&yt)), ("Tagged too.mp3", tagged(&sc))]
            .into_iter()
            .map(|(name, bytes)| dir.file(&format!("Music/{name}"), &bytes))
            .collect::<Vec<_>>();
        #[cfg(unix)]
        let brought = [("Link.opus", "yt_dQw4w9WgXcQ.audio"), ("Link too.m4a", "sc_12345678.audio")].into_iter().fold(brought, |mut all, (name, to)| {
            std::os::unix::fs::symlink(bank.join(to), music.join(name)).unwrap();
            all.push(music.join(name));
            all
        });
        let mine = dir.file("Music/Mine.mp3", &own);
        let uri = |p: &std::path::Path| format!("local:{}", p.display());
        let all: Vec<_> = brought.iter().chain([&mine]).map(|p| found(p, &uri(p), "T")).collect();
        // As it is listed: the listener's own song alone.
        let places = Places::new(&[music.clone()], &[bank.clone()], None);
        let lib = crate::lan_index::tests::hashed_with(&all, &places, &crate::lan_index::Judge::now());
        assert_eq!(lib.tracks.keys().collect::<Vec<_>>(), [&track_id(&uri(&mine))]);
        assert_eq!(lib.unknown_origin, brought.len());
        // And with a list that has every one, made with nothing known or kept apart.
        let mut every = hashed(&all, &Places::new(&[music.clone()], &[], None));
        assert!(every.tracks.len() >= 5, "the renamed and tagged ones: {}", every.tracks.len());
        every.places = places;
        let kept: Vec<String> = every.tracks.keys().cloned().collect();
        let server = Server::start("127.0.0.1:0".parse().unwrap(), keys(), Arc::new(Asking(every)), Limits::default(), Box::new(|| T)).unwrap();
        let ask = |id: &str| {
            let n = fresh_nonce();
            let mut s = TcpStream::connect(SocketAddr::from(([127, 0, 0, 1], server.port()))).unwrap();
            s.write_all(&signed("GET", &format!("/v1/track/{id}"), None, T, &n, "")).unwrap();
            read_answer(s)
        };
        for id in &kept {
            let g = ask(id);
            if *id == track_id(&uri(&mine)) {
                assert_eq!((g.status, g.body == own), (200, true));
            } else {
                assert_eq!((g.status, g.body.as_slice()), (404, lan::NOT_FOUND_BODY));
            }
        }
        drop(server);
        crate::origin::reset_for_test();
    }

    /// No way of writing a path reaches a file: an address is only ever looked up.
    #[test]
    fn a_path_of_the_bank_is_no_address() {
        let rig = rig(&[("a.mp3", b"aaaa")], Limits::default());
        let id = track_id("local:a.mp3");
        for path in ["/v1/track/yt_dQw4w9WgXcQ", "/v1/track/../bank/sc_12345678.audio", "/v1/track/..%2f..%2fbank%2fyt_dQw4w9WgXcQ.audio", "/v1/track/%2e%2e/%2e%2e/config.json", "/v1/track/..\\..\\origin.list", "/v1/art/../track/yt_dQw4w9WgXcQ", "/v1/track/%00", &format!("/v1/track/{id}/../{id}"), &format!("/v1/track/{}", id.to_uppercase()), &format!("/v1/track/{id}%00"), &format!("/v1/track/{id}?x=/etc/passwd"), &format!("/v1/track/{}", "a".repeat(6000))] {
            let (g, n) = get(&rig, path, None);
            assert_eq!((g.status, g.body.as_slice()), (404, lan::NOT_FOUND_BODY), "{path}");
            assert!(proven(&g, &n), "{path}");
        }
    }

    #[test]
    fn nothing_starts_once_noobify_is_closing() {
        closing();
        let asked = AtomicBool::new(false);
        apply_as(|| {
            asked.store(true, Ordering::SeqCst);
            (true, Some([1; 16]))
        });
        assert!(!asked.load(Ordering::SeqCst), "a turn of apply after closing comes to nothing");
        assert!(crate::lock(&RUNNING).is_none());
    }

    #[test]
    fn trouble_is_said_in_plain_words() {
        for kind in [std::io::ErrorKind::AddrInUse, std::io::ErrorKind::PermissionDenied, std::io::ErrorKind::Other] {
            let said = plain_trouble(&std::io::Error::new(kind, "os error 98"));
            assert!(!said.contains("os error") && !said.contains("98"), "{said}");
        }
    }

    #[test]
    fn home_addresses_put_the_default_route_first_and_leave_out_virtual_ones() {
        let nics: Vec<(String, Ipv4Addr)> = [("docker0", "172.17.0.1"), ("eth0", "10.0.0.5"), ("wlan0", "192.168.1.20"), ("tailscale0", "100.101.102.103"), ("vEthernet (WSL)", "172.28.0.1"), ("lo", "127.0.0.1")].iter().map(|(n, ip)| (n.to_string(), ip.parse().unwrap())).collect();
        let a = sort_addresses(&nics, Some("192.168.1.20".parse().unwrap()));
        assert_eq!(a.home, ["192.168.1.20".parse::<Ipv4Addr>().unwrap(), "10.0.0.5".parse().unwrap()]);
        assert_eq!(a.tailscale, ["100.101.102.103".parse::<Ipv4Addr>().unwrap()]);
        assert_eq!(a.announced(), a.home, "Bonjour on the home network: the home addresses only, never a 100.x");
        // One of the same range from an internet provider comes after Tailscale's own.
        let both: Vec<(String, Ipv4Addr)> = [("wwan0", "100.65.0.1"), ("Tailscale", "100.101.102.103"), ("docker1", "100.64.0.9")].iter().map(|(n, ip)| (n.to_string(), ip.parse().unwrap())).collect();
        assert_eq!(sort_addresses(&both, None).tailscale, ["100.101.102.103".parse::<Ipv4Addr>().unwrap(), "100.65.0.1".parse().unwrap()]);
        let a = sort_addresses(&nics, None);
        assert_eq!(a.home[0], "10.0.0.5".parse::<Ipv4Addr>().unwrap(), "no default route known: in order");
    }

    /// What Bonjour announces (built, not sent: no test announces on the real
    /// network): neither the computer's name nor the user's, in any record.
    #[test]
    fn the_announcement_names_neither_the_computer_nor_the_user() {
        let id = keys().public_id;
        let ips: Vec<Ipv4Addr> = vec!["192.168.1.20".parse().unwrap(), "100.101.102.103".parse().unwrap()];
        let info = service_info(&id, 47823, &ips).unwrap();
        // IPv4 only: A records, no AAAA (the server listens on IPv4 only).
        let mut announced: Vec<IpAddr> = info.get_addresses().iter().copied().collect();
        announced.sort();
        let mut wanted: Vec<IpAddr> = ips.iter().map(|ip| IpAddr::V4(*ip)).collect();
        wanted.sort();
        assert_eq!(announced, wanted);
        assert_eq!(info.get_hostname(), format!("noobify-{}.local.", &id[..8]));
        assert_eq!(info.get_fullname(), format!("Noobify {}.{}", &id[..4], lan::SERVICE));
        assert_eq!(info.get_type(), lan::SERVICE);
        assert_eq!(info.get_port(), 47823);
        let props: Vec<(String, String)> = info.get_properties().iter().map(|p| (p.key().to_owned(), p.val_str().to_owned())).collect();
        assert_eq!(props.len(), 2);
        assert!(props.contains(&("v".into(), "1".into())) && props.contains(&("id".into(), id.clone())));
        let records = format!("{} {} {} {props:?}", info.get_fullname(), info.get_hostname(), info.get_type()).to_lowercase();
        let mut private: Vec<String> = vec![device_name()];
        for var in ["USER", "USERNAME", "LOGNAME", "COMPUTERNAME", "HOSTNAME"] {
            private.extend(std::env::var(var).ok());
        }
        for name in private.into_iter().map(|n| n.trim().to_lowercase()).filter(|n| n.len() >= 3) {
            for part in std::iter::once(name.clone()).chain(name.split(['.', '-', ' ']).filter(|p| p.len() >= 3).map(str::to_owned)) {
                if "noobify local tcp".split(' ').any(|w| w == part) {
                    continue;
                }
                assert!(!records.contains(&part), "{part:?} is in what is announced: {records}");
            }
        }
    }

    #[test]
    fn off_by_default_and_nothing_listens() {
        assert!(!crate::config::Config::default().lan_on);
        // Not turned on: `apply` starts nothing, and nothing is announced.
        apply();
        closing();
        assert!(!status().on);
        assert_eq!(endpoint(), Endpoint::off());
        assert!(crate::lock(&RUNNING).is_none());
    }

    /// A run nobody watches (the tests' own among them) never listens on the network,
    /// linked or not: the system's firewall would ask about it on the screen.
    #[test]
    fn a_run_nobody_watches_never_listens() {
        assert!(crate::message_box::quiet());
        apply_soon();
        assert!(!applying());
        let on = crate::config::Config { lan_on: true, ..Default::default() };
        assert!(wanted(true, &on) && !wanted(false, &on) && !wanted(true, &Default::default()));
    }
}
