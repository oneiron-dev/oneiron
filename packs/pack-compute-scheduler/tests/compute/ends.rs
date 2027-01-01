//! Every box that may stand is ended, by whoever has a reason to, and is over only once its provider proved it
//! (CS-3, CS-10, CS-11, CS-12).

use crate::bench::*;
use crate::far::{FarBox, Fault, On};
use crate::pay::Paying;
use crate::rent::{lease_of, paid};
use core_gate::meter::End;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_compute_scheduler::body::exec_id;
use pack_compute_scheduler::forms::rent::{ExecSeen, ExecState, RentState};
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::stored;
use pack_compute_scheduler::forms::{AttemptPhase, BoxUsageRow, Closed, ExecRow, LeaseRow, V1};
use pack_compute_scheduler::names::{verb, words};
use proofs_host::models::id;

const MINUTE: u64 = 60_000;

/// A box that stands for an order of so many milliseconds.
pub fn standing_for(b: &mut Bench, name: &str, run_ms: u64) -> LeaseRow {
    let mut args = b.order_args(name);
    args.spec.ext.run_ms = run_ms;
    standing_as(b, name, args)
}

/// The lease of this order, which stands at the provider.
pub fn standing_as(b: &mut Bench, name: &str, args: OrderSubmitArgs) -> LeaseRow {
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    b.pass();
    let permit = attempt(b, name);
    Paying::of(b, &permit).pay(b).expect("the act pays");
    b.pass();
    assert_eq!(attempt(b, name).phase, AttemptPhase::Active);
    let leases = b.rows::<LeaseRow>().into_iter().map(|(_, one)| one);
    let mut of_it = leases.filter(|one| one.key == permit.key);
    of_it.next().expect("its lease")
}

fn standing_far(b: &mut Bench) -> usize {
    b.far
        .far()
        .books
        .values()
        .map(|book| book.boxes.len())
        .sum()
}

fn done_args(b: &mut Bench, lease: &Id) -> LeaseDoneArgs {
    LeaseDoneArgs {
        v: V1,
        lease: *lease,
        lease_rev: b.revision(stored::lease_state(lease)),
    }
}

fn ending(b: &mut Bench) -> Option<Name> {
    lease_of(b).1.ending
}

/// From the order to the charge: one create, one delete, one charge of what the provider posted.
#[test]
fn a_lease_that_is_done_is_ended_proved_gone_and_charged_once() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", HOUR);
    b.later(MINUTE);
    assert!(matches!(lease_of(&mut b).1.state, RentState::Up { .. }));

    // Called done, and taken up again before it was ended.
    let args = done_args(&mut b, &lease.lease);
    assert_eq!(b.owner(verb::LEASE_DONE, &args), words::DONE);
    assert_eq!(b.owner(verb::LEASE_UNDO_DONE, &args), words::STALE_ROW);
    let args = done_args(&mut b, &lease.lease);
    assert_eq!(b.owner(verb::LEASE_UNDO_DONE, &args), words::UNDONE);
    b.later(2 * MINUTE);
    assert_eq!((standing_far(&mut b), ending(&mut b)), (1, None));

    let args = done_args(&mut b, &lease.lease);
    assert_eq!(b.owner(verb::LEASE_DONE, &args), words::DONE);
    b.later(MINUTE);
    b.later(MINUTE);
    assert_eq!(
        (standing_far(&mut b), ending(&mut b)),
        (0, Some(words::DONE))
    );
    b.later(MINUTE);
    let permit = attempt(&mut b, "one");
    assert_eq!(permit.phase, AttemptPhase::AwaitInvoice);
    let (_, state, made) = lease_of(&mut b);
    assert!(matches!(state.state, RentState::Gone { .. }));
    assert!(made.gone_at.is_some() && made.closed.is_none());
    let args = done_args(&mut b, &lease.lease);
    assert_eq!(b.owner(verb::LEASE_DONE, &args), words::DONE);

    b.later(5 * MINUTE);
    let invoice = lease_of(&mut b).2.invoice.expect("what was posted");
    assert!(invoice.last && invoice.amount > 0 && invoice.amount <= lease.maximum);
    let end = End::Invoiced {
        evidence: invoice.evidence,
        amount: invoice.amount,
    };
    assert_eq!(b.close(lease.effect, end.clone()), Ok(()));
    assert_eq!(b.close(lease.effect, end), Ok(()));
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Finished);
    assert!(matches!(
        lease_of(&mut b).2.closed,
        Some(Closed::Charged { .. })
    ));
    assert_eq!((b.far.asked(On::Create), b.far.asked(On::End)), (1, 1));
}

/// Looking at a box, which the loops do every minute, is no use of it. A command is.
#[test]
fn an_idle_box_is_ended_although_it_is_looked_at_and_a_command_keeps_it() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", 5 * HOUR);
    for _ in 0..3 {
        b.later(4 * MINUTE);
    }
    assert_eq!(ending(&mut b), None);
    let command = LeaseExecArgs {
        v: V1,
        lease: lease.lease,
        lease_rev: b.revision(stored::lease_state(&lease.lease)),
        exec_id: id("command"),
        command: vec!["true".into()],
        cwd: String::new(),
        timeout_ms: MINUTE,
    };
    let seen: ExecSeen = b.v.owner(verb::LEASE_EXEC, &command, home());
    assert_eq!(
        (seen.exec_id, seen.state),
        (id("command"), ExecState::Asked)
    );
    b.later(5 * MINUTE);
    let told = b.row::<ExecRow>(&stored::exec(
        &lease.lease,
        &exec_id(&lease.lease, &id("command")),
    ));
    let told = told.unwrap().1;
    assert_eq!((told.state, told.exit), (ExecState::Exited, Some(0)));
    let read = ExecReadArgs {
        v: V1,
        lease: lease.lease,
        exec_id: id("command"),
        from: 0,
        len: 100,
    };
    let seen: ExecSeen = b.v.owner(verb::EXEC_READ, &read, home());
    assert_eq!((seen.exec_id, seen.out), (id("command"), b"ran\n".to_vec()));
    // The same id is the same command.
    let seen: ExecSeen = b.v.owner(verb::LEASE_EXEC, &command, home());
    assert_eq!(seen.state, ExecState::Exited);
    b.later(8 * MINUTE);
    assert_eq!((ending(&mut b), b.far.asked(On::Exec)), (None, 1));
    b.later(8 * MINUTE);
    b.later(MINUTE);
    assert_eq!(
        (ending(&mut b), standing_far(&mut b)),
        (Some(words::IDLE), 0)
    );
}

#[test]
fn a_command_that_does_not_fit_its_lease_does_not_leave() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", 10 * MINUTE);
    let member = b.v.let_in("member", Some(home()));
    let args = LeaseExecArgs {
        v: V1,
        lease: lease.lease,
        lease_rev: b.revision(stored::lease_state(&lease.lease)),
        exec_id: id("command"),
        command: vec!["true".into()],
        cwd: String::new(),
        timeout_ms: MINUTE,
    };
    let mut word = |change: &dyn Fn(&mut LeaseExecArgs)| {
        let mut args = args.clone();
        change(&mut args);
        b.owner(verb::LEASE_EXEC, &args)
    };
    assert_eq!(word(&|a| a.command.clear()), words::BAD_FORM);
    assert_eq!(word(&|a| a.cwd = "../up".into()), words::BAD_FORM);
    assert_eq!(word(&|a| a.timeout_ms = 0), words::BAD_FORM);
    assert_eq!(word(&|a| a.timeout_ms = HOUR + 1), words::BAD_FORM);
    assert_eq!(word(&|a| a.timeout_ms = HOUR), words::DEADLINE);
    assert_eq!(word(&|a| a.lease = id("x")), words::NOT_FOUND);
    assert_eq!(word(&|a| a.lease_rev.row.key.push(0)), words::STALE_ROW);
    // No preset lets a member run one, and another's lease is none to him.
    let done = done_args(&mut b, &lease.lease);
    assert_eq!(b.by(&member.key, verb::LEASE_DONE, &done), words::NOT_FOUND);
    b.v.call_as(&member.key, verb::LEASE_EXEC, &args, home());
    b.pass();
    assert_eq!(b.far.asked(On::Exec), 0);
}

/// What ends a box that its own holder did not end.
#[test]
fn a_box_is_ended_when_its_time_its_order_or_its_provider_is_over() {
    let cases: [fn(Bench); 4] = [
        // The guard goes before the provider's own end.
        |mut b| {
            standing_for(&mut b, "one", 10 * MINUTE);
            b.later(10 * MINUTE);
            b.pass();
            b.later(MINUTE);
            assert_eq!(standing_far(&mut b), 0);
            assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::AwaitInvoice);
        },
        // A guard that did not fire in time: the provider ended it, and that is found out.
        |mut b| {
            standing_for(&mut b, "one", 10 * MINUTE);
            b.later(HOUR);
            b.later(MINUTE);
            assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::AwaitInvoice);
            assert!(lease_of(&mut b).2.gone_at.is_some());
        },
        // Taken back after it was paid, and before anybody said what became of it.
        |mut b| {
            paid(&mut b, "one");
            let cancel = OrderCancelArgs {
                v: V1,
                order: b.order_of("one"),
                why: words::CANCELLED,
            };
            assert_eq!(b.owner(verb::ORDER_CANCEL, &cancel), words::CANCELLED);
            for _ in 0..4 {
                b.later(MINUTE);
            }
            assert_eq!(standing_far(&mut b), 0);
            let permit = attempt(&mut b, "one");
            assert_eq!(
                (permit.phase, permit.cancel),
                (AttemptPhase::AwaitInvoice, Some(words::CANCELLED))
            );
        },
        // A box that stopped still bills for its disk.
        |mut b| {
            standing_for(&mut b, "one", 5 * HOUR);
            for book in b.far.far().books.values_mut() {
                for one in &mut book.boxes {
                    one.phase = "stopped";
                }
            }
            b.later(MINUTE);
            b.pass();
            assert_eq!(
                (standing_far(&mut b), ending(&mut b)),
                (0, Some(words::IDLE))
            );
        },
    ];
    side_by_side(cases, |case| case(Bench::attested()));
}

/// The Owner ends a lease of anybody at once; nobody else does.
#[test]
fn the_owner_releases_a_lease_in_use() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", HOUR);
    let args = LeaseReleaseArgs {
        v: V1,
        lease: lease.lease,
        lease_rev: b.revision(stored::lease_state(&lease.lease)),
        why: words::RELEASED,
    };
    let stale = LeaseReleaseArgs {
        lease_rev: b.revision(stored::lease(&lease.lease)),
        ..args.clone()
    };
    assert_eq!(b.owner(verb::LEASE_RELEASE, &stale), words::STALE_ROW);
    assert_eq!(b.owner(verb::LEASE_RELEASE, &args), words::RELEASED);
    b.pass();
    assert_eq!(standing_far(&mut b), 0);
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::AwaitInvoice);
    assert_eq!(b.far.asked(On::End), 1);
}

/// A delete whose reply is lost, or that the provider does not take, is asked for again until it is proved.
#[test]
fn a_delete_that_fails_is_asked_for_again() {
    side_by_side(
        [Fault::ReplyLost, Fault::Status(503), Fault::Status(409)],
        |fault| {
            let mut b = Bench::attested();
            let lease = standing_for(&mut b, "one", HOUR);
            b.far.far().lay(On::End, fault);
            let args = done_args(&mut b, &lease.lease);
            b.owner(verb::LEASE_DONE, &args);
            for _ in 0..8 {
                b.later(MINUTE);
            }
            assert_eq!(standing_far(&mut b), 0, "{fault:?}");
            assert_eq!(
                attempt(&mut b, "one").phase,
                AttemptPhase::AwaitInvoice,
                "{fault:?}"
            );
        },
    );
}

/// A create nobody could vouch for is looked up by its key. That nothing was ever made is proof enough to give its
/// hold back, and then another account is asked.
#[test]
fn a_doubt_is_resolved_by_the_key_of_the_create_alone() {
    let mut b = Bench::attested();
    let permit = paid(&mut b, "one");
    b.far.far().lay(On::Create, Fault::Status(409));
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Doubt);
    b.later(MINUTE);
    b.later(MINUTE);
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::AwaitInvoice);
    let (_, state, made) = lease_of(&mut b);
    assert_eq!((state.state, made.invoice), (RentState::NeverCreated, None));
    assert_eq!(attempt(&mut b, "one").effect, permit.effect);
    b.give_back(permit.effect.unwrap());
    b.pass();
    let next = attempt(&mut b, "one");
    assert_eq!((next.phase, next.round), (AttemptPhase::Issuing, 1));
    assert_ne!(next.effect, permit.effect);
}

/// A box under the vault's tag that no create explains, and one on the account that is not the vault's at all.
#[test]
fn an_unknown_box_is_told_and_never_ended_by_itself() {
    let mut b = Bench::attested();
    let lease = standing_for(&mut b, "one", HOUR);
    let strange = {
        let mut far = b.far.far();
        let book = far
            .books
            .values_mut()
            .find(|book| !book.boxes.is_empty())
            .unwrap();
        let strange = FarBox {
            id: "box-strange".into(),
            name: "l-strange".into(),
            ..book.boxes[0].clone()
        };
        book.boxes.push(FarBox {
            ends_at: u64::MAX,
            ..strange
        });
        book.boxes.len()
    };
    assert_eq!(strange, 2);
    b.later(5 * MINUTE);
    use pack_compute_scheduler::forms::{NoticeRow, UnknownRow};
    let unknown = b.rows::<UnknownRow>();
    assert_eq!(unknown.len(), 1);
    let (row, it) = &unknown[0];
    assert_eq!(it.resource.id, "box-strange");
    let told = |b: &mut Bench| {
        let all = b.rows::<NoticeRow>().into_iter();
        all.filter(|(_, one)| one.word == words::UNKNOWN_RESOURCE)
            .count()
    };
    assert_eq!(told(&mut b), 1);
    // Nothing new is placed on a balance that something unknown draws on.
    let first = b
        .accounts
        .iter()
        .position(|one| one.id == lease.account)
        .unwrap();
    for name in ["two", "three"] {
        let args = b.order_args(name);
        b.owner(verb::ORDER_SUBMIT, &args);
    }
    b.pass();
    let taken = ["two", "three"].map(|name| attempt(&mut b, name).plan.map(|offer| offer.account));
    assert!(!taken.contains(&Some(b.accounts[first].id)));

    b.later(2 * HOUR);
    b.later(5 * MINUTE);
    assert_eq!((standing_far(&mut b), told(&mut b)), (1, 1));
    let args = UnknownLetGoArgs {
        v: V1,
        resource: it.resource.clone(),
        unknown_rev: pack_compute_scheduler::forms::Revision {
            row: stored::unknown(
                &it.storage_domain,
                &it.resource.id,
                &it.resource.incarnation,
            ),
            version: row.version(),
        },
    };
    assert_eq!(b.owner(verb::UNKNOWN_LET_GO, &args), words::STALE_ROW);
    let [line] = &b.audit().volumes[..] else {
        panic!("one thing is unknown")
    };
    assert_eq!(line.word, Some(words::UNKNOWN_RESOURCE));
    let args = UnknownLetGoArgs {
        unknown_rev: line.volume_rev.clone(),
        ..args
    };
    assert_eq!(b.owner(verb::UNKNOWN_LET_GO, &args), words::ASKED);
    b.later(5 * MINUTE);
    assert_eq!(standing_far(&mut b), 0);
    assert!(b.rows::<UnknownRow>().is_empty());
}

/// Two boxes of one account go between two readings, and one reading says what both cost. Each is charged on a proof of
/// its own, in either order, and the same again changes nothing.
#[test]
fn two_boxes_of_one_reading_are_charged_each_on_its_own_proof() {
    side_by_side([false, true], |turned| {
        let mut b = Bench::attested();
        let owner = b.v.owner_person().0;
        let rule = DrawRulePutArgs {
            buckets: vec![id("bucket-0")],
            expected: Some(b.revision(stored::draw_rule(&home(), &owner)).version),
            ..b.rule_args(owner)
        };
        b.owner(verb::DRAW_RULE_PUT, &rule);
        let mut leases = ["one", "two"].map(|name| standing_for(&mut b, name, HOUR));
        assert_eq!(leases[0].account, leases[1].account);
        for lease in &leases {
            let args = done_args(&mut b, &lease.lease);
            assert_eq!(b.owner(verb::LEASE_DONE, &args), words::DONE);
        }
        for _ in 0..3 {
            b.later(MINUTE);
        }
        assert_eq!(standing_far(&mut b), 0);
        b.later(5 * MINUTE);
        let ends = |b: &mut Bench, lease: &LeaseRow| {
            let made = b.row::<BoxUsageRow>(&stored::box_usage(&lease.create_key));
            let invoice = made.unwrap().1.invoice.expect("what was posted");
            assert!(invoice.last && invoice.amount > 0);
            End::Invoiced {
                evidence: invoice.evidence,
                amount: invoice.amount,
            }
        };
        if turned {
            leases.reverse();
        }
        let both = [0, 1].map(|n| (leases[n].effect, ends(&mut b, &leases[n])));
        for (effect, end) in both.iter().chain(&both) {
            assert_eq!(b.close(*effect, end.clone()), Ok(()));
        }
        b.pass();
        for name in ["one", "two"] {
            assert_eq!(attempt(&mut b, name).phase, AttemptPhase::Finished);
        }
        let before = b.all_rows();
        for (effect, end) in &both {
            assert_eq!(b.close(*effect, end.clone()), Ok(()));
        }
        assert_eq!(b.all_rows(), before);
    });
}
