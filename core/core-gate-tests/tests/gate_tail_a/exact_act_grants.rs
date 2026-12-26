//! A body may insist on the exact Grants its act stands on (`CoreCalls::expect_grants`): asked for and not met, at the
//! entry or at the write, nothing lands; not asked for, another Grant that gives the power is as good.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_checkin::Reply;
use core_gate::call::{call_across_change, read_held, resume_held};
use core_gate::core_body::part_b::grant::{GIVE, TAKE_BACK};
use core_gate::open::vault_place;
use core_gate::words::POWER_ENDED;
use core_gate::{CallAnswer, CallReq, Gate};
use core_grant::fold::TakeBack;
use core_rows::store::{Row, View};
use laboratory::*;
use serde::Serialize;
use std::sync::{Arc, Mutex};

const PROBE: Name = Name::new("probe");
const WRITE: Name = Name::new("probe.write");
const ITEM: Name = Name::new("probe.item");

/// The Grants the body asks for, in order; `None`: it does not ask.
type Expected = Arc<Mutex<Option<Vec<Id>>>>;

fn vault() -> (Lab, Expected) {
    let expected = Expected::default();
    let asked = expected.clone();
    let mut d = declared(PROBE, &[]);
    d.kinds = vec![table(&ITEM)];
    d.verbs = vec![writes(&PROBE, &WRITE)];
    let pack = pack_of(d, move |run| {
        if let Some(ids) = asked.lock().unwrap().as_deref() {
            // Even a body that ignores the error must not land its batch.
            let _ = run.core.expect_grants(ids);
        }
        Ok(run.put(&ITEM, &run.cx.act))
    });
    (Lab::with_packs(vec![pack]), expected)
}

/// The act landed under exactly these Grants (`Some`), or was refused and left the row as it was.
#[track_caller]
fn check(lab: &Lab, answer: CallAnswer, before: &Option<Row>, under: Option<&[Id]>) {
    let now = lab.rows().get(&item(&ITEM));
    match under {
        Some(ids) => {
            assert_eq!(done(answer).1.under, ids);
            assert_ne!(now, *before);
        }
        None => {
            assert_eq!(refused(answer).word, POWER_ENDED);
            assert_eq!(now, *before);
        }
    }
}

/// The Owner's call, not proved yet.
fn ready(lab: &mut Lab, verb: Name, args: &impl Serialize) -> CallReq {
    let frame = lab.frame(&verb, encode(args), vault_place());
    lab.request(verb, frame, vault_place())
}

#[test]
fn basis_is_opt_in() {
    let (mut lab, expected) = vault();
    let member = lab.let_in("Mina", &[]).holder();
    let (owner, given) = (lab.owner_grant().0, lab.give(member, &[WRITE]));
    let both = [owner, given.0];
    let ask = |ids: Option<&[Id]>| *expected.lock().unwrap() = ids.map(<[Id]>::to_vec);
    let cases: [(Option<&[Id]>, bool); 5] = [
        (None, true),
        (Some(&both), true),
        (Some(&[given.0, owner]), false),
        (Some(&[owner]), false),
        (Some(&[]), false),
    ];
    for (ids, lands) in cases {
        ask(ids);
        let before = lab.rows().get(&item(&ITEM));
        let answer = lab.call_for(OWNER, member, WRITE, &());
        check(&lab, answer, &before, lands.then_some(&both));
    }
    // The Grant is replaced by another of the same power while the act runs.
    let mut standing = given;
    for insists in [false, true] {
        let both = [owner, standing.0];
        ask(insists.then_some(&both));
        let before = lab.rows().get(&item(&ITEM));
        let mut take = ready(&mut lab, TAKE_BACK, &TakeBack { grant: standing });
        let mut give = ready(&mut lab, GIVE, &grant_of(member, &[WRITE]));
        let mut req = ready(&mut lab, WRITE, &());
        req.for_whom = Some(member);
        let t = lab.next();
        for req in [&mut take, &mut give, &mut req] {
            req.presented = lab.proof(OWNER, req.call, t);
        }
        let replace = |gate: &mut Gate| {
            done(gate.call(take, t));
            standing = granted(&done(gate.call(give, t)).1);
        };
        let answer = call_across_change(&mut lab.gate, req, t, |_| {}, replace);
        let now = [owner, standing.0];
        check(&lab, answer, &before, (!insists).then_some(&now));
    }
}

#[test]
fn held_basis_is_not_exchangeable() {
    let (mut lab, expected) = vault();
    let mina = lab.let_in("Mina", &[]);
    let mut grant = lab.give(mina.holder(), &[WRITE]);
    lab.asks_first(mina.person, true);
    for (replaced, insists) in [(false, true), (true, false), (true, true)] {
        let before = lab.rows().get(&item(&ITEM));
        *expected.lock().unwrap() = None;
        let held = held(lab.call(&mina, WRITE, &())).0;
        assert_eq!(read_held(&lab.rows(), &held).unwrap().0.under, [grant.0]);
        if replaced {
            lab.take_back(grant);
            grant = lab.give(mina.holder(), &[WRITE]);
        }
        done(lab.answer(OWNER, held, Reply::ApproveOnce));
        *expected.lock().unwrap() = insists.then(|| vec![grant.0]);
        let t = lab.next();
        let answer = resume_held(&mut lab.gate, held, t);
        let lands = !(replaced && insists);
        check(&lab, answer, &before, lands.then_some(&[grant.0]));
        assert!(read_held(&lab.rows(), &held).is_none());
    }
}
