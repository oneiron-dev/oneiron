//! How a hold closes (CS-12): on the provider's own last word, once for each effect, and never on a guess.

use crate::bench::*;
use crate::pay::Paying;
use crate::standin::{Fault, On};
use core_gate::meter::{End, Reconciliation, Stage};
use core_pack_api::base::fingerprint::Id;
use forms_compute::kit::{label, money};
use forms_compute::names::{verb, words};
use forms_compute::{AttemptPhase, V1};
use host_compute_admission::{
    Admitted, SettleDecision, TerminalEvidence, pump, reconcile, recover,
};
use pack_compute_scheduler::forms::seen::{LeaseDoneArgs, OrderCancelArgs};
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{BoxUsageRow, Closed, DomainRow, DomainStatus, PermitRow};
use proofs_host::models::id;

fn posted(b: &mut Bench, made: &BoxUsageRow, amount: u64) {
    let name = label::key_label(&made.create_key);
    let mut far = b.far.far();
    let now = far.now;
    let book = far.books.get_mut(WORKSPACES[0].1).unwrap();
    book.postings.push((name, amount, now));
}

fn status(b: &mut Bench) -> DomainStatus {
    let at = stored::domain(&id("billing-0"));
    b.row::<DomainRow>(&at).expect("the domain").status
}

fn says(b: &mut Bench, effect: Id, evidence: TerminalEvidence) -> SettleDecision {
    let said =
        b.v.with_gate(|gate, times| reconcile(gate, effect, &evidence, times));
    said.expect("the hold reads")
}

fn cancel(b: &mut Bench, permit: &PermitRow) {
    let args = OrderCancelArgs {
        v: V1,
        order: permit.key.order,
        why: words::CANCELLED,
    };
    assert_eq!(b.owner(verb::ORDER_CANCEL, &args), words::CANCELLED);
}

#[test]
fn two_leases_read_from_one_meter_close_each_on_its_own_evidence() {
    let mut b = Bench::enrolled();
    let both = [b.standing("one"), b.standing("two")];
    for made in &both {
        let args = LeaseDoneArgs {
            v: V1,
            lease: made.lease,
            lease_rev: b.revision(stored::lease_state(&made.lease)),
        };
        assert_eq!(b.owner(verb::LEASE_DONE, &args), words::DONE);
    }
    for ms in [MINUTE, MINUTE, MINUTE, 5 * MINUTE] {
        b.later(ms);
    }
    let [one, two] = both.map(|made| b.made(made.effect).invoice.expect("its posting"));
    assert!(one.last && two.last);
    assert_eq!(one.source, two.source, "one reading told of both");
    assert_ne!(one.evidence, two.evidence);
    let report = b.pump();
    assert_eq!(
        (report.settled.len(), report.recovered.in_doubt),
        (2, vec![])
    );
    let (_, held, spent) = b.on_line(0);
    assert_eq!((held, spent), (0, one.amount + two.amount));
    b.pass();
    let closed = b.rows::<BoxUsageRow>().into_iter();
    assert!(
        closed
            .into_iter()
            .all(|one| matches!(one.closed, Some(Closed::Charged { .. })))
    );
}

#[test]
fn more_than_was_held_is_written_down_and_shuts_the_balance() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    posted(&mut b, &made, made.maximum + 1);
    b.finish(&made);
    let invoice = b.made(made.effect).invoice.expect("what was posted");
    let (evidence, reported) = (invoice.evidence, invoice.amount);
    assert!(reported > made.maximum);
    let more = SettleDecision::Excess(Reconciliation::Excess { evidence, reported });
    let report = b.pump();
    assert_eq!(report.settled, [(made.effect, more)]);
    let read = b.read(made.effect).unwrap();
    assert_eq!(read.stage, Stage::Settled);
    // All of what was asked for is spent on the line, the part above the hold too.
    let (_, held, spent) = b.on_line(0);
    assert_eq!((held, spent), (0, reported));
    b.pass();
    let closed = b.made(made.effect).closed;
    assert!(matches!(closed, Some(Closed::Disputed { amount, .. }) if amount == reported));
    assert_eq!(status(&mut b), DomainStatus::Quarantined);
    // It is over: said again, it changes nothing.
    let report = b.pump();
    assert!(report.settled.is_empty() && report.recovered.in_doubt.is_empty());
    assert_eq!(b.read(made.effect).unwrap(), read);
}

/// The hold was charged in full on an earlier word, and the rest is not written: the next tick writes the rest, once.
#[test]
fn what_is_missing_above_a_hold_charged_in_full_is_written_once() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    posted(&mut b, &made, made.maximum + 1);
    b.finish(&made);
    let invoice = b.made(made.effect).invoice.unwrap();
    let end = End::Invoiced {
        evidence: id("an earlier word"),
        amount: made.maximum,
    };
    b.close(made.effect, end).expect("the charge in full");
    assert_eq!(b.on_line(0).2, made.maximum);
    b.v.reopen();
    let (evidence, reported) = (invoice.evidence, invoice.amount);
    let more = SettleDecision::Excess(Reconciliation::Excess { evidence, reported });
    assert_eq!(b.pump().settled, [(made.effect, more)]);
    assert_eq!((b.on_line(0).1, b.on_line(0).2), (0, reported));
    assert_eq!(b.pump().settled, []);
    assert_eq!(b.on_line(0).2, reported);
}

#[test]
fn postings_that_come_to_no_amount_keep_the_hold() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    for _ in 0..2 {
        posted(&mut b, &made, u64::MAX);
    }
    b.finish(&made);
    assert!(b.made(made.effect).bad_posting.is_some());
    for _ in 0..2 {
        let report = b.pump();
        assert_eq!(report.recovered.in_doubt, [made.effect]);
        assert!(report.settled.is_empty() && report.recovered.closed.is_empty());
        b.pass();
    }
    // Nor does a word from elsewhere close it over the reading that is wrong.
    let evidence = id("a word");
    for word in [
        TerminalEvidence::Posted {
            evidence,
            amount: 1,
        },
        TerminalEvidence::NeverMade { evidence },
    ] {
        assert_eq!(says(&mut b, made.effect, word), SettleDecision::Keep);
    }
    assert_eq!(b.on_line(0).1, made.maximum);
    assert_eq!(status(&mut b), DomainStatus::Quarantined);
}

/// The excess that was written is said again and changes nothing. Another one is refused, and nothing hides that.
#[test]
fn another_excess_than_the_one_that_was_written_stops_the_pump() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    posted(&mut b, &made, made.maximum + 1);
    b.finish(&made);
    b.pump();
    let (at, spent) = (stored::box_usage(&made.create_key), b.on_line(0).2);
    let first = b.made(made.effect).invoice.unwrap();
    assert!(b.pump().recovered.in_doubt.is_empty());
    for (evidence, amount) in [
        (id("a later reading"), first.amount + 1),
        (first.evidence, first.amount + 1),
    ] {
        b.forge::<BoxUsageRow>(&at, |one| {
            let invoice = one.invoice.as_mut().unwrap();
            (invoice.evidence, invoice.amount) = (evidence, amount);
        });
        let report = b.issuer(|gate, times, proof| pump(gate, home(), times, proof));
        assert!(!report.recovered.whole && report.settled.is_empty());
        assert_eq!(report.recovered.in_doubt, [made.effect]);
        assert_eq!(b.on_line(0).2, spent);
    }
    b.forge::<BoxUsageRow>(&at, |one| one.invoice = Some(first));
    let report = b.pump();
    assert!(report.settled.is_empty() && report.recovered.in_doubt.is_empty());
}

/// Two creates fail before they are sent, and the same word is told of both: each hold comes back.
#[test]
fn one_word_told_of_two_creates_gives_both_holds_back() {
    let mut b = Bench::enrolled();
    for name in ["one", "two"] {
        let permit = b.chosen(name);
        let effect = permit.effect.unwrap();
        let claimed = Admitted::Claimed { effect };
        assert_eq!(b.pump().admitted, [(permit.key, claimed)]);
        let at = stored::box_usage(&b.made(effect).create_key);
        b.forge::<BoxUsageRow>(&at, |one| one.no_send = Some(id("the same word")));
        assert_eq!(b.pump().recovered.closed, [effect]);
        assert_eq!(b.read(effect).unwrap().stage, Stage::Returned);
        b.nothing_held();
        cancel(&mut b, &permit);
    }
    assert_eq!(b.creates(), 0);
}

/// A create was asked for and no hold is known of it: that is no end.
#[test]
fn a_create_without_its_meter_is_in_doubt() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    let (at, strange) = (stored::box_usage(&made.create_key), id("no such effect"));
    b.forge::<BoxUsageRow>(&at, |one| one.effect = strange);
    let found = b.issuer(|gate, times, proof| recover(gate, home(), times, proof));
    assert!(!found.whole && found.closed.is_empty());
    assert!(found.in_doubt.contains(&strange));
}

/// The reply of a create is lost, and the vault stops: it is found again, sent for once, and charged once.
#[test]
fn a_lost_reply_and_a_stop_make_no_second_box_and_no_second_charge() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let effect = permit.effect.unwrap();
    b.pump();
    b.v.reopen();
    b.far.far().lay(On::Create, Fault::ReplyLost);
    b.pass();
    b.v.reopen();
    let report = b.pump();
    assert_eq!(
        (report.admitted, report.recovered.in_doubt),
        (vec![], vec![effect])
    );
    b.pass();
    b.pass();
    assert_eq!(
        (b.attempt("one").phase, b.creates()),
        (AttemptPhase::Active, 1)
    );
    let made = b.made(effect);
    b.finish(&made);
    b.v.reopen();
    let proof = b.owners_proof();
    let found =
        b.v.with_gate(|gate, times| recover(gate, home(), times, &proof));
    assert_eq!((found.whole, found.closed), (true, vec![effect]));
    b.v.reopen();
    let spent = b.on_line(0);
    let report = b.pump();
    assert!(report.recovered.closed.is_empty() && report.settled.is_empty());
    assert_eq!(b.on_line(0), spent);
    assert_eq!((spent.1, b.creates(), b.holds().len()), (0, 1, 1));
}

/// The provider surely made nothing: the whole hold comes back, and the next round is paid for anew.
#[test]
fn a_create_that_made_nothing_gives_the_whole_hold_back() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let effect = permit.effect.unwrap();
    b.far.far().lay(On::Create, Fault::Status(409));
    b.pump();
    b.pass();
    // Nobody knows yet, and so the hold stays.
    assert_eq!(b.pump().recovered.in_doubt, [effect]);
    for _ in 0..2 {
        b.later(MINUTE);
    }
    let evidence = b
        .made(effect)
        .no_send
        .expect("the proof that it made nothing");
    let report = b.pump();
    let [(of, SettleDecision::Close(End::NotSent { evidence: its }))] = report.settled[..] else {
        panic!("it is given back: {report:?}")
    };
    // The proof is of this take alone: the provider may say the same word of another create.
    assert_eq!((of, its == evidence), (effect, false));
    assert_eq!(b.read(effect).unwrap().stage, Stage::Returned);
    let (_, held, spent) = b.on_line(0);
    assert_eq!((held, spent), (0, 0));
}

/// A stop after the hold and before the act. Taken back or not, the hold is not lost.
#[test]
fn a_hold_whose_act_never_ran_comes_back() {
    side_by_side([true, false], |taken_back| {
        let mut b = Bench::enrolled();
        let permit = b.chosen("one");
        let effect = permit.effect.unwrap();
        let paying = Paying::of(&mut b, &permit);
        paying.hold(&mut b).expect("it is held for");
        b.v.reopen();
        assert!(b.on_line(0).1 > 0);
        if taken_back {
            cancel(&mut b, &permit);
            assert_eq!(b.attempt("one").phase, AttemptPhase::Cancelled);
        }
        let report = b.pump();
        assert_eq!(b.read(effect).unwrap().stage, Stage::Returned);
        b.nothing_held();
        if taken_back {
            assert_eq!(
                (report.recovered.closed, report.admitted),
                (vec![effect], vec![])
            );
        } else {
            let (key, done) = report.admitted[0].clone();
            assert!(matches!(done, Admitted::Denied(_)), "{done:?}");
            assert_eq!(key, permit.key);
        }
        b.v.ticks_and_refusals(3);
        assert_eq!((b.on_line(0).1, b.creates()), (0, 0));
    });
}

/// Taken back after it was paid and before it left: nobody guesses, and it ends on evidence.
#[test]
fn a_paid_attempt_that_is_taken_back_keeps_its_hold_until_there_is_a_word() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let effect = permit.effect.unwrap();
    b.pump();
    cancel(&mut b, &permit);
    assert_eq!(b.pump().recovered.in_doubt, [effect]);
    assert!(b.on_line(0).1 > 0);
    for ms in [MINUTE, MINUTE, MINUTE, MINUTE, 5 * MINUTE] {
        b.later(ms);
    }
    let report = b.pump();
    assert_eq!(report.recovered.closed, [effect]);
    assert_eq!(b.on_line(0).1, 0);
}

/// What each word of a provider makes of one hold. Nothing is written for the question.
#[test]
fn a_word_settles_exactly_what_it_proves() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let effect = permit.effect.unwrap();
    let evidence = id("a word");
    let never = TerminalEvidence::NeverMade { evidence };
    let posted = |amount| TerminalEvidence::Posted { evidence, amount };
    let clocked = |billed_ms| TerminalEvidence::Clocked {
        evidence,
        billed_ms,
    };
    assert_eq!(says(&mut b, effect, never.clone()), SettleDecision::Keep);
    b.pump();
    let said = says(&mut b, effect, never.clone());
    assert!(matches!(said, SettleDecision::Close(End::NotSent { .. })));
    assert_eq!(says(&mut b, effect, never.clone()), said);
    b.pass();
    let made = b.made(effect);
    // It was taken on: no word says now that it never was.
    assert_eq!(says(&mut b, effect, never), SettleDecision::Keep);
    let close = |amount| SettleDecision::Close(End::Invoiced { evidence, amount });
    for amount in [0, made.maximum] {
        assert_eq!(says(&mut b, effect, posted(amount)), close(amount));
    }
    let reported = made.maximum + 1;
    let more = SettleDecision::Excess(Reconciliation::Excess { evidence, reported });
    assert_eq!(says(&mut b, effect, posted(reported)), more);

    // Its bucket settles on postings: no clock of ours or theirs is a charge.
    assert_eq!(says(&mut b, effect, clocked(MINUTE)), SettleDecision::Keep);
    let at = stored::permit(&permit.key);
    b.forge::<PermitRow>(&at, |one| {
        let plan = one.plan.as_mut().unwrap();
        plan.settle = forms_compute::SettleBasis::TariffTimesProviderClock;
    });
    let facts = permit.plan.unwrap().facts;
    let due = |ms| {
        let (round, least) = (facts.rounding_ms, facts.least_billed_ms);
        money::for_time(facts.peak_per_hour, ms, round, least)
    };
    let amount = due(MINUTE + 1).unwrap();
    assert!(amount >= (facts.peak_per_hour * (MINUTE + 1)).div_ceil(HOUR));
    assert_eq!(says(&mut b, effect, clocked(MINUTE + 1)), close(amount));
    assert_eq!(due(u64::MAX), None);
    assert_eq!(
        says(&mut b, effect, clocked(u64::MAX)),
        SettleDecision::Keep
    );
    assert_eq!(b.on_line(0).1, made.maximum);

    b.close(
        effect,
        End::Invoiced {
            evidence,
            amount: 1,
        },
    )
    .unwrap();
    assert_eq!(says(&mut b, effect, posted(1)), SettleDecision::Closed);
}

/// A row that does not read is no row that is not there: nothing new is taken up until it reads.
#[test]
fn a_row_that_does_not_read_stops_the_pump() {
    let mut b = Bench::enrolled();
    b.standing("one");
    let next = b.chosen("two");
    let other = b.attempt("one").key;
    b.rewrite(&stored::permit(&other), |_| vec![1, 2, 3]);
    let report = b.issuer(|gate, times, proof| pump(gate, home(), times, proof));
    assert!(!report.recovered.whole);
    assert!(report.admitted.is_empty() && report.missed.is_empty());
    assert_eq!((b.holds().len(), b.creates()), (1, 1));
    assert_eq!(b.read(next.effect.unwrap()), None);
}
