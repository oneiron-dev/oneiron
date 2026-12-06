//! A normal, authorized read costs nine milliseconds between prompt and result.
use core_base::register::Name;
use core_gate::{CallId, CallReq, Times};
use core_rows::scope::Moment;
use proofs_host::{Machine, done, frame};

#[test]
fn receipt_records_dispatch_not_the_time_proof_was_requested() {
    let m = Machine::new();
    let mut h = m.open();
    let call = CallId::of(&[b"timing test"]);
    let challenge = h.challenge(call);
    let t = Times { authority: challenge.at, recording: challenge.at };
    let presented = h.gate().present_signing_key(call, t).unwrap();
    m.later(9);
    let verb = Name::new("people.read");
    let (_, receipt) = done(h.call(CallReq { call, verb: verb.clone(), input: frame(Vec::new()),
        place: core_vault::log::log_place(), presented, for_whom: None }), &verb);
    assert_eq!(receipt.at, Moment(m.now()));
}
