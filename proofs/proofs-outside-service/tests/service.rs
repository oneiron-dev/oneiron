//! The service's own doors, each through a plain socket of the standard library: what a route answers and what is
//! recorded, and the three ways a test tells it to fail.

use proofs_outside_service::{Answer, Mode, Route, Service};
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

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

/// A door: a service told to refuse takes no connection, and what it saw before stays readable.
#[test]
fn a_service_told_to_refuse_refuses_the_connection() {
    let mut service = Service::start(Vec::new());
    ask(&service, "GET / HTTP/1.1\r\n\r\n", ANSWERED).expect("an answer while it listens");
    service.refuse_connections();
    let refused = TcpStream::connect(service.address()).expect_err("nobody listens");
    assert_eq!(refused.kind(), ErrorKind::ConnectionRefused);
    assert_eq!(service.seen().len(), 1);
}

/// A door: a request that is taken and never answered is recorded, its route does not run, and the client reads
/// nothing until it gives up; the next request alone can be told so, and the one after is answered.
#[test]
fn a_request_taken_and_never_answered_is_recorded_and_no_route_runs() {
    let runs = Arc::new(AtomicUsize::new(0));
    let service = Service::start(counting(&runs));
    service.set_for_next(Mode::NeverAnswer);
    assert!(ask(&service, POST, GIVEN_UP).is_err(), "the client gives up with nothing read");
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
    assert!(ask(&service, POST, GIVEN_UP).is_err(), "the client gives up with nothing read");
    drop(service);
    assert_eq!(runs.load(Ordering::SeqCst), 1, "the route ran");
}
