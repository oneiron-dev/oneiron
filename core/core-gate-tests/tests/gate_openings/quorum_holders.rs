//! `checkin.quorum_holders` requires distinct live holders to settle a multi-holder ladder ask,
//! defaults to single-holder settlement at 0, and fails closed to `Some(u32::MAX)` when unreadable.

#[path = "../laboratory/mod.rs"]
mod laboratory;

use core_checkin::keys::QUORUM_HOLDERS;
use core_checkin::{AskState, AskTo, ProofKind, Reply, Settlement, read_ask};
use core_decls::setting::Value;
use core_gate::call::read_held;
use core_rows::store::{Batch, Draft};
use core_setting::{KIND_VALUE, SettingPlace, store_place, value_row_key};
use laboratory::*;

#[test]
fn quorum_holders_setting_requires_distinct_live_holders() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    let second = lab.second_owner("Bea");
    let writer = lab.let_in("Mina", &[WRITE]);
    lab.open_to(&writer, &WRITE);
    lab.asks_first(writer.person, true);

    let request = |lab: &mut Lab, tag: &str| {
        let wait = held(lab.call(&writer, WRITE, &tag)).0;
        let id = read_held(&lab.rows(), &wait).unwrap().0.ask;
        let ask = read_ask(&lab.rows(), id).unwrap().0;
        assert_eq!(ask.to, AskTo::Ladder);
        assert!(ask.rungs[0].people.contains(&lab.owner));
        assert!(ask.rungs[0].people.contains(&second.person));
        (wait, ask)
    };

    // Default (`checkin.quorum_holders = 0`): a single holder's yes settles immediately.
    let (wait, ask) = request(&mut lab, "default");
    assert_eq!(ask.proof.quorum, None);
    let (out, _) = done(lab.answer(OWNER, wait, Reply::ApproveOnce));
    assert_eq!(decode::<Option<Settlement>>(&out).unwrap().by, [lab.owner]);
    assert!(lab.tick().refused.is_empty());
    assert_eq!(lab.marked("default"), Some(writer.holder()));

    // With `checkin.quorum_holders = 2`: one holder's yes records a vote without settling or
    // landing the act; repeating from the same holder still holds; a second distinct live holder
    // settles the ask and lands the act.
    lab.set(QUORUM_HOLDERS, Value::Int(2));
    let (wait, ask) = request(&mut lab, "two");
    assert_eq!(ask.proof.quorum, Some(2));
    let (out, _) = done(lab.answer(OWNER, wait, Reply::ApproveOnce));
    assert_eq!(decode::<Option<Settlement>>(&out), None);
    assert!(lab.tick().refused.is_empty());
    let open = read_ask(&lab.rows(), ask.id).unwrap().0;
    assert_eq!(open.state, AskState::Open);
    assert_eq!(open.votes.get(&lab.owner), Some(&Reply::ApproveOnce));
    assert_eq!(lab.marked("two"), None);

    // Same holder answering again does not satisfy a quorum of two distinct live holders.
    let (dup_out, _) = done(lab.answer(OWNER, wait, Reply::ApproveOnce));
    assert_eq!(decode::<Option<Settlement>>(&dup_out), None);
    assert!(lab.tick().refused.is_empty());
    let still_open = read_ask(&lab.rows(), ask.id).unwrap().0;
    assert_eq!(still_open.state, AskState::Open);
    assert_eq!(still_open.votes.len(), 1);
    assert_eq!(lab.marked("two"), None);

    // Second distinct live holder settles the ask and lands the act.
    let (out, _) = done(lab.answer(&second, wait, Reply::ApproveOnce));
    let settled = decode::<Option<Settlement>>(&out).expect("second live holder settles quorum");
    assert_eq!(settled.proof, Some(ProofKind::Quorum));
    assert_eq!(settled.by.len(), 2);
    assert!(settled.by.contains(&lab.owner));
    assert!(settled.by.contains(&second.person));
    assert!(lab.tick().refused.is_empty());
    assert_eq!(lab.marked("two"), Some(writer.holder()));

    // Unreadable/corrupted `checkin.quorum_holders` row fails closed to `Some(u32::MAX)` so a
    // single holder (or even both live holders) cannot settle the ask.
    let place = SettingPlace::Vault;
    lab.plant(Batch::new().put(Draft::new(
        value_row_key(&QUORUM_HOLDERS, &place),
        KIND_VALUE,
        store_place(&place),
        Vec::new(),
    )));
    let (wait, ask) = request(&mut lab, "unreadable");
    assert_eq!(ask.proof.quorum, Some(u32::MAX));
    let (out, _) = done(lab.answer(OWNER, wait, Reply::ApproveOnce));
    assert_eq!(decode::<Option<Settlement>>(&out), None);
    assert!(lab.tick().refused.is_empty());
    let open = read_ask(&lab.rows(), ask.id).unwrap().0;
    assert_eq!(open.state, AskState::Open);
    assert_eq!(lab.marked("unreadable"), None);

    let (out2, _) = done(lab.answer(&second, wait, Reply::ApproveOnce));
    assert_eq!(decode::<Option<Settlement>>(&out2), None);
    assert!(lab.tick().refused.is_empty());
    let still_open = read_ask(&lab.rows(), ask.id).unwrap().0;
    assert_eq!(still_open.state, AskState::Open);
    assert_eq!(lab.marked("unreadable"), None);
}
