//! A ticket is bound to the task as it was dispatched, and becomes one order, whoever tells it and how often.

mod laboratory;
#[path = "laboratory/seats.rs"]
mod seats;

use core_pack_api::FormNames;
use core_pack_api::decls::grant::Holder;
use laboratory::{bytes, frame, id};
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::{self as gpu, kinds, verbs, words};
use pack_tasks::{self as tasks, forms as task};
use proofs_host::{decode, done};
use seats::*;

const TAKEN: core_pack_api::base::register::Name = words::KEY_OF_ANOTHER_ORDER;

fn bound(s: &mut Seats, order: core_pack_api::base::fingerprint::Id) -> BoundOrder {
    s.call(s.lead, verbs::ORDER_BOUND, &OrderRef { order })
}

/// The dispatch is read with the task, before anyone took it, by the exact question alone; the order keeps it.
#[test]
fn dispatch_before_try() {
    let mut s = Seats::open();
    let job = s.job("a report");
    let plain = bytes(&task::TaskRef { task: job.task });
    let mut read = |tail: &[u8]| {
        let args = frame([&plain, tail].concat());
        let read = s.v.call(Some(s.lead.key), tasks::verbs::GET, args, place());
        done(read, &tasks::verbs::GET).0
    };
    let ordinary = read(&[]);
    for tail in [&[0][..], &[1, 0], &[2]] {
        assert_eq!(read(tail), ordinary);
    }
    assert!(read(&[1]).starts_with(&ordinary));
    let authorised = s.authorize(s.lead, &job).call.0;
    let (order, _) = s.redeemed(&job);
    let told = bound(&mut s, order);
    assert_eq!(
        (&told.ticket, told.authorised_by),
        (&job.ticket, authorised)
    );
    assert_eq!(told.order.row.output_to, Some(job.ticket.target.request));
    let assignment = &told.ticket.assignment;
    assert_eq!(
        (assignment.attempt, assignment.to),
        (None, s.carrier.person.0)
    );
    assert_eq!(s.dispatched(s.lead, job.task).as_ref(), Some(assignment));
}

/// Two tellings make one order. Before it stands every fault is one word; after it another ticket at its key, or
/// another authority for it, is another order's.
#[test]
fn redeem_once_across_turns() {
    let mut s = Seats::open();
    let job = s.job("once");
    s.authorize(s.lead, &job);
    let (lead, carrier) = (s.lead, s.carrier);
    let missing = core_grant::words::MISSING_POWER;
    assert_eq!(s.no(carrier, verbs::ORDER_AUTHORIZE, &job.ticket), missing);
    assert_eq!(
        s.no(carrier, verbs::ORDER_PLACE, &job.ticket.order),
        missing
    );
    let mut other = Job {
        ticket: job.ticket.clone(),
        task: job.task,
    };
    other.ticket.order.wishes.role = "another".into();
    let ask = Redemption {
        ticket: job.ticket.ticket,
        request: job.ticket.target.request,
        expected: Some(job.ticket.clone()),
    };
    let owners = s.v.owner_answer(verbs::ORDER_PLACE_BOUND, &ask, place());
    let faults = [
        owners,
        s.redeem(&job, |ask| ask.ticket = id("no ticket")),
        s.redeem(&job, |ask| ask.request = id("no request")),
        s.redeem(&other, |_| {}),
        s.v.call_as(&carrier.key, verbs::ORDER_PLACE_BOUND, &(ask, 7u8), place()),
    ];
    for fault in faults {
        assert_eq!(denied(fault), INVALID);
    }
    let (order, first) = s.redeemed(&job);
    s.v.reopen();
    let (again, second) = s.redeemed(&job);
    let wrote = |receipt: &core_gate::types::Receipt| {
        let mut changed = receipt.changed.iter();
        changed.any(|key| key.table == kinds::ORDER)
    };
    assert_eq!((again, wrote(&first), wrote(&second)), (order, true, false));
    let orders: Vec<OrderListed> = s.v.owner(verbs::ORDER_LIST, &(), place());
    assert_eq!(orders.len(), 1);
    assert_eq!(denied(s.redeem(&other, |_| {})), TAKEN);
    assert_eq!(s.no(lead, verbs::ORDER_AUTHORIZE, &other.ticket), TAKEN);
}

/// A task revised after its order was placed changes nothing of the order.
#[test]
fn frozen_after_revision() {
    let mut s = Seats::open();
    let (job, order) = s.ordered("before the revision");
    let before = bound(&mut s, order);
    let mut revise = task::ReviseArgs::of(job.task);
    revise.objective = Some("another report".into());
    let _: task::Revised = s.v.owner(tasks::verbs::REVISE, &revise, place());
    let today = s.dispatched(s.lead, job.task).unwrap();
    assert_ne!(before.ticket.assignment.digest, today.digest);
    assert_eq!(s.redeemed(&job).0, order);
    assert_eq!(bound(&mut s, order), before);
    let mut revised = job;
    revised.ticket.assignment = today;
    assert_eq!(denied(s.redeem(&revised, |_| {})), TAKEN);
}

/// The order stands under the lead's own key: nobody else finds it there, and the key takes no second order.
#[test]
fn local_cpu_order() {
    let mut s = Seats::open();
    let (job, order) = s.ordered("under a key");
    let key: CallerKey = job.ticket.target.request.to_stored().to_vec();
    let found: OrderFound = s.call(s.lead, verbs::ORDER_BY_KEY, &key);
    assert_eq!(found, Some(s.seen(order)));
    let other: OrderFound = s.call(s.carrier, verbs::ORDER_BY_KEY, &key);
    assert_eq!(other, None);
    let not_bound =
        s.v.owner_answer(verbs::ORDER_BOUND, &OrderRef { order }, place());
    assert_eq!(denied(not_bound), INVALID);
    s.may(Holder::person(s.lead.person), &[verbs::ORDER_PLACE]);
    let keyed = (&job.ticket.order, &key);
    assert_eq!(s.no(s.lead, verbs::ORDER_PLACE, &keyed), TAKEN);
    let separate: OrderOutcome = s.call(s.lead, verbs::ORDER_PLACE, &job.ticket.order);
    assert_ne!(separate.order, order);
}

/// An ordinary keyed order is told again unchanged after a reopen, and holds its key against a ticket.
#[test]
fn ordinary_frames_read_back() {
    let mut s = Seats::open();
    let job = s.job("beside an ordinary order");
    s.may(Holder::person(s.lead.person), &[verbs::ORDER_PLACE]);
    let key: CallerKey = job.ticket.target.request.to_stored().to_vec();
    let keyed = (&job.ticket.order, &key);
    let first: OrderOutcome = s.call(s.lead, verbs::ORDER_PLACE, &keyed);
    let before = s.seen(first.order);
    s.v.reopen();
    let again =
        s.v.call_as(&s.lead.key, verbs::ORDER_PLACE, &keyed, place());
    let again = done(again, &verbs::ORDER_PLACE).0;
    assert_eq!(decode::<OrderOutcome>(&again), first);
    let found: OrderFound = s.call(s.lead, verbs::ORDER_BY_KEY, &key);
    assert_eq!(found, Some(before));
    assert_eq!(s.no(s.lead, verbs::ORDER_AUTHORIZE, &job.ticket), TAKEN);
}

/// Every form the pack walks is one its declaration names, and the other way round.
#[test]
fn every_form_is_declared() {
    let mut forms = FormNames::default();
    gpu::forms(&mut forms);
    forms.against(&gpu::declaration()).unwrap();
}
