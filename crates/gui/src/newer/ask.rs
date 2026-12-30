//! The one request that the app makes by itself: what is the newest version?
//!
//! Everything that goes out is in [`request`], byte by byte, and it is the same for everybody. There is no code here that
//! could send more: nothing goes on to another address, nothing reads a page, and nothing keeps what a server hands out.
//! GitHub answers the address of the latest release with that of its own page, whose last part is the version.
use super::number::Version;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
    client::Resumption,
    crypto::{CryptoProvider, ring},
    pki_types::ServerName,
    version::TLS13,
};
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Where the releases are. The app asks this address and no other, and a click opens it in the browser.
pub const RELEASES: &str = "https://github.com/takeapull/takeapull/releases/latest";

/// So long all of it may take, and so long one address of the server may be silent.
const LIMIT: Duration = Duration::from_secs(8);
const REACHES: Duration = Duration::from_secs(4);
/// While the server is silent, the app looks this often whether it is to go on.
const LOOKS: Duration = Duration::from_millis(20);
/// An answer that is longer than this before it comes to its end is none.
const MOST: usize = 32 * 1024;

/// The server, and the address there.
fn parts() -> (&'static str, &'static str) {
    let own = RELEASES.strip_prefix("https://").unwrap_or(RELEASES);
    own.split_once('/').unwrap_or((own, ""))
}

/// All that is said. "HEAD" asks for the head of an answer without its page.
fn request() -> String {
    let (server, path) = parts();
    format!(
        "HEAD /{path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: takeapull\r\nConnection: close\r\n\r\n"
    )
}

/// Asks GitHub once. None if there is no answer, or none that says a version, whatever the reason.
#[cfg(not(test))]
#[expect(clippy::disallowed_methods, reason = "this is the one place")]
pub fn github(stop: &Stop) -> Option<Version> {
    use std::net::ToSocketAddrs;
    let (server, _) = parts();
    let asked = || {
        let ends = Instant::now() + LIMIT;
        let places = (server, 443).to_socket_addrs()?;
        ask(places, server, system_roots(), ends, stop)
    };
    asked().ok().flatten()
}

/// Whom this computer trusts to say who a server is.
///
/// Not the verifier of the system: on macOS and Windows that may ask a third server whether a certificate was revoked.
/// Windows fetches most of its roots only when one of its own programs needs them, so there the app brings those of Mozilla
/// as well.
#[cfg(not(test))]
fn system_roots() -> RootCertStore {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    #[cfg(windows)]
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    roots
}

/// Asks the first of these places that answers, if it can show that it is the server of this name.
fn ask(
    places: impl IntoIterator<Item = SocketAddr>,
    server: &'static str,
    roots: RootCertStore,
    ends: Instant,
    stop: &Stop,
) -> io::Result<Option<Version>> {
    let socket = connect(places, ends, stop)?;
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&TLS13])
        .map_err(io::Error::other)?
        .with_root_certificates(roots)
        .with_no_client_auth();
    // a server could know somebody again by what it gave him the last time
    config.resumption = Resumption::disabled();
    let name = ServerName::try_from(server).map_err(io::Error::other)?;
    let own = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    talk(StreamOwned::new(own, socket))
}

#[expect(
    deprecated,
    reason = "it cannot keep a secret from a quantum computer, and here is none: anybody may know what is asked"
)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

#[expect(clippy::disallowed_methods, reason = "this is the one place")]
fn connect(
    places: impl IntoIterator<Item = SocketAddr>,
    ends: Instant,
    stop: &Stop,
) -> io::Result<Timed> {
    let mut failed = ErrorKind::NotFound.into();
    for place in places {
        if stop.is_stopped() {
            break;
        }
        match TcpStream::connect_timeout(&place, left(ends)?.min(REACHES)) {
            Ok(socket) => {
                socket.set_nonblocking(true)?;
                let stop = stop.clone();
                return Ok(Timed { socket, ends, stop });
            }
            Err(error) => failed = error,
        }
    }
    Err(failed)
}

/// Says what there is to say, and listens until the head of the answer is over.
fn talk(mut server: impl Read + Write) -> io::Result<Option<Version>> {
    server.write_all(request().as_bytes())?;
    server.flush()?;
    let mut head = Vec::new();
    let mut part = [0; 2048];
    while head.len() < MOST {
        let count = server.read(&mut part)?;
        if count == 0 {
            break;
        }
        head.extend_from_slice(&part[..count]);
        if let Some(end) = head.windows(4).position(|own| own == b"\r\n\r\n") {
            return Ok(version_in(&String::from_utf8_lossy(&head[..end])));
        }
    }
    Ok(None)
}

/// The version that the head of an answer leads to. Only its number is used: what the app opens is its own address.
fn version_in(head: &str) -> Option<Version> {
    let mut lines = head.split("\r\n");
    let mut status = lines.next()?.split(' ');
    let is_http = status.next()?.starts_with("HTTP/1.");
    let leads_on = matches!(status.next()?, "301" | "302" | "303" | "307" | "308");
    let mut places = lines.filter_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("location").then(|| value.trim())
    });
    let place = places.next().filter(|_| is_http && leads_on)?;
    place.split_once("/releases/tag/")?.1.parse().ok()
}

/// How much time is left. An error if none is.
fn left(ends: Instant) -> io::Result<Duration> {
    let left = ends.saturating_duration_since(Instant::now());
    match left.is_zero() {
        true => Err(ErrorKind::TimedOut.into()),
        false => Ok(left),
    }
}

/// A connection that ends at its time, also if the server says a letter now and then, and soon after somebody stops it.
///
/// Nothing here waits inside the system. On Windows nobody can count on waking a thread there: a `shutdown` holds for the
/// calls after it, and a connection whose time for reading is up is not to be used again.
struct Timed {
    socket: TcpStream,
    ends: Instant,
    stop: Stop,
}

impl Timed {
    /// Tries until the system has something to say, the time is up or somebody has stopped it.
    fn until(&self, mut tries: impl FnMut(&TcpStream) -> io::Result<usize>) -> io::Result<usize> {
        loop {
            if self.stop.is_stopped() {
                return Err(ErrorKind::ConnectionAborted.into());
            }
            let left = left(self.ends)?;
            match tries(&self.socket) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(LOOKS.min(left));
                }
                said => return said,
            }
        }
    }
}

impl Read for Timed {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.until(|mut socket| socket.read(into))
    }
}

impl Write for Timed {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        self.until(|mut socket| socket.write(from))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

/// Breaks a request off from another thread. While the name of a server is looked up or one is being reached, it ends right
/// after that, and says nothing any more.
#[derive(Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;
