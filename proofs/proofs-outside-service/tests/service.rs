//! The service's own doors, each through a plain socket of the standard library: what a route answers and what is
//! recorded, and the three ways a test tells it to fail.

use proofs_outside_service::{Answer, Authority, Mode, Route, Service, an_address_that_refuses};
use rustls::pki_types::CertificateDer;
use rustls::{ClientConfig, ClientConnection, RootCertStore};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A client that waits long for an answer that comes, and a tenth of a second for one that never does.
const ANSWERED: Duration = Duration::from_secs(10);
const GIVEN_UP: Duration = Duration::from_millis(100);

/// Sends one request and reads until the far side closes or the client gives up after `patience`.
fn ask(service: &Service, request: &str, patience: Duration) -> std::io::Result<String> {
    let mut stream = TcpStream::connect(service.address())?;
    stream.set_read_timeout(Some(patience))?;
    stream.write_all(request.as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).map(|_| answer)
}

/// Sends one request, waits up to `ANSWERED` for the service to record it, then reads until the far side closes or
/// the client gives up after `patience`.
fn ask_taken(service: &Service, request: &str, patience: Duration) -> std::io::Result<String> {
    let before = service.seen().len();
    let mut stream = TcpStream::connect(service.address())?;
    stream.set_read_timeout(Some(patience))?;
    stream.write_all(request.as_bytes())?;
    let deadline = Instant::now() + ANSWERED;
    while service.seen().len() <= before {
        assert!(Instant::now() < deadline, "the service took the request");
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut answer = String::new();
    match stream.read_to_string(&mut answer) {
        Ok(_) => Ok(answer),
        Err(err) => {
            assert!(answer.is_empty(), "the client read nothing: {answer}");
            Err(err)
        }
    }
}

const POST: &str = "POST /things/7?fast=1 HTTP/1.1\r\nHost: service.example\r\nX-Made-Up: stand-in-token-0001\r\nContent-Length: 5\r\n\r\nhello";

/// A route that counts how often it ran.
fn counting(runs: &Arc<AtomicUsize>) -> Vec<Route> {
    let runs = runs.clone();
    vec![Route::new("POST", "/things/*", move |seen| {
        runs.fetch_add(1, Ordering::SeqCst);
        Answer::new(201, [b"took ".as_slice(), &seen.body].concat())
    })]
}

/// A door: the first route that matches answers, a request no route matches is answered 404, and every request is
/// recorded with its method, path, headers and body.
#[test]
fn a_route_answers_and_every_request_is_recorded() {
    let runs = Arc::new(AtomicUsize::new(0));
    let service = Service::start(counting(&runs));
    let answer = ask(&service, POST, ANSWERED).expect("an answer");
    assert!(answer.starts_with("HTTP/1.1 201 ") && answer.ends_with("\r\n\r\ntook hello"), "{answer}");
    assert!(ask(&service, "GET /elsewhere HTTP/1.1\r\n\r\n", ANSWERED).expect("an answer").starts_with("HTTP/1.1 404 "));
    let seen = service.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str(), seen[0].body.as_slice()), ("POST", "/things/7?fast=1", b"hello".as_slice()));
    assert_eq!(seen[0].header("x-made-up"), Some("stand-in-token-0001"));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
}

/// A door: a service told to refuse has stopped when the call returns (its thread has ended and let the listener
/// and the routes go: a route that nobody asks keeps one end of a channel, and the other end sees it dropped), and
/// what it saw before stays readable. Its own port is not dialled: the system may have handed it to another
/// socket by then. The address a test leads a refused connection to refuses one.
#[test]
fn a_service_told_to_refuse_has_stopped_and_the_address_that_refuses_refuses_a_connection() {
    let (kept_by_the_route, its_other_end) = mpsc::channel::<()>();
    let mut service = Service::start(vec![Route::new("GET", "/nobody-asks", move |_| Answer::new(200, format!("{kept_by_the_route:?}")))]);
    ask(&service, "GET / HTTP/1.1\r\n\r\n", ANSWERED).expect("an answer while it listens");
    assert_eq!(its_other_end.try_recv(), Err(mpsc::TryRecvError::Empty), "the thread runs and holds its routes");
    service.refuse_connections();
    assert_eq!(its_other_end.try_recv(), Err(mpsc::TryRecvError::Disconnected), "the thread has ended and let its routes go");
    assert_eq!(service.seen().len(), 1);
    let refused = TcpStream::connect(an_address_that_refuses()).expect_err("nobody listens");
    assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
}

/// A door: a request that is taken and never answered is recorded, its route does not run, and the client reads
/// nothing until it gives up; the next request alone can be told so, and the one after is answered.
#[test]
fn a_request_taken_and_never_answered_is_recorded_and_no_route_runs() {
    let runs = Arc::new(AtomicUsize::new(0));
    let service = Service::start(counting(&runs));
    service.set_for_next(Mode::NeverAnswer);
    let gave_up = ask_taken(&service, POST, GIVEN_UP).expect_err("the client gives up with nothing read");
    assert!(matches!(gave_up.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "gave up by timing out: {gave_up:?}");
    assert_eq!((service.seen().len(), runs.load(Ordering::SeqCst)), (1, 0));
    assert!(ask(&service, POST, ANSWERED).is_ok(), "the request after it is answered");
    assert_eq!((service.seen().len(), runs.load(Ordering::SeqCst)), (2, 1));
}

/// A door: an answer written after the client gave up ran its route (the far side did the work), and the client
/// read nothing of it.
#[test]
fn an_answer_written_too_late_ran_its_route_and_the_client_reads_nothing() {
    let runs = Arc::new(AtomicUsize::new(0));
    let service = Service::start(counting(&runs));
    service.set(Mode::AnswerTooLate);
    let gave_up = ask_taken(&service, POST, GIVEN_UP).expect_err("the client gives up with nothing read");
    assert!(matches!(gave_up.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "gave up by timing out: {gave_up:?}");
    drop(service);
    assert_eq!(runs.load(Ordering::SeqCst), 1, "the route ran");
}

const NAME: &str = "service.example";

/// A client's side of a TLS session with `service` that trusts `authority`, after its handshake: `Err` when the
/// handshake did not end well.
fn session_with(service: &Service, authority: &Authority) -> std::io::Result<(ClientConnection, TcpStream)> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(authority.root())).expect("the authority's certificate");
    let builder = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().expect("the provider's protocol versions");
    let settings = Arc::new(builder.with_root_certificates(roots).with_no_client_auth());
    let mut session = ClientConnection::new(settings, NAME.try_into().expect("a host's name")).expect("a client's side of a session");
    let mut socket = TcpStream::connect(service.address())?;
    socket.set_read_timeout(Some(ANSWERED))?;
    while session.is_handshaking() {
        session.complete_io(&mut socket)?;
    }
    Ok((session, socket))
}

/// Stops `service` on a thread of its own; true when it has stopped within the time a client waits for an answer.
fn stops(mut service: Service) -> bool {
    let (stopped, told) = mpsc::channel();
    std::thread::spawn(move || {
        service.refuse_connections();
        let _ = stopped.send(());
    });
    told.recv_timeout(ANSWERED).is_ok()
}

/// A door: stopping does not wait for a client. A client that is still connected (its request taken and never
/// answered; over TLS, its session made and no request sent) is cut off, and the service stops.
#[test]
fn stopping_cuts_off_a_client_that_is_still_connected() {
    let service = Service::start(Vec::new());
    service.set(Mode::NeverAnswer);
    let mut client = TcpStream::connect(service.address()).expect("a connection");
    client.write_all(POST.as_bytes()).expect("the request is written");
    while service.seen().is_empty() {
        std::thread::yield_now();
    }
    assert!(stops(service), "in the clear: the service stops while its client is connected");
    drop(client);

    let authority = Authority::new();
    let service = Service::start_over_tls(Vec::new(), authority.certificate_for(NAME));
    let client = session_with(&service, &authority).expect("a session");
    assert!(stops(service), "over TLS: the service stops while its client is connected");
    drop(client);
}

/// A door: stopping cuts off a client the service had not begun to serve, too. A second client connects while the
/// first is held; the stop ends the first, the service's thread takes the second and ends with it, and the second
/// reads the far side's close: no handle of its connection outlives the thread while the service's value lives.
#[test]
fn stopping_cuts_off_a_client_that_was_taken_after_the_stop_began() {
    let mut service = Service::start(Vec::new());
    service.set(Mode::NeverAnswer);
    let mut held = TcpStream::connect(service.address()).expect("a connection");
    held.write_all(POST.as_bytes()).expect("the request is written");
    while service.seen().is_empty() {
        std::thread::yield_now();
    }
    let mut waiting = TcpStream::connect(service.address()).expect("a second connection, not yet taken");
    waiting.set_read_timeout(Some(ANSWERED)).expect("a patience");
    service.refuse_connections();
    assert_eq!(waiting.read(&mut [0u8; 1]).ok(), Some(0), "the second client reads the close while the service's value lives");
    assert_eq!(service.seen().len(), 1, "its request was never read");
}

/// A door, and its limit: at its start a stop shuts down the one connection the service is serving, and nothing
/// else. The client being served reads the close while its route still runs; a client that waits behind it, not
/// yet taken, reads none for as long as the route runs (its read gives up), and reads its close when the stop has
/// returned.
#[test]
fn a_stop_shuts_the_connection_being_served_at_once_and_closes_a_client_that_waits_when_it_returns() {
    let ((release, held), (running, began)) = (mpsc::channel::<()>(), mpsc::channel());
    let route = Route::new("GET", "/held", move |_| {
        let _ = running.send(());
        let _ = held.recv_timeout(ANSWERED);
        Answer::new(200, "late")
    });
    let mut service = Service::start(vec![route]);
    let mut served = TcpStream::connect(service.address()).expect("a connection");
    served.write_all(b"GET /held HTTP/1.1\r\n\r\n").expect("the request is written");
    began.recv_timeout(ANSWERED).expect("the route runs");
    let mut waiting = TcpStream::connect(service.address()).expect("a second connection, not yet taken");
    let stopping = std::thread::spawn(move || {
        service.refuse_connections();
        service
    });
    served.set_read_timeout(Some(ANSWERED)).expect("a patience");
    assert_eq!(served.read(&mut [0u8; 1]).ok(), Some(0), "the client being served reads the close while its route runs");
    waiting.set_read_timeout(Some(GIVEN_UP)).expect("a patience");
    let while_the_route_runs = waiting.read(&mut [0u8; 1]).map_err(|gave_up| gave_up.kind());
    assert!(matches!(while_the_route_runs, Err(ErrorKind::WouldBlock | ErrorKind::TimedOut)), "the client that waits is not closed yet: {while_the_route_runs:?}");
    release.send(()).expect("the route is let go");
    let service = stopping.join().expect("the stop returns");
    waiting.set_read_timeout(Some(ANSWERED)).expect("a patience");
    assert_eq!(waiting.read(&mut [0u8; 1]).ok(), Some(0), "the client that waits reads the close when the stop has returned");
    assert_eq!(service.seen().len(), 1, "its request was never read");
}

/// A door: "close in the handshake" for the next request alone is spent by the next handshake, never by a request
/// of a session that was already made when the test said so; and it is spent: the handshake after it ends well.
#[test]
fn the_next_close_in_the_handshake_is_spent_by_a_handshake_and_not_by_a_session_already_made() {
    let authority = Authority::new();
    let service = Service::start_over_tls(Vec::new(), authority.certificate_for(NAME));
    let (mut session, mut socket) = session_with(&service, &authority).expect("a session");
    service.set_for_next(Mode::CloseInTheHandshake);
    let mut stream = rustls::Stream::new(&mut session, &mut socket);
    stream.write_all(b"GET / HTTP/1.1\r\n\r\n").expect("the request is written");
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert!(answer.starts_with("HTTP/1.1 404 "), "the session already made is answered: {answer}");
    assert!(session_with(&service, &authority).is_err(), "the next handshake is the one the service closes in");
    let after_it = session_with(&service, &authority);
    assert!(after_it.is_ok(), "the handshake after it ends well: the one close was spent");
    assert_eq!((service.seen().len(), service.heard_without_a_session().len()), (1, 1));
}
