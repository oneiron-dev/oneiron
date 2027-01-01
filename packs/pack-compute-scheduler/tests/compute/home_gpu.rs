//! An owned machine takes an attempt: it is written first, the order follows under one key, and another place is
//! tried only once that order surely never started (CS-1).

use crate::bench::*;
use crate::far::On;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_compute_scheduler::forms::seen::*;
use pack_compute_scheduler::forms::{
    AttemptPhase, IsolationTier, NetworkEgress, PermitRow, Route, RouteRow, V1,
};
use pack_compute_scheduler::names::{verb, words};
use pack_gpu_jobs::fleet::pick::Locality;
use pack_gpu_jobs::forms::{OrderRow, OrderState};
use pack_gpu_jobs::{kinds, verbs};
use proofs_host::models::id;

const PLACE: Name = verbs::ORDER_PLACE;
const CANCEL: Name = verbs::ORDER_CANCEL;

/// Two accounts that would take the work too, and these owned machines.
fn bench(machines: &[&str]) -> Bench {
    let b = Bench::attested();
    b.gpu().machines = machines.iter().map(|one| id(one)).collect();
    b
}

/// Places an order an owned machine may take, of a workload that is pinned.
fn submit(b: &mut Bench, name: &str, change: impl Fn(&mut OrderSubmitArgs)) -> OrderSubmitArgs {
    let mut args = b.order_args(name);
    args.workload_pin = b.pinned("none");
    at_home(&mut args.spec);
    change(&mut args);
    assert_eq!(b.owner(verb::ORDER_SUBMIT, &args), words::PLACED);
    args
}

fn route(b: &mut Bench) -> Option<(Id, Id)> {
    let routes = b.rows::<RouteRow>();
    assert!(routes.len() < 2);
    match routes.first()?.1.to {
        Route::LocalGpu { gpu_order, machine } => Some((gpu_order, machine)),
        Route::RemoteCompute { .. } => None,
    }
}

/// Every order of the pack `gpu`, under its key.
fn gpu_orders(b: &mut Bench) -> Vec<(RowKey, OrderRow)> {
    let rows = b.stored(kinds::ORDER).into_iter();
    rows.map(|(key, row)| (key, row.read_in_form().expect("an order reads as its form")))
        .collect()
}

fn cancel(b: &mut Bench, name: &str) {
    let args = OrderCancelArgs {
        v: V1,
        order: b.order_of(name),
        why: words::CANCELLED,
    };
    assert_eq!(b.owner(verb::ORDER_CANCEL, &args), words::CANCELLED);
}

/// The free machine at home comes before every credit, is bound exactly and is never paid for.
#[test]
fn an_owned_machine_is_taken_first_and_its_order_placed_once() {
    let mut b = bench(&["node-gpu-1", "node-gpu-2"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    submit(&mut b, "one", |_| {});
    for _ in 0..4 {
        b.pass();
    }
    let permit = attempt(&mut b, "one");
    assert_eq!((permit.phase, permit.round), (AttemptPhase::LocalChosen, 0));
    assert_eq!(
        (permit.plan, permit.effect, permit.meter),
        (None, None, None)
    );
    let (gpu_order, machine) = route(&mut b).expect("the way is written");
    assert_eq!(machine, id("node-gpu-1"));
    let orders = gpu_orders(&mut b);
    assert_eq!(orders.len(), 1, "one attempt is one order");
    let (placed, row) = &orders[0];
    assert_eq!(
        *placed,
        RowKey::by_id(kinds::ORDER, gpu_order),
        "the order is the one that was written first"
    );
    assert_eq!(row.limits.machines, [machine]);
    assert_eq!((row.rent_from, row.cutoff_ms), (None, Some(600_000)));
    assert_eq!(b.far.asked(On::Quote), 0);
    // A rented box is a machine of that pack too, and never one of the Owner's.
    assert!(
        b.gpu()
            .picks
            .iter()
            .all(|one| one.locality == Locality::Home)
    );
    let asked = OrderStatusArgs {
        v: V1,
        order: b.order_of("one"),
    };
    let seen: OrderStatusSeen = b.v.owner(verb::ORDER_STATUS, &asked, home());
    assert_eq!((seen.gpu_order, seen.lease), (Some(gpu_order), None));

    b.gpu().state = Some(OrderState::Done);
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Finished);
    let writes = b.gpu().writes.len();
    b.pass();
    assert_eq!(
        b.gpu().writes.len(),
        writes,
        "nobody asks about what is over"
    );
}

/// No machine of the pack is there, so it gives the order up at its first look, and nothing ever started.
#[test]
fn an_order_that_never_started_lets_the_attempt_go_elsewhere() {
    let mut b = bench(&["node-gpu-1"]);
    submit(&mut b, "one", |_| {});
    for _ in 0..6 {
        b.pass();
    }
    let permit = attempt(&mut b, "one");
    assert_eq!(permit.rejected.len(), 1);
    assert_eq!(permit.rejected[0].account, id("node-gpu-1"));
    assert_eq!((permit.phase, permit.round), (AttemptPhase::Waiting, 1));
    assert_eq!(route(&mut b), None);
    assert_eq!(gpu_orders(&mut b).len(), 1);
    // The machine that did not take it is not asked for again while it is left alone.
    assert!(
        b.gpu()
            .picks
            .last()
            .unwrap()
            .avoid
            .contains(&id("node-gpu-1"))
    );
}

#[test]
fn a_cancelled_attempt_is_over_once_its_order_is() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    submit(&mut b, "one", |_| {});
    b.pass();
    b.pass();
    cancel(&mut b, "one");
    let marked = attempt(&mut b, "one");
    assert_eq!(
        (marked.phase, marked.cancel),
        (AttemptPhase::LocalChosen, Some(words::CANCELLED))
    );
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::LocalChosen);
    assert_eq!(b.gpu().writes.last(), Some(&CANCEL));
    b.gpu().state = None;
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Cancelled);
    assert_eq!(route(&mut b), None);
}

/// The loop brings back the firing of an attempt that was not written for long, and places nothing twice by it.
#[test]
fn a_firing_that_may_be_lost_is_had_again() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    submit(&mut b, "one", |_| {});
    b.pass();
    b.pass();
    let when = |b: &mut Bench| b.rows::<PermitRow>()[0].0.stamp.when.0;
    let first = when(&mut b);
    b.later(300_000);
    assert_eq!(when(&mut b), first);
    b.later(400_000);
    b.pass();
    assert!(when(&mut b) >= first + 600_000);
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::LocalChosen);
    assert_eq!(gpu_orders(&mut b).len(), 1);
}

/// The deadline takes an attempt back from a machine as the Owner would.
#[test]
fn an_order_that_runs_past_its_deadline_is_cancelled() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    submit(&mut b, "one", |_| {});
    b.pass();
    b.pass();
    b.later(11 * HOUR);
    b.pass();
    b.pass();
    let permit = attempt(&mut b, "one");
    assert_eq!(permit.cancel, Some(words::DEADLINE));
    assert!(b.gpu().writes.contains(&CANCEL));
}

/// What an owned machine may not take goes to a provider, and no order of the pack `gpu` is placed for it.
#[test]
fn work_that_needs_more_than_an_owned_machine_never_goes_to_one() {
    type Change = fn(&mut OrderSubmitArgs);
    let cases: [Change; 4] = [
        |a| a.spec.ext.isolation_tier = IsolationTier::MicroVm,
        |a| a.spec.ext.cold_start_ms_max = Some(60_000),
        |a| a.spec.ext.image = "made-up/image".into(),
        |a| a.limits.machines = vec![id("node-gpu-9")],
    ];
    side_by_side(cases, |change| {
        let mut b = bench(&["node-gpu-1"]);
        submit(&mut b, "one", change);
        b.pass();
        b.pass();
        assert_ne!(attempt(&mut b, "one").phase, AttemptPhase::LocalChosen);
        assert_eq!((route(&mut b), gpu_orders(&mut b).len()), (None, 0));
    });
}

/// The rule of the Owner says whether his machines may be used, and holds from the moment it is changed.
#[test]
fn a_rule_without_owned_machines_lets_none_be_taken() {
    let mut b = bench(&["node-gpu-1"]);
    let owner = b.v.owner_person().0;
    let (row, _) = b
        .rows::<pack_compute_scheduler::forms::DrawRuleRow>()
        .remove(0);
    let args = DrawRulePutArgs {
        allow_owned: false,
        expected: Some(row.version()),
        ..b.rule_args(owner)
    };
    assert_eq!(b.owner(verb::DRAW_RULE_PUT, &args), words::RECORDED);
    submit(&mut b, "one", |_| {});
    b.pass();
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Waiting);
    assert!(b.gpu().picks.is_empty());
    let asked = OrderStatusArgs {
        v: V1,
        order: b.order_of("one"),
    };
    let seen: OrderStatusSeen = b.v.owner(verb::ORDER_STATUS, &asked, home());
    assert!(seen.blocked.iter().any(|why| why.word == words::DRAW_RULE));
}

/// Work that opens no network is not placed as work that does.
#[test]
fn the_network_of_the_order_is_the_one_it_says() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    let args = submit(&mut b, "one", |_| {});
    assert_eq!(args.spec.ext.network_egress, NetworkEgress::None);
    b.pass();
    b.pass();
    assert_eq!(b.gpu().writes.first(), Some(&PLACE));
    assert!(!b.gpu().writes.contains(&verbs::ORDER_PLACE_OPEN));
}

/// A machine was chosen in time, and the firing that would place the order comes late: the work could not end before
/// its deadline any more, so nothing of it is placed.
#[test]
fn a_first_launch_that_comes_too_late_places_nothing() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    let args = submit(&mut b, "one", |_| {});
    // One tick alone: the choice is written, and the firing that places its order is still to come.
    b.v.machine.later(15_000);
    b.together();
    b.v.ticks_and_refusals(1);
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::LocalChosen);
    assert!(gpu_orders(&mut b).is_empty());
    let ext = &args.spec.ext;
    let last = ext.deadline.0 - ext.run_ms;
    let late = last + 1 - b.v.now();
    b.later(late);
    b.pass();
    let permit = attempt(&mut b, "one");
    assert_eq!(
        (permit.phase, permit.cancel),
        (AttemptPhase::Cancelled, Some(words::DEADLINE))
    );
    assert!(gpu_orders(&mut b).is_empty() && b.gpu().writes.is_empty());
    assert_eq!((route(&mut b), b.far.asked(On::Create)), (None, 0));
}

/// That pack says "no such order" of one it cannot get at as well. Of an order that was placed it frees nothing.
#[test]
fn an_order_that_is_not_at_hand_keeps_its_attempt_and_its_way() {
    let mut b = bench(&["node-gpu-1"]);
    b.gpu().state = Some(OrderState::Placed { n: 1 });
    submit(&mut b, "one", |_| {});
    b.pass();
    b.pass();
    let (before, way) = (attempt(&mut b, "one"), route(&mut b));
    assert!(before.placed && way.is_some());
    b.gpu().hidden = true;
    for _ in 0..3 {
        b.pass();
    }
    assert_eq!((attempt(&mut b, "one"), route(&mut b)), (before, way));
    assert_eq!(b.far.asked(On::Quote), 0);
    // It is taken back: that it cannot be read is no proof that it is over either.
    cancel(&mut b, "one");
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::LocalChosen);
    assert!(route(&mut b).is_some());
    b.gpu().hidden = false;
    b.gpu().state = None;
    b.pass();
    assert_eq!(attempt(&mut b, "one").phase, AttemptPhase::Cancelled);
}
