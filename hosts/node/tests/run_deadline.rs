use core_base::fingerprint::{Id, Purpose};
use core_gate::effect::{OutsidePort, SendOutcome, WireRequest};
use core_pack_api::ContentHash;
use core_pack_api::runner::{self, RunnerInstance, RunnerStart, RunnerStep};
use host_node::outside::HttpPort;
use host_node::program::{fenced_runner, network_of};
use std::io::Read;
use std::net::TcpListener;
use std::time::{Duration, Instant};

#[test]
fn a_nested_budget_cannot_extend_the_parent_or_change_a_later_host_call() {
    let ordinary = Duration::from_secs(600);
    assert_eq!(runner::run_deadline(), None);
    runner::with_run_deadline(500, || {
        let end = runner::run_deadline().unwrap();
        runner::with_run_deadline(60_000, || assert_eq!(runner::run_deadline(), Some(end)));
        runner::with_run_deadline(0, || assert!(runner::run_expired()));
        assert_eq!(runner::run_deadline(), Some(end));
        assert_eq!(runner::limit_wait(Duration::ZERO), Duration::ZERO);
    });
    assert_eq!(runner::limit_wait(ordinary), ordinary);
}

#[test]
fn the_child_wait_ends_at_the_program_deadline() {
    let mut host = fenced_runner().unwrap();
    let code = b"while True: pass";
    let start = RunnerStart::new(
        ContentHash::of(code),
        vec![],
        runner::FENCE_IN_PROGRAM,
        vec![],
    );
    let began = Instant::now();
    let step = runner::with_run_deadline(500, || {
        host.start([0; 32], RunnerInstance::new([1; 32]), &start, code)
    });
    assert!(matches!(step, RunnerStep::OutOfBudget { .. }), "{step:?}");
    assert!(began.elapsed() < Duration::from_secs(3));
}

#[test]
fn a_dispatched_post_is_unknown_when_the_program_deadline_interrupts_the_read() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let destination = "local.test".to_string();
    let reach = [(destination.clone(), listener.local_addr().unwrap())];
    let port = HttpPort::new(network_of(&[], &reach, Duration::from_secs(10), 1024));
    let act = Id::of(Purpose::new("test.dispatch"), &[b"post"]);
    let request = WireRequest {
        act,
        number: 0,
        method: "POST".into(),
        path: "/save".into(),
        destination,
        query: vec![],
        headers: vec![],
        header: None,
        payload: b"write".to_vec(),
        is_look_up: false,
        within_ms: Some(10_000),
    };
    let wire = postcard::to_allocvec(&request).unwrap();
    // The connection is queued; the peer sends no response. Check the actual
    // bytes the host wrote after the timed-out send has closed its end.
    let began = Instant::now();
    let outcome = runner::with_run_deadline(500, || port.send(act, &wire));
    assert!(matches!(outcome, SendOutcome::Unknown));
    assert!(began.elapsed() < Duration::from_secs(3));
    let mut bytes = Vec::new();
    listener
        .accept()
        .unwrap()
        .0
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(bytes.ends_with(b"write"));
}
