//! Item 7 of "What a bare node can do": "Keep a secret and use it for a caller through the broker;
//! reserve money that may leave against a line before the effect."
//!
//! The money is walked with the walk's paid test pack `walkpaid` (`test_pack.rs`): no core verb
//! that can make money leave is callable (`secret.use_paid` is routed to the Gate's hands).

use super::bench::*;
use super::test_pack::{self, BUY, PAID, UNIT, Wire};
use crate::Gate;
use crate::core_body::part_b::line::LineSeen;
use crate::core_body::part_b::secret::{PutArgs, PutDone, UseArgs};
use crate::effect::{LookUp, SendOutcome};
use crate::open::Start;
use crate::types::ReceiptEnd;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_secret::broker::{Binding, Destination, OutsideRequest, Placement};
use core_rows::store::View;
use std::sync::Arc;

/// A made-up value for the walk: never a real token.
const TOKEN: &[u8] = b"walk-trial-token-0123456789";

/// The binding of the walk's value. The broker takes the verb's name as the purpose it judges a
/// use under (gate-g7-12, gate-j1-6), so a value used by `secret.use` is bound under `secret.use`.
fn binding() -> Binding {
    Binding { account: id("the mail account"), destination: Destination { host: "mail.example".into(), subdomains: false }, purpose: crate::core_body::part_b::secret::USE }
}

fn no_row_holds(gate: &Gate, value: &[u8]) {
    for (key, row) in gate.store.snapshot().raw_rows() {
        assert!(!row.body.windows(value.len()).any(|w| w == value), "the row {key:?} holds the value");
    }
}

fn put_token(gate: &mut Gate, name: &str) -> PutDone {
    let me = owner(gate);
    let put = PutArgs { bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, value: TOKEN.to_vec() };
    done_as(call(gate, me, name, "secret.put", &put, vault_place(), at(2_000)))
}

/// 7.1 Keep a secret: the value in custody under a key the keystore saved first; a handle back;
/// no row holds the bytes.
#[test]
fn item_7_a_secret_is_kept() {
    let f = Folders::new();
    let mut gate = start_a(&f);
    let kept = put_token(&mut gate, "put");
    let key = core_rows::store::RowKey::by_id(core_secret::custody::TABLE_CUSTODY, kept.secret.0);
    let record: core_secret::CustodyRecord = gate.store.snapshot().get(&key).and_then(|r| r.read()).expect("the custody record");
    assert_eq!(record.state, core_secret::ValueState::Kept);
    assert!(record.versions.iter().all(|v| gate.keystore.holds_wrapping_key(&v.wrap)), "sealed under a key the keystore holds");
    assert!(gate.keystore.is_saved(), "the key was saved before the row named it");
    no_row_holds(&gate, TOKEN);
}

/// 7.2 Use it for a caller through the broker: the use leaves as an intent; the next tick sends it
/// once through the port the host filled for the core's use (`secret.outside_use`), the broker
/// placing the value in the request at that send only; the caller's answer and every row hold no
/// byte of it.
#[test]
fn item_7_a_secret_is_used_for_a_caller_through_the_broker() {
    let f = Folders::new();
    let wire = Arc::new(Wire::new(SendOutcome::Sent { answer: core_pack_api::FarAnswer { status: 200, body: b"queued".to_vec(), ..Default::default() }.encode() }, LookUp::CannotTell));
    let port = wire.clone();
    let mut gate = opened(open_with(&f, Start::OwnersKey, at(1_000), |a| {
        a.ports.outside.insert(crate::core_body::part_b::effects::OUTSIDE_USE, port);
    }));
    let me = owner(&gate);
    let kept = put_token(&mut gate, "put");
    let request = OutsideRequest { host: "mail.example".into(), method: "POST".into(), path: "/send".into() };
    let (output, receipt) = done(call(&mut gate, me, "use", "secret.use", &UseArgs { secret: kept.secret, binding: binding(), request }, vault_place(), at(2_100)));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten, "the request leaves as an intent");
    assert!(!output.windows(TOKEN.len()).any(|w| w == TOKEN), "the caller never sees the bytes");
    assert_eq!(wire.sends(), 0, "nothing leaves inside call");
    let report = gate.tick(at(3_000), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert_eq!(wire.sends(), 1, "sent once");
    let sent = crate::effect::WireRequest::read(&wire.last_request().expect("a send")).expect("the port is handed a wire request");
    assert!(sent.header.as_ref().is_some_and(|(_, v)| v.windows(TOKEN.len()).any(|w| w == TOKEN)), "placed by the broker at the send");
    no_row_holds(&gate, TOKEN);
}

fn start_a_with_walkpaid(f: &Folders) -> Gate {
    let mut gate = opened(open_with(f, Start::OwnersKey, at(1_000), |a| {
        a.compiled = vec![test_pack::paid_declaration()];
        a.bodies = vec![Arc::new(test_pack::PaidBody)];
    }));
    let me = owner(&gate);
    done(call_raw(&mut gate, me, "install", "pack.install", test_pack::paid_declaration().encode(), vault_place(), at(1_100)));
    done(call(&mut gate, me, "lift", "pack.lift_hold", &PAID, vault_place(), at(1_110)));
    gate
}

fn buy(gate: &mut Gate, name: &str, line: LineId, amount: u64, t: crate::Times) -> crate::CallAnswer {
    let me = owner(gate);
    let input = core_pack_api::ActInput { place: None, payer: Some(line.0), amount: Some(amount), args: encode(&name.to_string()), ..Default::default() }.encode();
    let r = req(gate, me, name, BUY.as_str(), input, home(), t);
    gate.call(r, t)
}

/// 7.3 Reserve money that may leave against a line before the effect: a line is opened (this
/// machine its issuer), and a paid verb's hold is committed in a commit of its own BEFORE the
/// act's commit; the line counts it as held.
#[test]
fn item_7_money_that_may_leave_is_reserved_against_a_line_before_the_effect() {
    let f = Folders::new();
    let mut gate = start_a_with_walkpaid(&f);
    let me = owner(&gate);
    let here = MachineId(gate.machine);
    let spec = LineSpec { payer: first_person(&gate).0, unit: Unit::new(UnitClass::Credit, UNIT), place: home(), issuer: Some(here) };
    let line: LineId = done_as(call(&mut gate, me, "line", "line.open", &spec, vault_place(), at(1_200)));
    let seq = gate.seq();
    let (_, act) = done(buy(&mut gate, "a coffee", line, 5, at(1_300)));
    assert_eq!(gate.seq(), seq + 2, "two commits: the hold, then the act");
    let mine: Vec<_> = receipts(&gate).into_iter().filter(|r| r.call == act.call).collect();
    let hold = mine.iter().find(|r| r.changed.iter().any(|k| k.table.as_str() == "line.hold")).expect("the hold's receipt");
    assert!(gate.store.snapshot().get(&crate::commit::receipt_key(&hold.id)).is_some());
    let hold_seq = gate.store.snapshot().get(&crate::commit::receipt_key(&hold.id)).map(|r| r.stamp.when);
    let act_seq = gate.store.snapshot().get(&crate::commit::receipt_key(&act.id)).map(|r| r.stamp.when);
    assert!(hold_seq <= act_seq, "the hold lands before the effect");
    // The effect is a commit inside the Store, so the act's own commit settles the hold (GA-7).
    let seen: LineSeen = done_as(call(&mut gate, me, "read line", "line.read", &line, vault_place(), at(1_400)));
    assert_eq!((seen.held, seen.spent), (0, 5), "the amount held before the effect, spent by it");
}

/// 7.4 with the line's default issuer, the home machine (step 3, 1.11: "the issuer, which is the
/// home unless the owner names another machine"): once the Owner has picked the home machine
/// (`machine.pick_home`, item 4: the rooting gives the first machine its Grant to hold the vault,
/// J3), a line opened with no issuer named has the home as its issuer, and a paid act holds and
/// spends on it.
///
/// By hand: the pick of the home. A vault made by `open` has no home machine until the Owner picks
/// one (item 4, "pick the home machine as open made the vault").
#[test]
fn item_7_a_line_opens_with_the_home_machine_as_its_issuer() {
    let f = Folders::new();
    let mut gate = start_a_with_walkpaid(&f);
    let me = owner(&gate);
    let here = MachineId(gate.machine);
    done(call(&mut gate, me, "home", "machine.pick_home", &crate::core_body::part_b::machine::MachineArgs { machine: here }, vault_place(), at(1_150)));
    let spec = LineSpec { payer: first_person(&gate).0, unit: Unit::new(UnitClass::Credit, UNIT), place: home(), issuer: None };
    let line: LineId = done_as(call(&mut gate, me, "line", "line.open", &spec, vault_place(), at(1_200)));
    let seen: LineSeen = done_as(call(&mut gate, me, "read line", "line.read", &line, vault_place(), at(1_210)));
    assert_eq!(seen.line.issuer, here, "the home machine is the issuer");
    done(buy(&mut gate, "a coffee", line, 5, at(1_300)));
    let seen: LineSeen = done_as(call(&mut gate, me, "read line again", "line.read", &line, vault_place(), at(1_400)));
    assert_eq!((seen.held, seen.spent), (0, 5));
}
