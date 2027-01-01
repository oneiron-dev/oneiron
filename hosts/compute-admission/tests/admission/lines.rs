//! What the line, its cap, the older rents, the Owner's signed limits and the rows of the choice refuse BEFORE
//! anything is held (CS-3). In each case the same order would be paid without the one change.

use crate::bench::*;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use forms_compute::AttemptPhase;
use forms_compute::names::{key, unit, words};
use host_compute_admission::{Admitted, admit};
use pack_budget_presets::policy::{Class, Kind};
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{AccountRow, DomainRow, DomainStatus, PermitRow};
use proofs_host::UnitClass;
use proofs_host::models::id;

/// The pump and the door both say `word`, nothing is held, and no request leaves.
#[track_caller]
fn refused(b: &mut Bench, permit: &PermitRow, word: &Name) {
    let report = b.pump();
    assert_eq!(report.admitted, []);
    let missed: Vec<_> = report.missed.into_iter().collect();
    assert_eq!(missed.len(), 1, "{word}");
    assert_eq!((missed[0].0, &missed[0].1.word), (permit.key, word));
    assert_eq!(b.admit(&permit.key), Err(word.clone()));
    assert_eq!(b.holds(), []);
    b.nothing_moved();
}

#[test]
fn a_line_without_a_cap_or_of_another_class_or_shared_holds_nothing() {
    type Line = fn(&mut Bench);
    let cases: [(Line, Name); 4] = [
        (
            |b| b.accounts[0].line = b.line(UnitClass::Credit, unit::USD_MICRO, None),
            words::CAP_REACHED,
        ),
        // The name of its unit is the one of credit; its class is what it is.
        (
            |b| b.accounts[0].line = b.line(UnitClass::Cash, unit::USD_MICRO, Some(100_000_000)),
            words::LINE_MISMATCH,
        ),
        (|b| b.cap(b.accounts[0].line, 1), words::CAP_REACHED),
        (
            |b| {
                let line = Value::Text(b.accounts[0].line.0.to_hex());
                let at = format!("provider.standin/{}", b.accounts[1].id.to_hex());
                let older = Value::Map([(at, Value::List(vec![line]))].into());
                b.v.put_setting(Name::new("gpu.rent.accounts"), older);
            },
            words::UNMANAGED_OVERLAP,
        ),
    ];
    side_by_side(cases, |(line, word)| {
        let mut b = Bench::enrolled_as(line);
        let permit = b.chosen("one");
        refused(&mut b, &permit, &word);
    });
}

/// What was true at the choice and is not now.
#[test]
fn what_changed_since_the_choice_holds_nothing() {
    type Change = fn(&mut Bench, &PermitRow);
    let cases: [(Change, Name); 9] = [
        (
            |b, _| b.v.put_setting(key::ENABLED, Value::Bool(false)),
            words::OFF,
        ),
        (
            |b, _| {
                let at = stored::account(&STANDIN, &b.accounts[0].id);
                b.forge::<AccountRow>(&at, |one| one.label = "renamed".into());
            },
            words::OFFER_CHANGED,
        ),
        (
            |b, permit| {
                let at = stored::account(&STANDIN, &b.accounts[0].id);
                let rev = b.forge::<AccountRow>(&at, |one| one.enabled_for_create = false);
                let at = stored::permit(&permit.key);
                b.forge::<PermitRow>(&at, |one| {
                    let of_it = |old: &&mut forms_compute::Revision| old.row == rev.row;
                    *one.approved.iter_mut().find(of_it).unwrap() = rev.clone();
                });
            },
            words::ACCOUNT_OFF,
        ),
        (
            |b, permit| {
                let at = stored::permit(&permit.key);
                b.forge::<PermitRow>(&at, |one| one.effect = Some(id("another")));
            },
            words::OFFER_CHANGED,
        ),
        (
            |b, permit| {
                let at = stored::permit(&permit.key);
                b.forge::<PermitRow>(&at, |one| one.plan.as_mut().unwrap().maximum -= 1);
            },
            words::OFFER_CHANGED,
        ),
        (
            |b, permit| {
                let at = stored::permit(&permit.key);
                b.forge::<PermitRow>(&at, |one| drop(one.approved.pop()));
            },
            words::OFFER_CHANGED,
        ),
        // Nobody drew it: the clock alone.
        (
            |b, permit| {
                let plan = permit.plan.as_ref().unwrap();
                let over = plan.expires.0.min(plan.latest_accept.0);
                b.v.machine.later(over - b.v.now());
            },
            words::OFFER_EXPIRED,
        ),
        (
            |b, _| {
                let at = stored::domain(&id("billing-0"));
                b.forge::<DomainRow>(&at, |one| one.status = DomainStatus::Quarantined);
            },
            words::IN_DOUBT,
        ),
        (
            |b, _| {
                let at = stored::domain(&id("quota-0"));
                b.forge::<DomainRow>(&at, |one| one.locked_by.as_mut().unwrap().order = id("x"));
            },
            words::BUSY,
        ),
    ];
    side_by_side(cases, |(change, word)| {
        let mut b = Bench::enrolled();
        let permit = b.chosen("one");
        change(&mut b, &permit);
        refused(&mut b, &permit, &word);
    });
}

/// A limit counts what the lines already hold, a pause stops, and one that is over gives nothing.
#[test]
fn the_owners_signed_limits_bind_before_the_hold() {
    let most = {
        let mut b = Bench::enrolled();
        let permit = b.chosen("one");
        permit.plan.unwrap().maximum
    };
    type Sign = (Kind, u64);
    let cases: [(Vec<Sign>, Option<Name>); 5] = [
        (vec![(Kind::Authority, most)], None),
        (vec![(Kind::Authority, most - 1)], Some(words::CAP_REACHED)),
        (vec![(Kind::Ceiling, 10 * most)], Some(words::CAP_REACHED)),
        (vec![(Kind::Pause, 0)], Some(words::STOP_NEW)),
        (
            vec![(Kind::Authority, most), (Kind::Pause, 0)],
            Some(words::STOP_NEW),
        ),
    ];
    side_by_side(cases, |(signed, word)| {
        let mut b = Bench::enrolled();
        let permit = b.chosen("one");
        for (kind, cap) in signed {
            b.sign(Class::Credit, kind, cap);
        }
        let Some(word) = word else {
            let effect = permit.effect.unwrap();
            assert_eq!(b.admit(&permit.key), Ok(Admitted::Claimed { effect }));
            // The second would go over what the Owner signed for.
            b.pass();
            let next = b.chosen("two");
            assert_eq!(b.admit(&next.key), Err(words::CAP_REACHED));
            assert_eq!((b.on_line(0).1, b.holds().len()), (most, 1));
            return;
        };
        refused(&mut b, &permit, &word);
    });
}

/// A capped line is no word of the Owner's that it may be spent: without a signed Authority it holds nothing.
#[test]
fn a_capped_line_without_a_signed_authority_holds_nothing() {
    let mut b = Bench::unsigned_as(|_| {});
    let permit = b.chosen("one");
    refused(&mut b, &permit, &words::CAP_REACHED);
    let permit = b.attempt("one");
    b.sign(Class::Credit, Kind::Authority, 100_000_000);
    let effect = permit.effect.unwrap();
    assert_eq!(b.admit(&permit.key), Ok(Admitted::Claimed { effect }));
}

/// The row at the line's key says that it is another line.
#[test]
fn a_line_row_that_names_another_line_holds_nothing() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let (line, other) = (b.accounts[0].line, b.accounts[1].line);
    b.rewrite(&core_line::line_key(&line), |row| {
        let mut of: core_line::LineRow = row.read().expect("it reads");
        of.line = other;
        forms_compute::encode(&of)
    });
    assert_eq!(b.admit(&permit.key), Err(words::LINE_MISMATCH));
    b.nothing_moved();
}

#[test]
fn what_costs_cash_is_never_admitted_by_itself() {
    let (mut till, permit) = crate::cash::Till::waiting();
    let b = &mut till.b;
    assert_eq!(permit.phase, AttemptPhase::AwaitYes);
    assert_eq!(b.admit(&permit.key), Err(words::CASH_POSSIBLE));
    let report = b.pump();
    assert_eq!((report.admitted, report.missed), (vec![], vec![]));
    // Nor where its row says that it waits for the issuer.
    let at = stored::permit(&permit.key);
    b.forge::<PermitRow>(&at, |one| one.phase = AttemptPhase::Issuing);
    refused(b, &permit, &words::CASH_POSSIBLE);
}

/// Two issuers' ticks over the same attempt, and a tick for an attempt that is over, take nothing twice.
#[test]
fn an_attempt_is_taken_up_once() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let effect = permit.effect.unwrap();
    let proof = b.owners_proof();
    let (first, second) = b.v.with_gate(|gate, times| {
        let mut take = || admit(gate, &permit.key, times, &proof).map_err(|no| no.word);
        (take(), take())
    });
    assert_eq!(first, Ok(Admitted::Claimed { effect }));
    assert_eq!(second, Err(words::BUSY));
    b.pass();
    assert_eq!((b.holds().len(), b.creates()), (1, 1));
}
