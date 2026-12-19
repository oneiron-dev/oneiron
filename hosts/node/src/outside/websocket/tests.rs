use super::*;
use proptest::prelude::{any, prop, prop_assert_eq, proptest};
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};
use rustls::pki_types::PrivatePkcs8KeyDer;
use rustls::{
    ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned,
};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const WAIT: Duration = Duration::from_secs(5);
const HOST: &str = "socket.example";
const LOGIN: (&str, &[u8]) = ("Authorization", b"Bearer test-only");

fn loopback() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let client = TcpStream::connect_timeout(&listener.local_addr().unwrap(), WAIT).unwrap();
    let (server, _) = listener.accept().unwrap();
    for socket in [&client, &server] {
        socket.set_read_timeout(Some(WAIT)).unwrap();
        socket.set_write_timeout(Some(WAIT)).unwrap();
        socket.set_nodelay(true).unwrap();
    }
    (client, server)
}

fn tls() -> (
    StreamOwned<ClientConnection, TcpStream>,
    StreamOwned<ServerConnection, TcpStream>,
) {
    let ca_key = KeyPair::generate().unwrap();
    let mut ca = CertificateParams::new(Vec::<String>::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let mut roots = RootCertStore::empty();
    roots
        .add(ca.self_signed(&ca_key).unwrap().der().clone())
        .unwrap();
    let key = KeyPair::generate().unwrap();
    let cert = CertificateParams::new(vec![HOST.into()])
        .unwrap()
        .signed_by(&key, &Issuer::new(ca, ca_key))
        .unwrap();
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let server = ServerConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(
            vec![cert.der().clone()],
            PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
        )
        .unwrap();
    let client = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let (a, b) = loopback();
    (
        StreamOwned::new(
            ClientConnection::new(client.into(), HOST.try_into().unwrap()).unwrap(),
            a,
        ),
        StreamOwned::new(ServerConnection::new(server.into()).unwrap(), b),
    )
}

struct Stream<S> {
    inner: S,
    error: Option<io::Error>,
    reading: Option<mpsc::Sender<()>>,
}

impl<S: Read> Read for Stream<S> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if let Some(error) = self.error.take() {
            return Err(error);
        }
        if let Some(tx) = self.reading.take() {
            tx.send(()).unwrap();
        }
        self.inner.read(bytes)
    }
}

impl<S: Write> Write for Stream<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.inner.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn open<S: Read + Write>(stream: S, limit: usize) -> Result<Duplex<S>, Error> {
    Duplex::upgrade(
        stream,
        HOST,
        "/live?a=b",
        Some(LOGIN),
        limit,
        Arc::default(),
        Instant::now() + WAIT,
    )
}

// One write for the entire response, including the first frame.
fn answer(
    peer: &mut (impl Read + Write),
    frames: &[u8],
    change: impl FnOnce(String) -> String,
) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        peer.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    let key = head
        .lines()
        .find_map(|s| s.strip_prefix("Sec-WebSocket-Key: "))
        .unwrap();
    assert_eq!(STANDARD.decode(key).unwrap().len(), 16);
    assert_eq!(
        head,
        format!(
            "GET /live?a=b HTTP/1.1\r\nHost: {HOST}\r\n\
             Upgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: {key}\r\n\
             Authorization: Bearer test-only\r\n\r\n"
        )
    );
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nConnection: keep-alive, UpGrAdE\r\n\
         upgrade: WebSocket\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept(key)
    );
    let mut reply = change(response).into_bytes();
    reply.extend_from_slice(frames);
    peer.write_all(&reply).unwrap();
    peer.flush().unwrap();
    key.to_owned()
}

// Check the actual length encoding and unmask independently of the client codec.
fn masked(peer: &mut impl Read, header: &[u8], payload: &[u8]) -> [u8; 4] {
    let mut actual = vec![0; header.len()];
    peer.read_exact(&mut actual).unwrap();
    assert_eq!(actual, header);
    let mut mask = [0; 4];
    peer.read_exact(&mut mask).unwrap();
    let mut bytes = vec![0; payload.len()];
    peer.read_exact(&mut bytes).unwrap();
    for (byte, key) in bytes.iter_mut().zip(mask.iter().cycle()) {
        *byte ^= key;
    }
    assert_eq!(bytes, payload);
    mask
}

fn exchange((client, mut peer): (impl Read + Write, impl Read + Write + Send)) -> String {
    let text = "é".repeat(63);
    let binary: Vec<u8> = (0..=255).cycle().take(65536).collect();
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let key = answer(&mut peer, b"\x81\x02hi", |s| s);
            let a = masked(&mut peer, &[0x81, 0xfe, 0, 126], text.as_bytes());
            peer.write_all(&[0x81, 126, 0, 126]).unwrap();
            peer.write_all(text.as_bytes()).unwrap();
            let b = masked(&mut peer, &[0x82, 0xff, 0, 0, 0, 0, 0, 1, 0, 0], &binary);
            peer.write_all(&[0x82, 127, 0, 0, 0, 0, 0, 1, 0, 0])
                .unwrap();
            peer.write_all(&binary).unwrap();
            peer.write_all(b"\x01\x01\xe2\x89\x02!?\x8a\x00").unwrap();
            peer.flush().unwrap();
            // No continuation until the matching masked Pong has arrived.
            let c = masked(&mut peer, &[0x8a, 0x82], b"!?");
            assert!(a != b || b != c);
            peer.write_all(b"\x80\x02\x82\xac\x88\x05\x03\xe8bye")
                .unwrap();
            peer.flush().unwrap();
            masked(&mut peer, &[0x88, 0x85], b"\x03\xe8bye");
            key
        });
        let mut socket = open(client, 65536).unwrap();
        assert_eq!(socket.read(), Ok(Some(Message::Text("hi".into()))));
        socket.write_text(&text).unwrap();
        assert_eq!(socket.read(), Ok(Some(Message::Text(text.clone()))));
        socket.write_binary(&binary).unwrap();
        assert_eq!(socket.read(), Ok(Some(Message::Binary(binary.clone()))));
        assert_eq!(socket.read(), Ok(Some(Message::Text("€".into()))));
        assert_eq!(socket.read(), Ok(None));
        assert!(matches!(socket.state, State::Closed));
        assert_eq!(socket.read(), Ok(None));
        assert_eq!(socket.write_text("no"), Err(Error::Closed));
        server.join().unwrap()
    })
}

type Socket = Duplex<Stream<TcpStream>>;
const SMALL_LIMIT: usize = 4;

fn scripted(
    frames: &[u8],
    change: impl FnOnce(String) -> String + Send,
) -> (Result<Socket, Error>, TcpStream) {
    let (client, mut peer) = loopback();
    let result = thread::scope(|scope| {
        let server = &mut peer;
        scope.spawn(move || answer(server, frames, change));
        let stream = Stream {
            inner: client,
            error: None,
            reading: None,
        };
        open(stream, SMALL_LIMIT)
    });
    (result, peer)
}

fn upgrade_fields() {
    let head = request(HOST, "/", Some(("X-Access-Token", b"test-only")), "key").unwrap();
    assert!(head.ends_with(b"X-Access-Token: test-only\r\n\r\n"));
    let (socket, _peer) = scripted(b"\x82\x01x", |s| {
        s.replace(
            "\r\n\r\n",
            "\r\nCache-Control: no-store\r\nX-Info: ok\r\n\r\n",
        )
    });
    assert_eq!(
        socket.unwrap().read(),
        Ok(Some(Message::Binary(vec![b'x'])))
    );
}

fn rejected_upgrades() {
    // RFC 6455 section 1.3, independent of the loopback server's calculation.
    assert_eq!(
        accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    for (from, to) in [
        ("101", "302"),
        ("UpGrAdE", "not-upgrade"),
        ("WebSocket\r\n", "websocket2\r\n"),
        ("Accept: ", "Accept: Bearer test-only"),
        ("\r\n\r\n", "\r\nSec-WebSocket-Extensions: deflate\r\n\r\n"),
        ("\r\n\r\n", "\r\nSec-WebSocket-Protocol: surprise\r\n\r\n"),
        ("\r\n\r\n", "\r\nSet-Cookie: session=bad\r\n\r\n"),
        ("\r\n\r\n", "\r\nX-User-Id: bad\r\n\r\n"),
        ("\r\n\r\n", "\r\nAuthorization: Bearer test-only\r\n\r\n"),
        ("\r\n\r\n", "\r\nBad Field: invalid\r\n\r\n"),
    ] {
        let (result, _) = scripted(&[], |s| s.replacen(from, to, 1));
        assert_eq!(result.err(), Some(Error::Upgrade));
    }
    let (duplicate, _) = scripted(&[], |s| {
        let last = s.trim_end().lines().last().unwrap();
        format!("{}\r\n{last}\r\n\r\n", s.trim_end())
    });
    assert_eq!(duplicate.err(), Some(Error::Upgrade));
    for header in [
        "Idempotency-Key",
        "X-User-Id",
        "Cookie",
        "User-Agent",
        "Origin",
        "X-Forwarded-For",
        "Bad: Field",
        "X-Key\r\nHost",
        "Content-Length",
        "Host",
        "Sec-WebSocket-Key",
    ] {
        assert_eq!(
            request(HOST, "/", Some((header, b"x")), "key"),
            Err(Error::Upgrade)
        );
    }
    assert!(request(HOST, "/", Some((LOGIN.0, b"x\r\nX-User-Id: y")), "key").is_err());
}

fn bad_frames() {
    for (frames, error) in [
        (b"".as_slice(), Error::Eof),
        (b"\x81", Error::Truncated),
        (b"\x82\x03ab", Error::Truncated),
        (b"\x01\x00", Error::Truncated),
        (b"\x01\x01a\x88\x00", Error::CloseDuringMessage),
        (b"\x81\x80", Error::Protocol),
        (b"\xc2\x00", Error::Protocol),
        (b"\x83\x00", Error::Protocol),
        (b"\x80\x00", Error::Protocol),
        (b"\x02\x00\x81\x00", Error::Protocol),
        (b"\x81\x7e\0\x7d", Error::Protocol),
        (b"\x82\x7f\0\0\0\0\0\0\xff\xff", Error::Protocol),
        (b"\x82\x7f\x80\0\0\0\0\0\0\0", Error::Protocol),
        (b"\x09\x00", Error::Protocol),
        (b"\x8a\x7e", Error::Protocol),
        (b"\x88\x01x", Error::Protocol),
        (b"\x88\x02\x03\xed", Error::Protocol),
        (b"\x88\x03\x03\xe8\xff", Error::Utf8),
        (b"\x01\x01\xe2\x80\x01x", Error::Utf8),
        (b"\x81\x01\xf0", Error::Utf8),
    ] {
        let (socket, peer) = scripted(frames, |s| s);
        peer.shutdown(Shutdown::Write).unwrap();
        let mut socket = socket.unwrap();
        assert_eq!(socket.read(), Err(error), "{frames:?}");
        assert_eq!(socket.read(), Err(Error::Closed));
    }
}

fn bounds() {
    // The peer withholds the entire last payload and stays open. Reject its declaration now.
    for frames in [
        b"\x02\x03abc\x80\x02".as_slice(),
        b"\x82\x7f\x7f\xff\xff\xff\xff\xff\xff\xff",
    ] {
        let (socket, _peer) = scripted(frames, |s| s);
        assert_eq!(socket.unwrap().read(), Err(Error::TooLarge));
    }
    let (socket, mut peer) = scripted(b"\x02\x03abc\x89\x05hello\x80\x01d", |s| s);
    let mut socket = socket.unwrap();
    assert_eq!(socket.read(), Ok(Some(Message::Binary(b"abcd".to_vec()))));
    masked(&mut peer, &[0x8a, 0x85], b"hello");
    assert_eq!(socket.write_binary(&[0; 5]), Err(Error::TooLarge));
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);
}

proptest! {
    #[test]
    fn fragments_share_one_byte_limit(
        pieces in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..=3), 2..=5),
        text in any::<bool>(),
    ) {
        let mut opcode = if text { TEXT } else { BINARY };
        let mut frames = Vec::new();
        for (i, piece) in pieces.iter().enumerate() {
            if i + 1 == pieces.len() {
                opcode |= FIN;
            }
            frames.extend_from_slice(&[opcode, piece.len() as u8]);
            frames.extend_from_slice(piece);
            opcode = CONTINUATION;
        }
        let bytes = pieces.concat();
        let expected = if bytes.len() > SMALL_LIMIT {
            Err(Error::TooLarge)
        } else if text {
            String::from_utf8(bytes).map(Message::Text).map_err(|_| Error::Utf8)
        } else {
            Ok(Message::Binary(bytes))
        };
        let (socket, _peer) = scripted(&frames, |s| s);
        prop_assert_eq!(socket.unwrap().read(), expected.map(Some));
    }
}

fn cancellation() {
    fn wire(socket: &mut Socket) -> &mut Wire<Stream<TcpStream>> {
        let State::Open(wire) = &mut socket.state else {
            panic!("expected an open socket");
        };
        wire
    }

    let (socket, mut peer) = scripted(&[], |s| s);
    let mut socket = socket.unwrap();
    let cancelled = wire(&mut socket).cancelled.clone();
    let stream = wire(&mut socket).reader.get_mut();
    let stop = stream.inner.try_clone().unwrap();
    let (tx, rx) = mpsc::channel();
    stream.reading = Some(tx);
    let reader = thread::spawn(move || {
        assert_eq!(socket.read(), Err(Error::Cancelled));
        assert_eq!(socket.write_text("no"), Err(Error::Closed));
        assert!(matches!(socket.state, State::Failed));
    });
    rx.recv_timeout(WAIT).unwrap();
    cancelled.store(true, Ordering::Release);
    stop.shutdown(Shutdown::Both).unwrap();
    reader.join().unwrap();
    assert_eq!(peer.read(&mut [0]).unwrap(), 0);

    let (socket, _peer) = scripted(b"\x89\x00\x82\x00", |s| s);
    let mut socket = socket.unwrap();
    wire(&mut socket).cancelled.store(true, Ordering::Release);
    assert_eq!(socket.read(), Err(Error::Cancelled));

    let (socket, _peer) = scripted(&[], |s| s);
    let mut socket = socket.unwrap();
    wire(&mut socket)
        .reader
        .get_mut()
        .inner
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    assert_eq!(socket.read(), Err(Error::Deadline));

    // An interrupted read is final even when a retry could return more bytes. The
    // underlying diagnostic (which might include a credential) must not escape.
    let (socket, mut peer) = scripted(&[], |s| s);
    let mut socket = socket.unwrap();
    wire(&mut socket).reader.get_mut().error =
        Some(io::Error::new(ErrorKind::Interrupted, "Bearer test-only"));
    peer.write_all(b"\x81\x01x").unwrap();
    let error = socket.read().unwrap_err();
    assert_eq!(error, Error::Cancelled);
    assert!(!format!("{error:?}").contains("test-only"));
    assert_eq!(socket.read(), Err(Error::Closed));

    let (socket, _peer) = scripted(b"\x81\x01x", |s| s);
    let mut socket = socket.unwrap();
    wire(&mut socket).deadline = Instant::now();
    assert_eq!(socket.read(), Err(Error::Deadline));
}

#[test]
pub fn duplex() {
    assert_ne!(exchange(loopback()), exchange(tls()));
    upgrade_fields();
    rejected_upgrades();
    bad_frames();
    bounds();
    cancellation();
}
