//! Card T12 through the real Gate: what a port call answers (a read outside inside the act, its leaving recorded
//! first; an operation the verb did not declare), the envelope a send to people is bound to, and the login that is
//! in no answer. The pack, the far side and the host are the G1 cases' own.

use super::*;
use crate::core_body::part_b::secret::{PutArgs, PutDone};
use crate::effect::{reads_left_of};
use crate::types::ReceiptEnd;
use core_pack_api::FarAnswer;
use core_secret::broker::{Binding, Destination, Placement};

/// No kept login: the request leaves as it is.
const NO_LOGIN: Option<(Id, Id)> = None;

fn call_id(name: &str) -> CallId {
    CallId::of(&[name.as_bytes()])
}

/// A far side that answers in the contract's form.
fn far() -> Arc<Wire> {
    Arc::new(Wire { far_answer: true, ..Wire::default() })
}

/// The one address the test pack's envelope names.
fn bob() -> core_pack_api::Recipient {
    core_pack_api::Recipient { role: core_pack_api::RecipientRole::To, address: "bob@far.example".into() }
}

fn ends_of(gate: &Gate, call: CallId) -> Vec<ReceiptEnd> {
    receipts(gate).into_iter().filter(|r| r.call == call).map(|r| r.end).collect()
}

/// Card T12: the record that a read leaves is committed BEFORE it leaves, and it is "a record, never an order to
/// send again: after a stop of the machine it reads 'left, outcome unknown'". The machine stops while the request is
/// out; the vault is opened again and ticks: the record is there, the act never ended, and nothing is sent.
#[test]
fn t12_a_stop_of_the_machine_after_a_read_left_sends_nothing_at_open() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = Arc::new(Wire { stops: true, ..Wire::default() });
    let mut gate = installed_with(&dir, ports_with(&wire));
    let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&mut gate, "fetch", FETCH.as_str(), &(NO_LOGIN, false), home(), at(2_000))));
    assert!(stopped.is_err(), "the machine stopped while the read was out");
    assert_eq!(wire.sends(), 1, "the request had left");
    drop(gate);

    let after = far();
    let mut gate = open(&dir, at(3_000), ports_with(&after));
    for t in [3_100, 3_200, 3_300] {
        let report = gate.tick(at(t), TickBudget::default());
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }
    assert_eq!(after.sends(), 0, "`open` and the ticks send nothing from the record");
    let view = gate.store.snapshot();
    assert_eq!(reads_left_of(&view, &call_id("fetch")).len(), 1, "recorded before it left: left, outcome unknown");
    assert_eq!(ends_of(&gate, call_id("fetch")), [ReceiptEnd::ReadLeft], "the act itself never ended");
    assert!(view.get(&mark_key("fetched")).is_none());
}

/// DESIGN.md 3.16 and the mail design's gap mail-3: the broker places the kept login at the send and strips every
/// form of it from the BODY of the far side's answer before the answer is framed again. The far side says the login
/// back; the answer the body reads is still the contract's form and holds no byte of it, and neither does any row.
#[test]
fn t12_the_answer_of_a_request_that_used_a_login_holds_no_byte_of_the_login() {
    const TOKEN: &[u8] = b"stand-in-token-0001";
    let holds = |bytes: &[u8]| bytes.windows(TOKEN.len()).any(|w| w == TOKEN);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let wire = far();
    let mut gate = installed_with(&dir, ports_with(&wire));
    let account = Id::of(Purpose::new("test.gate.g1"), &[b"an account at the far side"]);
    // The purpose of the use is the name of the verb that asks.
    let binding = Binding { account, destination: Destination { host: FAR_HOST.into(), subdomains: false }, purpose: FETCH };
    let put = PutArgs { bindings: vec![binding], placement: Placement::BearerHeader, paid: false, value: TOKEN.to_vec() };
    let kept: PutDone = done_as(call(&mut gate, "put", "secret.put", &put, crate::open::vault_place(), at(2_000)));
    let (output, _) = done(call(&mut gate, "fetch", FETCH.as_str(), &(Some((kept.secret.0, account)), false), home(), at(2_100)));
    assert!(wire.sends.lock().expect("the far side's list").iter().any(|request| holds(request)), "the broker placed the login at the send");
    let answer = FarAnswer::read(&output).expect("the stripped answer still reads in the contract's form");
    assert_eq!(answer.status, 200);
    assert!(answer.body.starts_with(b"you sent Bearer ") && answer.body.ends_with(b" to /messages"), "the rest of the answer is whole");
    assert!(!holds(&answer.body) && !holds(&output), "no byte of the login in the body's hands");
    for (key, row) in gate.store.snapshot().raw_rows() {
        assert!(!holds(&row.body), "the row {key:?} holds the login");
    }
}
