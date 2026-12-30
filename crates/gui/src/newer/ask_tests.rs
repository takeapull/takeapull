//! Every server here is one of the test, on this computer. That of GitHub is not even in the program that runs these.
use super::*;
use rustls::{
    ServerConfig, ServerConnection,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
};
use std::{net::TcpListener, sync::mpsc::channel};

/// All that anybody ever gets to see of the app, but for the address that it comes from.
const SAID: &str = "HEAD /takeapull/takeapull/releases/latest HTTP/1.1\r\n\
    Host: github.com\r\n\
    User-Agent: takeapull\r\n\
    Connection: close\r\n\
    \r\n";

const ANSWER: &str = "HTTP/1.1 302 Found\r\n\
    Date: Thu, 24 Dec 2026 14:06:22 GMT\r\n\
    Set-Cookie: _somebody=known; path=/\r\n\
    Location: https://github.com/takeapull/takeapull/releases/tag/v0.2.0\r\n\
    Content-Length: 0\r\n\
    \r\n";

/// A certificate for "localhost" that nobody has signed, and its key. They are for these tests and for nothing else.
const CERTIFICATE: &[u8] = include_bytes!("test-server/cert.der");
const KEY: &[u8] = include_bytes!("test-server/key.der");

/// A server for one guest, and what `serve` makes of him.
fn server<T: Send + 'static>(
    serve: impl FnOnce(TcpStream) -> T + Send + 'static,
) -> (SocketAddr, thread::JoinHandle<T>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = listener.local_addr().unwrap();
    let serves = thread::spawn(move || serve(listener.accept().unwrap().0));
    (place, serves)
}

/// Reads until the guest has said everything, answers, and gives back every byte that he said until he left.
fn hear(mut guest: impl Read + Write, answer: &str) -> Vec<u8> {
    let mut said = Vec::new();
    let mut part = [0; 512];
    while !said.ends_with(b"\r\n\r\n") {
        match guest.read(&mut part) {
            Ok(count) if count > 0 => said.extend_from_slice(&part[..count]),
            _ => return said,
        }
    }
    guest.write_all(answer.as_bytes()).unwrap();
    guest.flush().unwrap();
    while let Ok(count @ 1..) = guest.read(&mut part) {
        said.extend_from_slice(&part[..count]);
    }
    said
}

fn plain(place: SocketAddr, limit: Duration, stop: &Stop) -> io::Result<Option<Version>> {
    talk(connect([place], Instant::now() + limit, stop)?)
}

/// What the app makes of such an answer.
fn answered(answer: &str) -> Option<String> {
    let own = answer.to_owned();
    let (place, serves) = server(move |guest| hear(guest, &own));
    let found = plain(place, LIMIT, &Stop::default());
    assert_eq!(serves.join().unwrap(), SAID.as_bytes());
    found.ok().flatten().map(|own| own.to_string())
}

#[test]
fn the_request_is_these_bytes_and_nothing_else() {
    assert_eq!(answered(ANSWER).as_deref(), Some("0.2.0"));
    // whatever an answer hands out, the next request is the same
    assert_eq!(answered(ANSWER).as_deref(), Some("0.2.0"));
}

#[test]
fn an_answer_without_a_version_is_none() {
    let to = |place: &str| format!("HTTP/1.1 302 Found\r\nlocation:{place}\r\n\r\n");
    let own = "https://github.com/takeapull/takeapull/releases";
    assert_eq!(
        answered(&to(&format!("{own}/tag/v1.12.3"))).as_deref(),
        Some("1.12.3")
    );
    for answer in [
        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".into(),
        // a release is not a place to go on to
        ANSWER.replace("302 Found", "200 OK"),
        ANSWER.replace("HTTP/1.1", "ICY"),
        // there is no release yet, the project has moved, a tag is no version
        to(own),
        to("https://github.com/somebody/else/releases/latest"),
        to(&format!("{own}/tag/nightly")),
        to(&format!("{own}/tag/v0.3.0-rc.1")),
        to(&format!("{own}/tag/v0.3.0/../../../..")),
        // it is never over, says nothing, or says anything at all
        "HTTP/1.1 302 Found\r\nLocation: https://github.com/".into(),
        String::new(),
        "\r\n\r\n".into(),
        "\u{1}\u{2}ö: \u{0}\r\n:::\r\n\r\n".into(),
        format!("HTTP/1.1 302 Found\r\nX: {}\r\n\r\n", "y".repeat(2 * MOST)),
    ] {
        let start: String = answer.chars().take(60).collect();
        // a guest who has heard enough goes in the middle of a sentence
        let (place, serves) = server(move |mut guest| {
            let mut said = [0; 512];
            let count = guest.read(&mut said).unwrap();
            let _ = guest.write_all(answer.as_bytes());
            said[..count].to_vec()
        });
        let found = plain(place, LIMIT, &Stop::default());
        assert!(!matches!(found, Ok(Some(_))), "{start}");
        assert_eq!(serves.join().unwrap(), SAID.as_bytes());
    }
}

#[test]
fn nobody_waits_long_for_a_server() {
    let limit = Duration::from_millis(300);
    let begins = Instant::now();
    // it hears and never answers
    let (place, serves) = server(|mut guest| io::copy(&mut guest, &mut io::sink()));
    assert!(plain(place, limit, &Stop::default()).is_err());
    serves.join().unwrap().unwrap();
    // it says a letter now and then
    let (place, serves) = server(|mut guest| {
        while guest.write_all(b"H").is_ok() {
            thread::sleep(Duration::from_millis(20));
        }
    });
    assert!(plain(place, limit, &Stop::default()).is_err());
    serves.join().unwrap();
    // nobody is there
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
    let place = nobody.local_addr().unwrap();
    drop(nobody);
    assert!(plain(place, limit, &Stop::default()).is_err());
    // three limits, and room for a busy computer
    assert!(begins.elapsed() < LIMIT, "{:?}", begins.elapsed());
}

/// A server that keeps the line open, so that nobody but the app itself ends the request.
#[test]
fn a_request_can_be_broken_off_at_any_time() {
    // nobody waits for that: whoever is not broken off is found out
    let limit = 4 * LIMIT;
    for (name, says) in [
        ("silent", ""),
        ("in the middle of its answer", "HTTP/1.1 302 Found\r\nX: "),
    ] {
        let stop = Stop::default();
        let (tells, heard) = channel();
        let (leaves, left) = channel::<()>();
        let (place, serves) = server(move |mut guest| {
            let mut said = [0; 512];
            let count = guest.read(&mut said).unwrap();
            guest.write_all(says.as_bytes()).unwrap();
            tells.send(()).unwrap();
            // until the test has seen the end of the request, or has failed
            let _ = left.recv();
            // this is over once the guest is gone, however he went
            let mut said = said[..count].to_vec();
            let _ = guest.read_to_end(&mut said);
            said
        });
        let asks = {
            let stop = stop.clone();
            thread::spawn(move || plain(place, limit, &stop))
        };
        heard.recv().unwrap();
        // by now it waits for the answer
        thread::sleep(Duration::from_millis(100));
        assert!(!asks.is_finished(), "{name}");
        let begins = Instant::now();
        stop.stop();
        let found = asks.join().unwrap();
        let took = begins.elapsed();
        leaves.send(()).unwrap();
        let why = found.unwrap_err().kind();
        assert!(
            why == ErrorKind::ConnectionAborted && took < LIMIT,
            "{name}: {why} after {took:?}"
        );
        assert_eq!(serves.join().unwrap(), SAID.as_bytes(), "{name}");
        // and after that nothing begins
        let nobody = TcpListener::bind("127.0.0.1:0").unwrap();
        nobody.set_nonblocking(true).unwrap();
        let place = nobody.local_addr().unwrap();
        assert!(plain(place, limit, &stop).is_err());
        assert_eq!(nobody.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    }
}

/// Asks a server that has the certificate of these tests. What has it heard, and what was found?
fn over_tls(roots: RootCertStore, name: &'static str) -> (Vec<u8>, Option<String>) {
    let (place, serves) = server(move |guest| {
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(KEY));
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![CertificateDer::from(CERTIFICATE)], key)
            .unwrap();
        let own = ServerConnection::new(Arc::new(config)).unwrap();
        let mut guest = StreamOwned::new(own, guest);
        let said = hear(&mut guest, ANSWER);
        // whose name is said at the beginning, for all to see
        assert_eq!(guest.conn.server_name(), Some(name));
        said
    });
    let found = ask(
        [place],
        name,
        roots,
        Instant::now() + LIMIT,
        &Stop::default(),
    );
    let found = found.ok().flatten().map(|own| own.to_string());
    (serves.join().unwrap(), found)
}

#[test]
fn only_the_server_itself_hears_the_request() {
    let known = || {
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from(CERTIFICATE)).unwrap();
        roots
    };
    let (said, found) = over_tls(known(), "localhost");
    assert_eq!((said, found.as_deref()), (SAID.into(), Some("0.2.0")));
    // a certificate that nobody vouches for, and one of another server
    let nobody = RootCertStore::empty();
    assert_eq!(over_tls(nobody, "localhost"), (vec![], None));
    assert_eq!(over_tls(known(), "github.com"), (vec![], None));
}
