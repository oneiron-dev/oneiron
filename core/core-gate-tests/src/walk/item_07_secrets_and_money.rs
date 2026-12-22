//! Item 7 of "What a bare node can do": "Keep a secret and use it for a caller through the broker;
//! reserve money that may leave against a line before the effect."
//!
//! The money is walked with the walk's paid test pack `walkpaid` (`test_pack.rs`): no core verb
//! that can make money leave is callable (`secret.use_paid` is routed to the Gate's hands).

use super::bench::*;
use super::test_pack::{self, BUY, PAID, UNIT};
use crate::Gate;
use crate::core_body::part_b::line::LineSeen;
use crate::core_body::part_b::secret::{PutArgs, PutDone};
use crate::open::Start;
use core_line::{LineId, LineSpec, Unit, UnitClass};
use core_machine::MachineId;
use core_secret::broker::{Binding, Destination, Placement};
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
