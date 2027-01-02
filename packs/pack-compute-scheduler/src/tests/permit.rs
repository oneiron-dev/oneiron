//! One attempt asks one place at a time (CS-1), and another only once the first surely holds nothing (CS-9).

use super::made_up::*;
use crate::forms::rent::UpOutcome;
use crate::forms::*;
use crate::names::{data, provider, words};
use crate::permit::{self, Choice, Move, Stuck, step};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use proofs_host::models::id;
use proptest::prelude::*;

pub fn waiting() -> PermitRow {
    let key = AttemptKey {
        place: home(),
        order: id("order"),
        attempt: 0,
    };
    assert_eq!(spec().ext.data_class, data::PUBLIC);
    PermitRow {
        key,
        work: WorkRequest {
            v: V1,
            order: key.order,
            attempt: 0,
            workload_pin: id("workload"),
            spec: spec(),
            limits: Limits::default(),
            class: OrderClass::Normal,
            draw_rule: id("rule"),
            purpose: "a made-up job".into(),
            output_to: None,
        },
        trust: CodeTrust::Own,
        round: 0,
        phase: AttemptPhase::Waiting,
        order_version: 1,
        draw_rule_rev: Revision {
            row: stored::draw_rule(&home(), &id("person")),
            version: id("v"),
        },
        actor: id("person"),
        beneficiary: id("person"),
        submitted_at: NOW,
        since: NOW,
        plan: None,
        effect: None,
        approved: Vec::new(),
        placed: false,
        quotes_from: 0,
        quote_pass: 0,
        domains: Vec::new(),
        meter: None,
        yes: None,
        rejected: Vec::new(),
        cancel: None,
    }
}

fn meter() -> MeterLink {
    MeterLink {
        line: id("line"),
        generation: 1,
        hold: id("hold"),
        take: 1,
        effect: id("effect"),
    }
}

fn denial(round: u32) -> DenialAt {
    DenialAt {
        round,
        domain: id("billing"),
        provider: provider::STANDIN,
        account: id("acct-promo"),
        word: words::CAP_REACHED,
        at: NOW,
        clears_at: None,
    }
}

/// What can happen, as it is drawn.
#[derive(Clone, Copy, Debug)]
enum Ev {
    Local,
    Choose(u8),
    AskCash(u8),
    Withdraw,
    Deny,
    /// The order of the owned machine is read as over, and nothing had started it.
    NeverStarted,
    Request,
    RequestOnAYes,
    Told(UpOutcome),
    Stands,
    End,
    Gone,
    Charged,
    Cancel,
}

fn ev() -> impl Strategy<Value = Ev> {
    use UpOutcome as O;
    let told = prop::sample::select(vec![
        O::DefinitelyUnsent,
        O::Sent,
        O::NotConfirmed,
        O::RejectedFinal,
    ]);
    prop_oneof![
        1 => Just(Ev::Local),
        3 => (0u8..3).prop_map(Ev::Choose),
        1 => (0u8..3).prop_map(Ev::AskCash),
        1 => Just(Ev::Withdraw),
        2 => Just(Ev::Deny),
        1 => Just(Ev::NeverStarted),
        3 => Just(Ev::Request),
        1 => Just(Ev::RequestOnAYes),
        3 => told.prop_map(Ev::Told),
        1 => Just(Ev::Stands),
        1 => Just(Ev::End),
        1 => Just(Ev::Gone),
        1 => Just(Ev::Charged),
        1 => Just(Ev::Cancel),
    ]
}

impl Ev {
    fn of(self, permit: &PermitRow) -> Move {
        let yes = Revision {
            row: stored::cash_yes(&permit.key, permit.round),
            version: id("yes"),
        };
        let offer = |n: u8| Box::new(offer(u64::from(n) + 1));
        match self {
            Ev::Local => Move::TakeOwned,
            Ev::Choose(n) => Move::Choose(Choice {
                offer: offer(n),
                effect: ids("effect", n),
                domains: vec![id("billing")],
                approved: vec![permit.draw_rule_rev.clone()],
            }),
            Ev::AskCash(n) => Move::AskCash(Choice {
                offer: offer(n),
                effect: ids("effect", n),
                domains: Vec::new(),
                approved: vec![permit.draw_rule_rev.clone()],
            }),
            Ev::Withdraw => Move::Withdraw,
            Ev::Deny | Ev::NeverStarted => Move::Deny(denial(permit.round)),
            Ev::Request => Move::Request {
                meter: meter(),
                yes: None,
                domains: Vec::new(),
            },
            Ev::RequestOnAYes => Move::Request {
                meter: meter(),
                yes: Some(yes),
                domains: vec![id("billing")],
            },
            Ev::Told(outcome) => Move::Told(outcome),
            Ev::Stands => Move::Stands,
            Ev::End => Move::End,
            Ev::Gone => Move::Gone,
            Ev::Charged => Move::Charged,
            Ev::Cancel => Move::Cancel(words::CANCELLED),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1024, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever comes in whatever order: an asked provider keeps the attempt until its hold was given back after the
    /// provider said that nothing is there, and an attempt that is over stays over.
    #[test]
    fn a_second_place_is_asked_only_after_the_first_surely_holds_nothing(events in prop::collection::vec(ev(), 0..24)) {
        let mut permit = waiting();
        // The model: whether somebody was asked, whether he said for certain that nothing stands, and in which round.
        let (mut asked, mut nothing_stands) = (false, false);
        let mut asked_in = Vec::new();
        for (n, event) in events.into_iter().enumerate() {
            if matches!(event, Ev::Deny) && permit.phase == AttemptPhase::LocalChosen {
                continue;
            }
            let now = Moment(NOW.0 + n as u64);
            let what = event.of(&permit);
            let Ok(next) = step(&permit, what, now) else { continue };
            match event {
                Ev::Local | Ev::Request | Ev::RequestOnAYes => {
                    prop_assert!(!asked, "two were asked at once");
                    asked_in.push(next.round);
                    (asked, nothing_stands) = (true, false);
                }
                Ev::Choose(_) | Ev::AskCash(_) | Ev::Withdraw => prop_assert!(!asked),
                Ev::Told(UpOutcome::DefinitelyUnsent | UpOutcome::RejectedFinal) => {
                    nothing_stands |= matches!(
                        permit.phase,
                        AttemptPhase::Requested | AttemptPhase::Doubt
                    );
                }
                Ev::Gone => nothing_stands = true,
                Ev::Stands => nothing_stands = false,
                // `Deny` is the word of a provider's hold; of an owned machine it is only said on that proof.
                Ev::NeverStarted if permit.phase == AttemptPhase::LocalChosen => asked = false,
                Ev::Deny | Ev::NeverStarted if asked => {
                    prop_assert!(nothing_stands, "a hold was given back on no proof");
                    asked = false;
                }
                _ => {}
            }
            prop_assert!(!permit::is_over(permit.phase) || next.phase == permit.phase);
            prop_assert!(next.round >= permit.round);
            prop_assert_eq!(next.since == now, next.phase != permit.phase);
            prop_assert!(permit.cancel.is_none() || next.cancel == permit.cancel);
            // A cancelled attempt is never chosen for again.
            prop_assert!(permit.cancel.is_none() || next.phase != AttemptPhase::Waiting);
            prop_assert_eq!(next.plan.is_some(), next.effect.is_some());
            // The rows a choice was approved under are pinned with it, and go with it.
            prop_assert!(
                next.plan.is_some() || next.approved.is_empty() && next.domains.is_empty()
            );
            permit = next;
        }
        // No round is paid under twice: the effect of each has the round in it.
        let mut rounds = asked_in.clone();
        rounds.dedup();
        prop_assert_eq!(rounds, asked_in);
    }
}

/// From each phase, which words of a provider, and which proof, move the attempt, and to where.
#[test]
fn a_word_frees_no_money_and_a_doubt_asks_nobody_else() {
    use AttemptPhase as P;
    use UpOutcome as O;
    let asked = |phase| PermitRow {
        phase,
        meter: Some(meter()),
        plan: Some(offer(1)),
        effect: Some(id("effect")),
        ..waiting()
    };
    let to = |phase, what| step(&asked(phase), what, NOW).map(|next| next.phase);
    assert_eq!(to(P::Requested, Move::Told(O::Sent)), Ok(P::Active));
    assert_eq!(to(P::Requested, Move::Told(O::NotConfirmed)), Ok(P::Doubt));
    for outcome in [O::DefinitelyUnsent, O::RejectedFinal] {
        assert_eq!(to(P::Requested, Move::Told(outcome)), Ok(P::AwaitInvoice));
        assert_eq!(to(P::Active, Move::Told(outcome)), Ok(P::Active));
        assert_eq!(to(P::Finished, Move::Told(outcome)), Ok(P::Finished));
    }
    let choose = || {
        Move::Choose(Choice {
            offer: Box::new(offer(2)),
            effect: id("another"),
            domains: Vec::new(),
            approved: Vec::new(),
        })
    };
    for phase in [
        P::Requested,
        P::Active,
        P::Doubt,
        P::Ending,
        P::AwaitInvoice,
        P::LocalChosen,
        P::Issuing,
        P::Finished,
        P::Cancelled,
    ] {
        for what in [choose(), Move::TakeOwned] {
            assert_eq!(to(phase, what), Err(Stuck), "{phase:?}");
        }
    }
    for phase in [
        P::Requested,
        P::Active,
        P::Doubt,
        P::Ending,
        P::Finished,
        P::Cancelled,
    ] {
        assert_eq!(to(phase, Move::Deny(denial(0))), Err(Stuck), "{phase:?}");
    }
    // Cancelled while something may stand: it ends first, and then it is over.
    let marked = step(&asked(P::Requested), Move::Cancel(words::CANCELLED), NOW).unwrap();
    assert_eq!(
        (marked.phase, marked.cancel.clone()),
        (P::Requested, Some(words::CANCELLED))
    );
    let gone = step(&marked, Move::Told(O::DefinitelyUnsent), NOW).unwrap();
    let over = step(&gone, Move::Deny(denial(0)), NOW).unwrap();
    assert_eq!((over.phase, over.plan), (P::Cancelled, None));
    // A yes is used from where it was asked for, and nowhere else.
    assert_eq!(to(P::Issuing, Ev::RequestOnAYes.of(&waiting())), Err(Stuck));
    assert_eq!(to(P::AwaitYes, Ev::Request.of(&waiting())), Err(Stuck));
    assert_eq!(
        to(P::AwaitYes, Ev::RequestOnAYes.of(&waiting())),
        Ok(P::Requested)
    );
}

/// The issuer may be reserving for what is taken back: it is followed by what it would draw on until the Gate says
/// what became of the money. A choice nobody reserves for is simply over.
#[test]
fn what_is_taken_back_while_it_is_issued_stays_to_be_found() {
    let chosen = step(&waiting(), Ev::Choose(0).of(&waiting()), NOW).unwrap();
    let back = step(&chosen, Ev::Cancel.of(&chosen), NOW).unwrap();
    assert_eq!(back.phase, AttemptPhase::Cancelled);
    assert_eq!(
        (&back.effect, &back.domains),
        (&chosen.effect, &chosen.domains)
    );
    assert!(permit::is_unsettled(&back) && !permit::is_unsettled(&chosen));
    let waited = step(&waiting(), Ev::Cancel.of(&waiting()), NOW).unwrap();
    assert!(!permit::is_unsettled(&waited));
}

#[test]
fn the_last_denials_are_kept() {
    let mut permit = waiting();
    for n in 0..40 {
        permit = step(&permit, Ev::Choose(0).of(&permit), NOW).unwrap();
        assert_eq!(permit.round, n);
        permit = step(&permit, Ev::Deny.of(&permit), NOW).unwrap();
    }
    let rounds: Vec<u32> = permit.rejected.iter().map(|one| one.round).collect();
    assert_eq!(rounds, (8..40).collect::<Vec<_>>());
    let last = PermitRow {
        round: u32::MAX,
        ..waiting()
    };
    assert_eq!(permit::next_round(&last), Some(u32::MAX));
    let chosen = step(&last, Ev::Choose(0).of(&last), NOW).unwrap();
    assert_eq!(step(&chosen, Ev::Deny.of(&chosen), NOW), Err(Stuck));
}

/// Two accounts that share a balance are one place to draw on: whoever locked it first has it.
#[test]
fn a_lock_is_one_attempts_and_only_on_what_is_open() {
    let row = |status, locked_by| DomainRow {
        domain: id("billing"),
        epoch: 7,
        latest_inventory: id("none"),
        locked_by,
        status,
    };
    let (one, other) = (
        waiting().key,
        AttemptKey {
            attempt: 1,
            ..waiting().key
        },
    );
    let locked = permit::lock(&row(DomainStatus::Open, None), &one).unwrap();
    assert_eq!((locked.epoch, locked.locked_by), (8, Some(one)));
    assert_eq!(permit::lock(&locked, &other).unwrap_err().word, words::BUSY);
    assert_eq!(permit::unlock(&locked, &other), None);
    let freed = permit::unlock(&locked, &one).unwrap();
    assert_eq!((freed.epoch, freed.locked_by), (9, None));
    for (status, word) in [
        (DomainStatus::StopNew, words::STOP_NEW),
        (DomainStatus::EndAll, words::END_ALL),
        (DomainStatus::Quarantined, words::IN_DOUBT),
        (DomainStatus::Retired, words::ACCOUNT_OFF),
    ] {
        assert_eq!(
            permit::lock(&row(status, Some(one)), &one)
                .unwrap_err()
                .word,
            word
        );
    }
    let account = |billing, storage, quota| -> Vec<Id> {
        let row = AccountRow {
            billing_domain: id(billing),
            storage_domain: id(storage),
            quota_domain: id(quota),
            ..account()
        };
        permit::domains_of(&row)
    };
    assert_eq!(account("a", "b", "c"), account("c", "a", "b"));
    assert_eq!(account("a", "a", "a"), [id("a")]);
}
