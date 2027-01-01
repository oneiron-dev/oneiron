use proofs_outside_service::{Answer, Authority, Mode, Route, Service, an_address_that_refuses};
use rustls::pki_types::CertificateDer;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(10);
const NAME: &str = "service.example";
const GET: &str = "GET / HTTP/1.1\r\n\r\n";
const POST: &str = "POST /things/7?fast=1 HTTP/1.1\r\nHost: service.example\r\n\
                    X-Made-Up: stand-in-token-0001\r\nContent-Length: 5\r\n\r\nhello";

fn client(service: &Service, request: &str) -> TcpStream {
    let mut socket = TcpStream::connect(service.address()).unwrap();
    socket.set_read_timeout(Some(WAIT)).unwrap();
    socket.write_all(request.as_bytes()).unwrap();
    socket
}

fn reply(mut socket: impl Read) -> String {
    let mut text = String::new();
    socket.read_to_string(&mut text).unwrap();
    text
}

fn held(service: &Service) -> TcpStream {
    let socket = client(service, POST);
    let deadline = Instant::now() + WAIT;
    while service.seen().is_empty() {
        assert!(Instant::now() < deadline, "request was never recorded");
        std::thread::yield_now();
    }
    socket
}

fn silent(socket: &mut TcpStream) {
    socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let error = socket.read(&mut [0]).expect_err("received data or EOF");
    assert!(matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{error}");
}

#[test]
fn route_order_recording_and_wire_responses() {
    let (ran, runs) = mpsc::channel();
    let mut service = Service::start(vec![
        Route::new("POST", "/things/*", move |seen| {
            ran.send(()).unwrap();
            Answer::new(201, [b"took ".as_slice(), &seen.body].concat())
        }),
        Route::new("POST", "/things/7", |_| panic!("second match")),
        Route::new("GET", "/raw", |_| Answer::as_written("malformed")),
    ]);
    let answer = reply(client(&service, POST));
    assert!(answer.starts_with("HTTP/1.1 201 ") && answer.ends_with("\r\n\r\ntook hello"), "{answer}");
    assert!(reply(client(&service, GET)).starts_with("HTTP/1.1 404 "));
    assert_eq!(reply(client(&service, "GET /raw HTTP/1.1\r\n\r\n")), "malformed");
    let seen = service.seen();
    assert_eq!(seen.len(), 3);
    assert_eq!((seen[0].method.as_str(), seen[0].path.as_str()), ("POST", "/things/7?fast=1"));
    assert_eq!(seen[0].body.as_slice(), b"hello");
    assert_eq!(seen[0].header("x-made-up"), Some("stand-in-token-0001"));
    assert_eq!(runs.try_recv(), Ok(()));
    assert_eq!(runs.try_recv(), Err(mpsc::TryRecvError::Empty));
    service.refuse_connections();
    assert_eq!(runs.try_recv(), Err(mpsc::TryRecvError::Disconnected));
    assert_eq!(service.seen(), seen);
    // The OS can reuse the service's port immediately.
    let refused = TcpStream::connect(an_address_that_refuses()).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
}

#[test]
fn timeout_modes_record_the_request_but_only_a_late_answer_runs_the_route() {
    for mode in [Mode::NeverAnswer, Mode::AnswerTooLate] {
        let (ran, runs) = mpsc::channel();
        let service = Service::start(vec![Route::new("POST", "/things/*", move |_| {
            ran.send(()).unwrap();
            Answer::new(201, "ok")
        })]);
        if mode == Mode::NeverAnswer {
            service.set_for_next(mode);
        } else {
            service.set(mode);
        }
        silent(&mut held(&service));
        assert_eq!(service.seen().len(), 1);
        if mode == Mode::NeverAnswer {
            assert_eq!(runs.try_recv(), Err(mpsc::TryRecvError::Empty));
            assert!(reply(client(&service, POST)).starts_with("HTTP/1.1 201 "));
            assert_eq!(service.seen().len(), 2);
        }
        drop(service);
        assert_eq!(runs.into_iter().count(), 1, "{mode:?}");
    }
}

fn session(service: &Service, ca: &Authority) -> std::io::Result<StreamOwned<ClientConnection, TcpStream>> {
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(ca.root())).unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap()
        .with_root_certificates(roots).with_no_client_auth();
    let mut conn = ClientConnection::new(Arc::new(config), NAME.try_into().unwrap()).unwrap();
    let mut socket = client(service, "");
    while conn.is_handshaking() {
        conn.complete_io(&mut socket)?;
    }
    Ok(StreamOwned::new(conn, socket))
}

fn stop(mut service: Service) -> mpsc::Receiver<Service> {
    let (send, stopped) = mpsc::channel();
    std::thread::spawn(move || {
        service.refuse_connections();
        let _ = send.send(service);
    });
    stopped
}

#[test]
fn stop_ends_open_connections_without_waiting_for_client_input() {
    for queued in [false, true] {
        let service = Service::start(Vec::new());
        service.set(Mode::NeverAnswer);
        let active = held(&service);
        let waiting = queued.then(|| client(&service, ""));
        let stopped = stop(service).recv_timeout(WAIT).unwrap();
        if let Some(mut waiting) = waiting {
            assert_eq!(waiting.read(&mut [0]).unwrap(), 0);
        }
        assert_eq!(stopped.seen().len(), 1);
        drop(active);
    }

    let ca = Authority::new();
    let service = Service::start_over_tls(Vec::new(), ca.certificate_for(NAME));
    let active = session(&service, &ca).unwrap();
    stop(service).recv_timeout(WAIT).unwrap();
    drop(active);
}

#[test]
fn stop_interrupts_the_active_socket_and_closes_the_waiter_after_the_route_returns() {
    let (release, held) = mpsc::channel();
    let (started, running) = mpsc::channel();
    let service = Service::start(vec![Route::new("GET", "/", move |_| {
        started.send(()).unwrap();
        held.recv_timeout(WAIT).unwrap();
        Answer::new(200, "late")
    })]);
    let mut active = client(&service, GET);
    running.recv_timeout(WAIT).unwrap();
    let mut waiting = client(&service, "");
    let stopped = stop(service);
    assert_eq!(active.read(&mut [0]).unwrap(), 0);
    silent(&mut waiting);
    release.send(()).unwrap();
    let service = stopped.recv_timeout(WAIT).unwrap();
    waiting.set_read_timeout(Some(WAIT)).unwrap();
    assert_eq!(waiting.read(&mut [0]).unwrap(), 0);
    assert_eq!(service.seen().len(), 1);
}

#[test]
fn a_live_session_does_not_consume_the_next_handshake_failure() {
    let ca = Authority::new();
    let service = Service::start_over_tls(Vec::new(), ca.certificate_for(NAME));
    let mut live = session(&service, &ca).unwrap();
    service.set_for_next(Mode::CloseInTheHandshake);
    live.write_all(GET.as_bytes()).unwrap();
    assert!(reply(live).starts_with("HTTP/1.1 404 "));
    assert!(session(&service, &ca).is_err());
    let _after = session(&service, &ca).unwrap();
    assert_eq!(service.seen().len(), 1);
    let failed = service.heard_without_a_session();
    assert_eq!(failed.len(), 1);
    assert!(!failed[0].is_empty());
}
