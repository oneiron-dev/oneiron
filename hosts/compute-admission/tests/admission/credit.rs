//! A box paid from credit, from the order to the last charge, and what the core's own books say at each step.

use crate::bench::*;
use crate::standin::On;
use core_gate::meter::{End, Stage};
use forms_compute::{AttemptPhase, MeterLink};
use host_compute_admission::{Admitted, ScopedQuery, SettleDecision, inspect};
use pack_compute_scheduler::forms::{BoxUsageRow, Closed, LeaseRow};
use proofs_host::models::id;

const CAP: u64 = 100_000_000;

#[test]
fn a_box_is_held_for_sent_for_once_charged_what_was_posted_and_the_rest_comes_back() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let (effect, most) = (
        permit.effect.unwrap(),
        permit.plan.as_ref().unwrap().maximum,
    );
    assert_eq!(
        (b.on_line(0), b.holds(), b.creates()),
        ((Some(CAP), 0, 0), vec![], 0)
    );

    let report = b.pump();
    assert_eq!(
        report.admitted,
        [(permit.key, Admitted::Claimed { effect })]
    );
    assert_eq!((report.missed, report.settled), (vec![], vec![]));
    assert_eq!(b.attempt("one").phase, AttemptPhase::Requested);
    // The whole of what it may cost is held, for this one act, before anything left.
    let read = b.read(effect).expect("its meter");
    let of = &read.admission.lease;
    assert_eq!((read.hold.amount, of.line), (most, b.accounts[0].line));
    let link = MeterLink {
        line: of.line.0,
        generation: of.generation,
        hold: of.hold.0,
        take: of.take,
        effect,
    };
    assert_eq!(b.inspect().open, [link]);
    assert_eq!((b.on_line(0), b.creates()), ((Some(CAP), most, 0), 0));
    // The next tick of the issuer finds it open and takes nothing twice.
    let again = b.pump();
    assert_eq!(
        (again.admitted, again.recovered.in_doubt),
        (vec![], vec![effect])
    );

    b.pass();
    assert_eq!(
        (b.attempt("one").phase, b.creates()),
        (AttemptPhase::Active, 1)
    );
    assert_eq!(b.read(effect).unwrap().stage, Stage::Accepted);

    let made = b.made(effect);
    b.finish(&made);
    let invoice = b.made(effect).invoice.expect("what was posted");
    assert!(invoice.last && invoice.amount > 0 && invoice.amount < most);
    assert_eq!(b.on_line(0), (Some(CAP), most, 0));
    let report = b.pump();
    let end = End::Invoiced {
        evidence: invoice.evidence,
        amount: invoice.amount,
    };
    assert_eq!(report.settled, [(effect, SettleDecision::Close(end))]);
    assert_eq!(report.recovered.closed, [effect]);
    assert_eq!(b.on_line(0), (Some(CAP), 0, invoice.amount));
    assert_eq!(b.inspect().open, []);

    b.pass();
    assert_eq!(b.attempt("one").phase, AttemptPhase::Finished);
    let charged = b.made(effect).closed;
    assert!(matches!(charged, Some(Closed::Charged { amount, .. }) if amount == invoice.amount));
    let report = b.pump();
    assert!(report.settled.is_empty() && report.recovered.in_doubt.is_empty());
    assert_eq!((b.creates(), b.far.asked(On::End)), (1, 1));
    assert_eq!(b.on_line(0), (Some(CAP), 0, invoice.amount));
}

/// What one act was held under binds nothing after it: the next box of the account is paid from it as well.
#[test]
fn one_account_pays_for_one_box_after_another_and_for_two_at_once() {
    let mut b = Bench::enrolled();
    let (one, two) = (b.standing("one"), b.standing("two"));
    assert_eq!(b.on_line(0).1, one.maximum + two.maximum);
    b.finish(&one);
    b.pump();
    b.pass();
    b.standing("three");
    assert_eq!((b.creates(), b.rows::<LeaseRow>().len()), (3, 3));
    assert_eq!(b.rows::<BoxUsageRow>().len(), 3);
}

#[test]
fn a_view_is_of_the_lines_that_were_asked_for() {
    let mut b = Bench::enrolled();
    let made = b.standing("one");
    let lines = [0, 1].map(|n| b.accounts[n].line.0);
    let mut seen = |place, lines: &[_]| {
        let lines = lines.to_vec();
        let query = ScopedQuery { place, lines };
        let seen = b.v.with_gate(|gate, times| inspect(gate, query, times));
        let seen = seen.expect("the lines read");
        let mut on: Vec<_> = seen.lines.iter().map(|one| one.line.0).collect();
        on.sort();
        (
            on,
            seen.open.iter().map(|one| one.effect).collect::<Vec<_>>(),
        )
    };
    let mut both = lines.to_vec();
    both.sort();
    assert_eq!(seen(home(), &[]), (both, vec![made.effect]));
    assert_eq!(
        seen(home(), &lines[..1]),
        (vec![lines[0]], vec![made.effect])
    );
    assert_eq!(seen(home(), &lines[1..]), (vec![lines[1]], vec![]));
    assert_eq!(seen(home(), &[id("no line")]), (vec![], vec![]));
    let elsewhere = core_rows::scope::Place::whole_world(id("elsewhere"));
    assert_eq!(seen(elsewhere, &[]), (vec![], vec![]));
}

/// Who proves the act is asked: a key without the power pays nothing, and what was held for it is back at once.
#[test]
fn a_key_that_may_not_pay_leaves_no_hold() {
    let mut b = Bench::enrolled();
    let permit = b.chosen("one");
    let agent = b.v.agent("no power");
    let proof = b.v.signer(agent.key);
    let done = b
        .v
        .with_gate(|gate, times| host_compute_admission::admit(gate, &permit.key, times, &proof));
    assert!(!matches!(done, Ok(Admitted::Claimed { .. })), "{done:?}");
    b.nothing_held();
    assert_eq!((b.on_line(0), b.creates()), ((Some(CAP), 0, 0), 0));
    assert_eq!(b.attempt("one").phase, AttemptPhase::Issuing);
}
