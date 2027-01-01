//! The paid act: one create under one exact hold, and what becomes of an attempt whose create nobody can vouch for
//! (CS-9, CS-10, CS-12).

use crate::bench::*;
use crate::far::{Fault, On};
use crate::pay::Paying;
use core_gate::meter::{End, Stage};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use pack_compute_scheduler::forms::rent::{RentState, UpOutcome, UpTold};
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored::{self, Kept};
use pack_compute_scheduler::forms::{
    AttemptPhase, BoxUsageRow, Closed, DomainRow, DomainStatus, LeaseRow, LeaseStateRow, PermitRow,
    Route, RouteRow, V1, encode, kit::idem,
};
use pack_compute_scheduler::names::{key, op, unit, verb, words};
use proofs_host::models::id;

/// An order of the Owner's, chosen for and not paid yet.
pub fn chosen(b: &mut Bench, name: &str) -> PermitRow {
    let args = b.order_args(name);
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    b.pass();
    let permit = attempt(b, name);
    assert_eq!(permit.phase, AttemptPhase::Issuing);
    permit
}

/// The same, paid; its create leaves with the next pass.
pub fn paid(b: &mut Bench, name: &str) -> PermitRow {
    let permit = chosen(b, name);
    Paying::of(b, &permit).pay(b).expect("the act pays");
    attempt(b, name)
}

fn stage(b: &mut Bench, effect: Id) -> Stage {
    let read =
        b.v.with_gate(|gate, times| gate.read_metered(effect, times));
    read.unwrap().expect("a hold was made").stage
}

pub fn lease_of(b: &mut Bench) -> (LeaseRow, LeaseStateRow, BoxUsageRow) {
    let lease = b.rows::<LeaseRow>().pop().expect("a lease").1;
    let state = b.row(&stored::lease_state(&lease.lease)).unwrap().1;
    let made = b.row(&stored::box_usage(&lease.create_key)).unwrap().1;
    (lease, state, made)
}

#[test]
fn a_chosen_attempt_is_paid_once_and_makes_one_box() {
    let mut b = Bench::attested();
    let before = chosen(&mut b, "one");
    let paying = Paying::of(&mut b, &before);
    let held = paying.hold(&mut b).unwrap();
    let said = paying.call(&mut b, &held).unwrap();
    let permit = attempt(&mut b, "one");
    assert_eq!(permit.phase, AttemptPhase::Requested);
    let meter = permit.meter.expect("its hold");
    assert_eq!(
        (meter.line, meter.hold, Some(meter.effect)),
        (held.lease.line.0, held.lease.hold.0, before.effect)
    );
    let locked = |b: &mut Bench| {
        b.rows::<DomainRow>()
            .iter()
            .any(|(_, one)| one.locked_by.is_some())
    };
    assert!(!locked(&mut b));
    let route = b.row::<RouteRow>(&stored::route(&permit.key)).unwrap().1;
    assert_eq!(route.to, Route::RemoteCompute { permit_round: 0 });
    let (lease, state, made) = lease_of(&mut b);
    assert_eq!((state.state, state.done), (RentState::Requested, false));
    assert_eq!((made.maximum, made.resource), (lease.maximum, None));
    assert_eq!(b.far.asked(On::Create), 0);

    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Active);
    let (_, state, made) = lease_of(&mut b);
    assert!(
        matches!(state.state, RentState::Starting { .. }),
        "{state:?}"
    );
    assert_eq!(made.resource.unwrap().create_key, lease.create_key);

    // The same act again is the same answer. Nothing more is held, asked for or told.
    let permit = attempt(&mut b, "one");
    assert_eq!(paying.call(&mut b, &held), Ok(said));
    b.pass();
    assert_eq!(attempt(&mut b, "one"), permit);
    assert_eq!(b.far.asked(On::Create), 1);
    assert_eq!(b.rows::<LeaseRow>().len(), 1);

    // Its money stays held until the issuer charges it, and then the attempt is over.
    let effect = permit.effect.unwrap();
    assert_eq!(stage(&mut b, effect), Stage::Accepted);
}

/// One part of the act at a time is another than what was chosen. Nothing leaves, and nothing is written.
#[test]
fn an_act_that_is_not_exactly_the_choice_pays_for_nothing() {
    type Change = fn(&mut Paying);
    let changes: [(&str, Change, Name); 9] = [
        ("amount", |p| p.amount -= 1, words::LINE_MISMATCH),
        (
            "account",
            |p| p.account = "another".into(),
            words::LINE_MISMATCH,
        ),
        (
            "provider",
            |p| p.provider = Name::new("provider.other"),
            words::LINE_MISMATCH,
        ),
        ("round", |p| p.args.round += 1, words::BUSY),
        (
            "digest",
            |p| p.args.offer_digest = id("x"),
            words::OFFER_CHANGED,
        ),
        ("effect", |p| p.args.effect = id("x"), words::OFFER_CHANGED),
        (
            "revision",
            |p| p.args.permit_rev.version = id("x"),
            words::STALE_ROW,
        ),
        ("order", |p| p.args.key.order = id("x"), words::NOT_FOUND),
        ("version", |p| p.args.v = 2, words::BAD_FORM),
    ];
    side_by_side(changes, |(what, change, word)| {
        let mut b = Bench::attested();
        let permit = chosen(&mut b, "one");
        let mut paying = Paying::of(&mut b, &permit);
        change(&mut paying);
        assert_eq!(paying.pay(&mut b), Err(word), "{what}");
        b.v.ticks_and_refusals(2);
        assert_eq!(attempt(&mut b, "one"), permit, "{what}");
        assert_eq!(
            (b.far.asked(On::Create), b.rows::<LeaseRow>().len()),
            (0, 0)
        );
    });
    // A verb pays in its own unit, and the line is in another.
    let mut b = Bench::attested();
    let permit = chosen(&mut b, "one");
    for other in [verb::LEASE_RENT_CREDIT_JPY, verb::LEASE_RENT_SECONDS] {
        let paying = Paying {
            verb: other,
            ..Paying::of(&mut b, &permit)
        };
        assert!(paying.pay(&mut b).is_err());
    }
    // With no hold there is nothing to pay from.
    let args = Paying::of(&mut b, &permit).args;
    b.owner(verb::LEASE_RENT_CREDIT_USD, &args);
    b.pass();
    assert_eq!(b.far.asked(On::Create), 0);
}

/// What the Owner takes back between the hold and the act stops the act, and the hold goes back.
#[test]
fn what_is_tightened_after_the_hold_is_not_paid() {
    // A hold stands on the rows it was made under: once one of them is another, the Gate lets nothing be paid from it.
    let unavailable = || Name::new("gate.meter_unavailable");
    type Change = fn(&mut Bench);
    let changes: [(Change, Name); 4] = [
        (
            |b| b.v.put_setting(key::ENABLED, Value::Bool(false)),
            words::OFF,
        ),
        (
            |b| {
                b.v.put_setting(key::PROVIDERS_ALLOWED, Value::List(Vec::new()))
            },
            words::PROVIDER_NOT_ALLOWED,
        ),
        (
            |b| {
                let drain = ProviderDrainArgs {
                    v: V1,
                    provider: STANDIN,
                };
                b.owner(verb::PROVIDER_DRAIN, &drain);
            },
            unavailable(),
        ),
        (
            |b| {
                let policy_rev = b.revision(stored::policy(&id("policy"), 1));
                let revoke = PolicyRevokeArgs {
                    v: V1,
                    policy: id("policy"),
                    policy_rev,
                };
                assert_eq!(b.owner(verb::POLICY_REVOKE, &revoke), words::RECORDED);
            },
            unavailable(),
        ),
    ];
    side_by_side(changes, |(change, word)| {
        let mut b = Bench::attested();
        let permit = chosen(&mut b, "one");
        let paying = Paying::of(&mut b, &permit);
        let held = paying.hold(&mut b).unwrap();
        change(&mut b);
        assert_eq!(paying.call(&mut b, &held), Err(word));
        b.give_back(permit.effect.unwrap());
        b.pass();
        assert_eq!(b.far.asked(On::Create), 0);
        assert!(b.rows::<LeaseRow>().is_empty());
    });
}

/// A create that may have been taken: its money stays held, and no other account is asked, however long it takes.
#[test]
fn a_create_nobody_can_vouch_for_keeps_its_hold_and_its_attempt() {
    side_by_side([Fault::Status(409), Fault::Status(503)], |fault| {
        let mut b = Bench::attested();
        let permit = paid(&mut b, "one");
        b.far.far().lay(On::Create, fault);
        b.pass();
        b.pass();
        let now = attempt(&mut b, "one");
        // Of an answer with a 5xx the core itself says nothing yet: it looks the create up first.
        let phase = match fault {
            Fault::Status(503) => AttemptPhase::Requested,
            _ => AttemptPhase::Doubt,
        };
        assert_eq!((now.phase, now.round), (phase, 0), "{fault:?}");
        let (_, _, made) = lease_of(&mut b);
        assert_eq!((made.closed, made.gone_at), (None, None));
        let effect = permit.effect.unwrap();
        assert!(matches!(
            stage(&mut b, effect),
            Stage::Unknown | Stage::Accepted
        ));
        b.v.machine.later(HOUR);
        b.pass();
        assert_eq!(attempt(&mut b, "one").effect, permit.effect);
        assert!(b.far.asked(On::Create) <= 1, "{fault:?}");
    });
}

/// The provider took the create and its reply was lost: it is looked up under its key, and never made again.
#[test]
fn a_lost_reply_is_looked_up_and_makes_no_second_box() {
    let mut b = Bench::attested();
    paid(&mut b, "one");
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.pass();
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Active);
    assert_eq!(b.far.asked(On::Create), 1);
    assert_eq!(
        b.far
            .far()
            .books
            .values()
            .map(|book| book.boxes.len())
            .sum::<usize>(),
        1
    );
}

/// The core stops the create before it leaves, since the line was capped below the hold. The provider's word frees
/// nothing; the issuer's does, and then the other account is asked.
#[test]
fn a_create_that_never_left_is_chosen_for_again_once_its_hold_is_back() {
    let mut b = Bench::attested();
    let permit = paid(&mut b, "one");
    let offer = permit.plan.clone().unwrap();
    let first = b
        .accounts
        .iter()
        .position(|one| one.id == offer.account)
        .unwrap();
    let line = b.accounts[first].line;
    b.v.put_setting_at(
        core_line::KEY_CAP,
        core_line::cap_place(&line),
        Value::Int(1),
    );
    b.pass();
    b.pass();
    let now = attempt(&mut b, "one");
    assert_eq!((now.phase, now.round), (AttemptPhase::AwaitInvoice, 0));
    assert_eq!(lease_of(&mut b).1.state, RentState::NeverCreated);
    assert_eq!(b.far.asked(On::Create), 0);

    b.give_back(permit.effect.unwrap());
    b.pass();
    let now = attempt(&mut b, "one");
    assert_eq!((now.phase, now.round), (AttemptPhase::Issuing, 1));
    assert_eq!(now.plan.as_ref().unwrap().account, b.accounts[1 - first].id);
    assert_eq!(now.rejected[0].word, words::NEVER_CREATED);
    assert!(b.row::<RouteRow>(&stored::route(&now.key)).is_none());
    assert!(matches!(
        lease_of(&mut b).2.closed,
        Some(Closed::Returned { .. })
    ));
    Paying::of(&mut b, &now).pay(&mut b).unwrap();
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Active);
    assert_eq!(b.far.asked(On::Create), 1);
}

/// The provider refused for good: the attempt waits for the issuer, and is over once the hold is charged.
#[test]
fn a_refused_create_is_over_once_the_issuer_closed_its_hold() {
    let mut b = Bench::attested();
    let permit = paid(&mut b, "one");
    b.far.far().lay(On::Create, Fault::Refuses);
    b.pass();
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::AwaitInvoice);
    assert!(matches!(
        lease_of(&mut b).1.state,
        RentState::Refused { .. }
    ));
    let effect = permit.effect.unwrap();
    let end = End::Invoiced {
        evidence: id("no charge"),
        amount: 0,
    };
    assert_eq!(b.close(effect, end.clone()), Ok(()));
    assert_eq!(b.close(effect, end), Ok(()));
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Finished);
    assert!(matches!(
        lease_of(&mut b).2.closed,
        Some(Closed::Charged { .. })
    ));
}

/// The word on a create is the asked provider's alone, said in its own act. Everybody else is refused, whatever he
/// writes, and nothing moves.
#[test]
fn a_word_on_a_create_from_anybody_else_is_refused() {
    let mut b = Bench::attested();
    let permit = paid(&mut b, "one");
    let (_, _, made) = lease_of(&mut b);
    let account = b.rows::<pack_compute_scheduler::forms::AccountRow>();
    let account = &account
        .iter()
        .find(|(_, one)| one.account == made.account)
        .unwrap()
        .1;
    let told = UpTold {
        v: V1,
        ctx: pack_compute_scheduler::offer::ctx(&home(), account),
        create_key: made.create_key,
        effect: made.effect,
        offer_digest: idem::offer_digest(permit.plan.as_ref().unwrap()),
        intent_id: id("made up"),
        outcome: UpOutcome::DefinitelyUnsent,
        word: None,
        resource: None,
        as_of: core_pack_api::rows::scope::Moment(b.v.now()),
        evidence: id("made up"),
    };
    let said = b.v.owner_answer(verb::RENT_TOLD, &told, home());
    assert!(matches!(said, core_gate::types::CallAnswer::Refused { .. }));
    b.v.never_ask_for(core_pack_api::decls::checkin::classes::STANDING_GRANT_WORK);
    // Another pack, which the Owner himself set to it.
    let spoof = crate::spoof::Tell {
        operation: op::UP_TOLD.to_string(),
        told: encode(&told),
    };
    assert_eq!(b.owner(crate::spoof::TELL, &spoof), words::NOT_THE_PROVIDER);
    assert_eq!(attempt(&mut b, "one"), permit);
    assert_eq!(unit::USD_MICRO, permit.plan.unwrap().unit.name);
    assert!(
        b.rows::<DomainRow>()
            .iter()
            .all(|(_, one)| one.status == DomainStatus::Open)
    );
    let _ = LeaseRow::KIND;
}

/// The hold was made under fewer rows than the offer was approved under, under more, or under another version of one.
#[test]
fn a_hold_that_stands_on_other_rows_than_were_approved_pays_for_nothing() {
    type Change = fn(&mut Bench, &mut Paying);
    let changes: [(&str, Change, Option<Name>); 4] = [
        (
            "none",
            |_, p| p.restrictions.clear(),
            Some(words::LINE_MISMATCH),
        ),
        (
            "fewer",
            |_, p| drop(p.restrictions.pop()),
            Some(words::LINE_MISMATCH),
        ),
        (
            "more",
            |b, p| {
                let other = b.rows::<PermitRow>()[0].1.key;
                let other = b.revision(stored::permit(&other));
                p.restrictions.push(crate::pay::restriction(&other));
            },
            Some(words::LINE_MISMATCH),
        ),
        // The Gate itself makes no hold on a version that does not stand.
        (
            "another version",
            |_, p| p.restrictions[0].version = id("x"),
            None,
        ),
    ];
    side_by_side(changes, |(what, change, word)| {
        let mut b = Bench::attested();
        let permit = chosen(&mut b, "one");
        let mut paying = Paying::of(&mut b, &permit);
        assert!(paying.restrictions.len() > 1);
        change(&mut b, &mut paying);
        let said = paying.pay(&mut b).expect_err(what);
        assert!(word.is_none_or(|word| word == said), "{what}: {said}");
        b.v.ticks_and_refusals(2);
        assert_eq!(attempt(&mut b, "one"), permit, "{what}");
        assert_eq!(
            (b.far.asked(On::Create), b.rows::<LeaseRow>().len()),
            (0, 0)
        );
    });
}
