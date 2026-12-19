//! The wait history of the home placing pass, through the base host in a rooted vault with fake time and the
//! stand-in scope: an order that waits for its first start crosses once per spell, and the issuer queue's backlog
//! with no start crosses once though the orders in it come and go. Both are read by the Owner on `gpu.order.read`
//! with the selector `wait`.

#[path = "gpu_jobs/scope_filler.rs"]
#[allow(dead_code)]
mod scope_filler;

use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{PlaceKind, Value, ValueType};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_gpu_jobs::forms::waits::{self, AFTER_MS};
use pack_gpu_jobs::forms::{
    Blocker, CancelArgs, DeviceClaim, Limits, NETWORK_NONE, OrderClass, OrderOutcome, OrderRef,
    OrderSeen, OrderState, PlaceArgs, Request, Sharing, Wait, WaitEvent, WaitHistory, WaitMember,
    Wishes, WorkloadPin, WorkloadRef,
};
use pack_gpu_jobs::{body, declaration, keys, kinds, verbs, words};
use proofs_host::{Build, Vault, decode, done, refused};
use scope_filler::{FILLER, FINISH, Finish, SCOPE_FORM, machine};
use std::collections::{BTreeMap, BTreeSet};

const SET: Name = Name::new("setting.set");
/// The Setting as these doors set it: well under its default, so that a few passes of the loops cross it.
const MARK: u64 = 100_000;
/// One pass of both loops: the clock moves past their cadence.
const PASS: u64 = 31_000;
/// The cap the orders of these doors count against.
const CAP: &str = "gpu-wait-door";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("gpu.test_world"), &[b"home"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("gpu.test_world"), &[b"elsewhere"]))
}

/// A rooted vault with the pack and the pack that fills its scope, each installed.
fn vault() -> Vault {
    let (filler, filler_body) = scope_filler::filler();
    let build = Build::default()
        .with_pack(declaration(), body())
        .with_pack(filler.clone(), filler_body);
    let mut vault = Vault::open(build);
    vault.install(&declaration());
    vault.install(&filler);
    vault
}

/// The Owner sets a Setting at the vault; a risky one is confirmed by him.
fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    vault.done_or_confirmed(answer, &SET);
}

fn after_ms(vault: &mut Vault, ms: u64) {
    set(vault, AFTER_MS, Value::Int(ms as i64));
}

/// The Owner names the pack that fills the scope and lets the machine run work.
fn serving(vault: &mut Vault) {
    set(vault, keys::SCOPE_FILLED_BY, Value::Text(FILLER.into()));
    set(vault, keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
}

/// How many attempts may be open under the cap of these doors.
fn cap(vault: &mut Vault, most: i64) {
    set(
        vault,
        keys::CAPS,
        Value::Map(BTreeMap::from([(CAP.to_string(), Value::Int(most))])),
    );
}

fn pin() -> WorkloadPin {
    let device = DeviceClaim {
        kind: Name::new("gpu"),
        count: 1,
        memory_mib: 16_000,
        features: Vec::new(),
        sharing: Sharing::Exclusive,
    };
    let request = Request {
        threads: 4,
        memory_mib: 8_000,
        disk_mib: 1_000,
        devices: vec![device],
        tools: Vec::new(),
        whole_machine: false,
    };
    WorkloadPin {
        spec: b"a workload that waits".to_vec(),
        scope_form: SCOPE_FORM,
        args: Vec::new(),
        request,
        network: NETWORK_NONE,
        require: Vec::new(),
        outputs: Vec::new(),
        retry_safe: true,
        resumable: false,
    }
}

fn order_of(workload: Id, limits: Limits) -> PlaceArgs {
    PlaceArgs {
        workload,
        request: None,
        cutoff_ms: None,
        limits,
        wishes: Wishes::default(),
        class: OrderClass::Normal,
        wait: Wait::Open,
        retry_on: Vec::new(),
        rent_from: None,
        after: None,
        output_to: None,
    }
}

/// Limits to the one machine of the stand-in scope.
fn on_the_machine() -> Limits {
    Limits {
        machines: vec![machine()],
        ..Limits::default()
    }
}

/// Limits to the cap of these doors.
fn under_the_cap() -> Limits {
    Limits {
        caps: vec![CAP.to_string()],
        ..Limits::default()
    }
}

/// The Owner places one order at `home`: its id and the moment it opened.
fn placed(vault: &mut Vault, limits: Limits) -> (Id, Moment) {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(), home());
    let outcome: OrderOutcome =
        vault.owner(verbs::ORDER_PLACE, &order_of(workload, limits), home());
    (outcome.order, seen(vault, outcome.order).row.placed_at)
}

fn cancel(vault: &mut Vault, order: Id) {
    let args = CancelArgs {
        order,
        why: words::STOPPED,
        key: None,
    };
    let _: OrderOutcome = vault.owner(verbs::ORDER_CANCEL, &args, home());
}

/// `n` passes of both loops, none of them refused.
fn passes(vault: &mut Vault, n: usize) {
    for _ in 0..n {
        let report = vault.tick_after(PASS);
        assert!(
            report.refused.is_empty(),
            "a pass of the loops is not refused: {:?}",
            report.refused
        );
    }
}

fn seen(vault: &mut Vault, order: Id) -> OrderSeen {
    vault.owner(verbs::ORDER_READ, &OrderRef { order }, home())
}

/// The frame of `gpu.order.read`: the order's reference, then `tail` as it is.
fn read_frame(order: Id, tail: &[u8]) -> ActInput {
    let reference = postcard::to_allocvec(&OrderRef { order }).expect("plain data");
    ActInput {
        args: [reference, tail.to_vec()].concat(),
        ..ActInput::default()
    }
}

fn history(vault: &mut Vault, order: Id) -> WaitHistory {
    let answer = vault.owner_frame(verbs::ORDER_READ, read_frame(order, waits::TAG), home());
    let read: WaitHistory = decode(&done(answer, &verbs::ORDER_READ).0);
    assert_eq!(read.order, order);
    let order_of_events: Vec<(Moment, Id)> = read
        .events
        .iter()
        .map(|event| (event.at, event.id))
        .collect();
    let mut sorted = order_of_events.clone();
    sorted.sort();
    assert_eq!(order_of_events, sorted, "the events come by (at, id)");
    read
}

fn own(read: &WaitHistory) -> Vec<&WaitEvent> {
    read.events.iter().filter(|event| !event.queue).collect()
}

fn queued(read: &WaitHistory) -> Vec<&WaitEvent> {
    read.events.iter().filter(|event| event.queue).collect()
}

fn reason(word: Name, machine: Option<Id>, key: Option<Name>) -> Blocker {
    Blocker {
        word,
        machine,
        key,
        clears_at: None,
    }
}

/// The last placement of an order: the key its attempt runs under.
fn attempt_key(vault: &mut Vault, order: Id) -> Id {
    let read = seen(vault, order);
    read.placements
        .last()
        .map(|(_, placement)| placement.key)
        .expect("the order was placed")
}

/// The workload of the order's attempt ends on the machine with exit 0.
fn finish(vault: &mut Vault, order: Id) {
    let key = attempt_key(vault, order);
    let finish = Finish {
        key,
        exit: 0,
        occupied_ms: 1_000,
        outputs: Vec::new(),
    };
    done(
        vault.owner_answer(FINISH, &finish, core_vault::log::log_place()),
        &FINISH,
    );
}

#[test]
fn waiting_order_has_one_crossing() {
    // The declaration: one normal Vault Int Setting with its default, and two kinds that go with an order.
    let declared = declaration();
    let keys_of: Vec<_> = declared
        .keys
        .iter()
        .filter(|key| key.name == AFTER_MS)
        .collect();
    let [key] = keys_of.as_slice() else {
        panic!("one declaration of {AFTER_MS}: {keys_of:?}")
    };
    assert_eq!(
        (key.value_type, key.places.clone()),
        (ValueType::Int, vec![PlaceKind::Vault])
    );
    assert!(key.set_by.is_normal(), "{AFTER_MS} is a normal Setting");
    assert_eq!(key.default, Value::Int(waits::AFTER_MS_DEFAULT));
    assert_eq!(waits::AFTER_MS_DEFAULT, 3_600_000, "an hour by default");
    let order_kind = declared
        .kinds
        .iter()
        .find(|kind| kind.name == kinds::ORDER)
        .expect("the order's kind");
    assert!(
        kinds::OF_AN_ORDER
            .iter()
            .all(|kind| order_kind.erased_with.contains(kind)),
        "the old linkage stands"
    );
    for kind in waits::ALL {
        assert!(
            declared.kinds.iter().any(|declared| &declared.name == kind),
            "{kind} is declared"
        );
        assert!(
            order_kind.erased_with.contains(kind),
            "{kind} goes with its order's erase"
        );
    }

    let mut vault = vault();
    after_ms(&mut vault, MARK);
    // An order limited to the machine, which offers nothing yet: it waits, and its reasons do not change.
    let (order, opened) = placed(&mut vault, on_the_machine());
    let not_ready = reason(words::MACHINE_NOT_READY, Some(machine()), None);
    passes(&mut vault, 3);
    assert!(
        history(&mut vault, order).events.is_empty(),
        "under the mark nothing crossed"
    );
    let plain = seen(&mut vault, order);
    assert_eq!(
        plain.state.state,
        OrderState::Open {
            blocked: vec![not_ready.clone()],
            earliest: None
        }
    );
    passes(&mut vault, 1);
    let first = history(&mut vault, order);
    let member = WaitMember {
        order,
        blocked: vec![not_ready.clone()],
        earliest: None,
    };
    let [mine] = own(&first)[..] else {
        panic!("one crossing of the order: {first:?}")
    };
    assert_eq!(
        (mine.since, mine.active, mine.members.clone()),
        (opened, true, vec![member.clone()])
    );
    assert!(
        mine.at.0 - mine.since.0 >= MARK,
        "it crossed once it had waited the mark: {mine:?}"
    );
    assert!(
        mine.at.0 - mine.since.0 < MARK + PASS,
        "at the first pass past the mark: {mine:?}"
    );
    let [queue] = queued(&first)[..] else {
        panic!("one crossing of the queue: {first:?}")
    };
    assert_eq!(
        (queue.since, queue.at, queue.active),
        (opened, mine.at, true),
        "the backlog began with the order"
    );
    assert_eq!(queue.members, vec![member], "its one member, as it waited");
    assert_ne!(queue.id, mine.id, "two causes, two ids");

    // Unchanged waits, a lower and a higher mark, and a vault opened again: no second crossing, none taken back.
    passes(&mut vault, 5);
    assert_eq!(
        history(&mut vault, order),
        first,
        "once a spell, not once a pass"
    );
    after_ms(&mut vault, 0);
    passes(&mut vault, 1);
    after_ms(&mut vault, 10 * MARK);
    passes(&mut vault, 1);
    vault.reopen();
    passes(&mut vault, 2);
    assert_eq!(
        history(&mut vault, order),
        first,
        "a live change neither repeats nor takes back a crossing"
    );
    after_ms(&mut vault, MARK);
    assert_eq!(
        seen(&mut vault, order),
        plain,
        "the plain read is the order as before"
    );

    // The selector is exact: any other tail is refused; out of reach both reads give the same concealed word.
    let tails: [&[u8]; 5] = [b"wai", b"waitt", b"WAIT", b"\0", b"wait\0"];
    for tail in tails {
        let refusal =
            refused(vault.owner_frame(verbs::ORDER_READ, read_frame(order, tail), home()));
        assert_eq!(
            refusal.word,
            words::INPUT_UNREADABLE,
            "the tail {tail:?} is refused"
        );
    }
    let plain_away =
        refused(vault.owner_answer(verbs::ORDER_READ, &OrderRef { order }, elsewhere()));
    let waits_away = refused(vault.owner_frame(
        verbs::ORDER_READ,
        read_frame(order, waits::TAG),
        elsewhere(),
    ));
    assert_eq!(
        (plain_away.word.clone(), waits_away.word),
        (words::NO_SUCH_ORDER, plain_away.word)
    );

    // The machine recovers: the order is admitted, launched and runs. Both spells end, and nothing more crosses.
    serving(&mut vault);
    passes(&mut vault, 3);
    let running = seen(&mut vault, order);
    assert_eq!(
        running.state.state,
        OrderState::Placed { n: 1 },
        "{running:?}"
    );
    let ended = history(&mut vault, order);
    assert_eq!(
        ended
            .events
            .iter()
            .map(|event| (event.id, event.active))
            .collect::<Vec<_>>(),
        first
            .events
            .iter()
            .map(|event| (event.id, false))
            .collect::<Vec<_>>()
    );
    finish(&mut vault, order);
    passes(&mut vault, 2);
    assert_eq!(seen(&mut vault, order).state.state, OrderState::Done);
    assert_eq!(history(&mut vault, order), ended);

    // A fast start: placed, launched and ended within the mark. Nothing crosses after, however long.
    let (fast, _) = placed(&mut vault, Limits::default());
    passes(&mut vault, 1);
    finish(&mut vault, fast);
    passes(&mut vault, 6);
    assert_eq!(seen(&mut vault, fast).state.state, OrderState::Done);
    assert!(
        history(&mut vault, fast).events.is_empty(),
        "a start within the mark crosses nothing"
    );

    // A cancel before the mark: nothing crosses. A cancel after a crossing: the wait is over.
    cap(&mut vault, 0);
    let (early, _) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 1);
    cancel(&mut vault, early);
    passes(&mut vault, 5);
    assert_eq!(seen(&mut vault, early).state.state, OrderState::Cancelled);
    assert!(
        history(&mut vault, early).events.is_empty(),
        "a cancel ends the wait before it crossed"
    );
    let (late, late_opened) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 4);
    let crossed = history(&mut vault, late);
    let capped = WaitMember {
        order: late,
        blocked: vec![reason(words::CAP_FULL, None, Some(keys::CAPS))],
        earliest: None,
    };
    assert_eq!(
        crossed.events.len(),
        2,
        "its own wait and the queue's: {crossed:?}"
    );
    assert!(crossed.events.iter().all(|event| event.since == late_opened
        && event.active
        && event.members == vec![capped.clone()]));
    cancel(&mut vault, late);
    passes(&mut vault, 1);
    let over = history(&mut vault, late);
    assert_eq!(
        over.events
            .iter()
            .map(|event| (event.id, event.active))
            .collect::<Vec<_>>(),
        crossed
            .events
            .iter()
            .map(|event| (event.id, false))
            .collect::<Vec<_>>()
    );
}

#[test]
fn quiet_queue_survives_turnover() {
    let mut vault = vault();
    serving(&mut vault);
    after_ms(&mut vault, MARK);
    cap(&mut vault, 0);
    let capped = |order: Id| WaitMember {
        order,
        blocked: vec![reason(words::CAP_FULL, None, Some(keys::CAPS))],
        earliest: None,
    };
    // A waits; between two passes B comes and A goes. The backlog never emptied: it is one spell from A's opening.
    let (a, a_opened) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 2);
    let (b, b_opened) = placed(&mut vault, under_the_cap());
    cancel(&mut vault, a);
    passes(&mut vault, 1);
    assert!(
        history(&mut vault, b).events.is_empty(),
        "under the mark nothing crossed"
    );
    passes(&mut vault, 1);
    let first = history(&mut vault, b);
    let [quiet] = &first.events[..] else {
        panic!("the queue's crossing alone, B's own wait is young: {first:?}")
    };
    assert!(quiet.queue && quiet.active, "{quiet:?}");
    assert_eq!(
        (quiet.since, quiet.members.clone()),
        (a_opened, vec![capped(b)]),
        "from A's opening, with B alone"
    );
    assert!(
        quiet.at.0 - b_opened.0 < MARK,
        "though every order in it is younger than the mark"
    );
    assert!(
        history(&mut vault, a).events.is_empty(),
        "A had left: it is no member"
    );

    // C comes and B goes, again between passes: the oldest dropping out is no new crossing.
    let (c, _) = placed(&mut vault, under_the_cap());
    cancel(&mut vault, b);
    passes(&mut vault, 2);
    assert!(
        history(&mut vault, c).events.is_empty(),
        "no second crossing of the same backlog"
    );
    assert_eq!(history(&mut vault, b), first);

    // A real start resets the queue: the spell is over.
    cap(&mut vault, 1);
    passes(&mut vault, 2);
    assert!(matches!(
        seen(&mut vault, c).state.state,
        OrderState::Placed { n: 1 }
    ));
    let reset = history(&mut vault, b);
    assert_eq!(
        reset
            .events
            .iter()
            .map(|event| (event.id, event.active))
            .collect::<Vec<_>>(),
        vec![(quiet.id, false)]
    );
    finish(&mut vault, c);
    passes(&mut vault, 2);
    assert_eq!(seen(&mut vault, c).state.state, OrderState::Done);
    assert!(
        history(&mut vault, c).events.is_empty(),
        "C started within the mark"
    );

    // A later quiet spell, after the backlog emptied: a new id, measured from its refill, one incident for both
    // of its members.
    cap(&mut vault, 0);
    let (d, d_opened) = placed(&mut vault, under_the_cap());
    let (d2, _) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 4);
    let later = history(&mut vault, d);
    let [again] = queued(&later)[..] else {
        panic!("one crossing of the queue: {later:?}")
    };
    let mut both = vec![capped(d), capped(d2)];
    both.sort_by_key(|member| member.order);
    assert_eq!(
        (again.since, again.members.clone(), again.active),
        (d_opened, both, true)
    );
    assert_ne!(again.id, quiet.id, "a later spell has its own id");
    let [d_own] = own(&later)[..] else {
        panic!("D's own wait crossed on the same pass: {later:?}")
    };
    assert_eq!((d_own.since, d_own.at), (d_opened, again.at));
    assert_eq!(
        queued(&history(&mut vault, d2)),
        vec![again],
        "each member reads the same incident"
    );

    // D and D2 go and E comes after them, between two passes: a known empty gap, so the backlog begins again at E.
    cancel(&mut vault, d);
    cancel(&mut vault, d2);
    let (e, e_opened) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 4);
    let last = history(&mut vault, e);
    let [third] = queued(&last)[..] else {
        panic!("one crossing of the queue: {last:?}")
    };
    assert_eq!(
        (third.since, third.members.clone()),
        (e_opened, vec![capped(e)])
    );
    assert!(
        history(&mut vault, d)
            .events
            .iter()
            .all(|event| !event.active),
        "D's spells are over"
    );

    // At zero an order crosses at its first observation; the queue's spell crossed already and does not again.
    after_ms(&mut vault, 0);
    let (f, f_opened) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 1);
    let first_look = history(&mut vault, f);
    let [f_own] = &first_look.events[..] else {
        panic!("F's own crossing alone: {first_look:?}")
    };
    assert_eq!(
        (f_own.queue, f_own.since, f_own.active),
        (false, f_opened, true)
    );

    // The Owner, reading every order and keeping each id once, sees each incident once.
    let orders = [a, b, c, d, d2, e, f];
    let incidents: BTreeSet<Id> = orders
        .into_iter()
        .flat_map(|order| {
            queued(&history(&mut vault, order))
                .into_iter()
                .map(|event| event.id)
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(incidents, BTreeSet::from([quiet.id, again.id, third.id]));
}

fn direct(vault: &mut Vault, job: Name) -> pack_gpu_jobs::forms::PassReport {
    vault.owner(job, &(), home())
}

#[test]
fn direct_pass_tracks_an_unserved_assignment_and_a_fast_end() {
    use pack_gpu_jobs::jobs::{LOOP_PLACE, LOOP_SERVE};
    let mut vault = vault();
    after_ms(&mut vault, MARK);
    serving(&mut vault);
    direct(&mut vault, LOOP_SERVE);
    let (id, opened) = placed(&mut vault, on_the_machine());
    let placed_now = direct(&mut vault, LOOP_PLACE);
    assert_eq!(placed_now.placed, [(id, 1, machine())]);
    vault.machine.later(PASS);
    after_ms(&mut vault, PASS);
    direct(&mut vault, LOOP_PLACE);
    let first = history(&mut vault, id);
    assert_eq!(first.events.len(), 2);
    for event in &first.events {
        assert_eq!(event.since, opened);
        assert!(event.active);
        assert_eq!(
            event.members[0].blocked,
            [reason(words::ATTEMPT_OPEN, Some(machine()), None)]
        );
    }
    // A real start hides between two placing passes. Its final state is
    // already terminal by the time the second one can see the attempt.
    assert_eq!(direct(&mut vault, LOOP_SERVE).launched, [(id, 1)]);
    let at = Moment(vault.now());
    let key = attempt_key(&mut vault, id);
    let end = Finish {
        key,
        exit: 0,
        occupied_ms: 0,
        outputs: vec![],
    };
    done(vault.owner_answer(FINISH, &end, home()), &FINISH);
    direct(&mut vault, LOOP_SERVE);
    vault.reopen();
    assert_eq!(direct(&mut vault, LOOP_PLACE).closed, [id]);
    let over = history(&mut vault, id);
    assert!(over.events.iter().all(|e| !e.active && e.at <= at));
    assert_eq!(over.events.len(), 2);
}

#[test]
fn a_whole_wait_between_passes_bridges_a_change_of_members() {
    use pack_gpu_jobs::jobs::LOOP_PLACE;
    let mut vault = vault();
    after_ms(&mut vault, MARK);
    let (first, since) = placed(&mut vault, on_the_machine());
    direct(&mut vault, LOOP_PLACE);
    vault.machine.later(PASS);
    let (bridge, _) = placed(&mut vault, on_the_machine());
    cancel(&mut vault, first);
    vault.machine.later(PASS);
    let (last, _) = placed(&mut vault, on_the_machine());
    cancel(&mut vault, bridge);
    vault.machine.later(MARK - 2 * PASS);
    direct(&mut vault, LOOP_PLACE);
    let last_seen = history(&mut vault, last);
    let [queue] = &last_seen.events[..] else {
        panic!("{last_seen:?}")
    };
    assert!(queue.queue && queue.active);
    assert_eq!(queue.since, since);
    assert_eq!(queue.members.len(), 1);
    assert_eq!(queue.members[0].order, last);
    assert!(history(&mut vault, bridge).events.is_empty());
}

#[test]
fn verified_admission_then_refusal_starts_a_fresh_wait() {
    use pack_gpu_jobs::jobs::{LOOP_PLACE, LOOP_SERVE};
    let mut vault = vault();
    after_ms(&mut vault, PASS);
    serving(&mut vault);
    direct(&mut vault, LOOP_SERVE);
    let (predecessor, _) = placed(&mut vault, on_the_machine());
    direct(&mut vault, LOOP_PLACE);
    direct(&mut vault, LOOP_SERVE);
    let workload = seen(&mut vault, predecessor).row.workload;
    let mut args = order_of(workload, on_the_machine());
    args.after = Some(predecessor);
    let OrderOutcome { order, .. } = vault.owner(verbs::ORDER_PLACE, &args, home());
    vault.machine.later(PASS);
    direct(&mut vault, LOOP_PLACE);
    let previous = history(&mut vault, order);
    assert_eq!(own(&previous).len(), 1);
    assert_eq!(
        own(&previous)[0].members[0].blocked,
        [reason(words::AFTER_ORDER, None, None)]
    );
    let end = Finish {
        key: attempt_key(&mut vault, predecessor),
        exit: 0,
        occupied_ms: 0,
        outputs: vec![],
    };
    done(vault.owner_answer(FINISH, &end, home()), &FINISH);
    direct(&mut vault, LOOP_SERVE);
    assert_eq!(direct(&mut vault, LOOP_PLACE).closed, [predecessor]);
    assert_eq!(
        direct(&mut vault, LOOP_PLACE).placed,
        [(order, 1, machine())]
    );
    assert!(!own(&history(&mut vault, order))[0].active);
    // The gate really cleared, then execution was turned off before the launch.
    set(
        &mut vault,
        keys::MACHINE_EXECUTION,
        Value::Name(Name::new("off")),
    );
    direct(&mut vault, LOOP_SERVE);
    direct(&mut vault, LOOP_PLACE);
    let fallback = Moment(vault.now());
    assert_eq!(own(&history(&mut vault, order)).len(), 1);
    vault.reopen();
    vault.machine.later(PASS);
    direct(&mut vault, LOOP_PLACE);
    let later = history(&mut vault, order);
    let crossings = own(&later);
    assert_eq!(crossings.len(), 2, "{later:?}");
    assert_ne!(crossings[0].id, crossings[1].id);
    assert!(crossings[1].active);
    assert_eq!(crossings[1].since, fallback);
}

#[test]
fn walked_order_forms_round_trip_both_gate_answers() {
    use core_pack_api::FormWalker;
    use pack_gpu_jobs::forms::{names, walk};

    struct RoundTrip {
        inputs: [Vec<u8>; 2],
        answers: [Vec<u8>; 2],
        walked: Vec<Name>,
    }
    impl FormWalker for RoundTrip {
        fn bytes(&mut self, _: Name) {}
        fn form<T: serde::Serialize + serde::de::DeserializeOwned + 'static>(
            &mut self,
            name: Name,
        ) {
            let cases = if name == names::ORDER_QUERY {
                &self.inputs
            } else if name == names::ORDER_SEEN {
                &self.answers
            } else {
                return;
            };
            for bytes in cases {
                let (read, rest) = postcard::take_from_bytes::<T>(bytes).expect("walked form");
                assert!(rest.is_empty());
                assert_eq!(&postcard::to_allocvec(&read).unwrap(), bytes);
            }
            self.walked.push(name);
        }
    }
    let mut vault = vault();
    after_ms(&mut vault, 0);
    let (order, _) = placed(&mut vault, on_the_machine());
    direct(&mut vault, pack_gpu_jobs::jobs::LOOP_PLACE);
    let mut check = RoundTrip {
        inputs: [read_frame(order, &[]).args, read_frame(order, b"wait").args],
        answers: [
            postcard::to_allocvec(&seen(&mut vault, order)).unwrap(),
            postcard::to_allocvec(&history(&mut vault, order)).unwrap(),
        ],
        walked: Vec::new(),
    };
    walk(&mut check);
    assert_eq!(check.walked, [names::ORDER_QUERY, names::ORDER_SEEN]);
}

#[test]
fn fast_start_resets_the_backlog_once_even_after_the_order_closes() {
    use pack_gpu_jobs::jobs::{LOOP_PLACE, LOOP_SERVE};
    let mut vault = vault();
    after_ms(&mut vault, MARK);
    serving(&mut vault);
    cap(&mut vault, 0);
    let (waiting, opened) = placed(&mut vault, under_the_cap());
    direct(&mut vault, LOOP_PLACE);
    vault.machine.later(MARK);
    direct(&mut vault, LOOP_PLACE);
    let first = history(&mut vault, waiting);
    assert_eq!(queued(&first)[0].since, opened);
    direct(&mut vault, LOOP_SERVE);
    let (fast, _) = placed(&mut vault, on_the_machine());
    direct(&mut vault, LOOP_PLACE);
    assert_eq!(direct(&mut vault, LOOP_SERVE).launched, [(fast, 1)]);
    let progress = Moment(vault.now());
    let key = attempt_key(&mut vault, fast);
    let end = Finish {
        key,
        exit: 0,
        occupied_ms: 0,
        outputs: vec![],
    };
    done(vault.owner_answer(FINISH, &end, home()), &FINISH);
    direct(&mut vault, LOOP_SERVE);
    vault.reopen();
    vault.machine.later(PASS);
    assert_eq!(direct(&mut vault, LOOP_PLACE).closed, [fast]);
    let reset = history(&mut vault, waiting);
    assert!(!queued(&reset)[0].active);
    assert_eq!(own(&reset), own(&first));
    vault.machine.later(MARK - PASS);
    direct(&mut vault, LOOP_PLACE);
    let current = history(&mut vault, waiting);
    assert_eq!(own(&current), own(&first));
    let events = queued(&current);
    assert_eq!(events.len(), 2);
    assert!(events[1].active);
    assert_eq!(events[1].since, progress);
    assert_ne!(events[0].id, events[1].id);
    assert_eq!(events[1].members.len(), 1);
    assert_eq!(events[1].members[0].order, waiting);
    vault.machine.later(MARK);
    direct(&mut vault, LOOP_PLACE);
    assert_eq!(history(&mut vault, waiting), current);
    assert!(history(&mut vault, fast).events.is_empty());
}

fn placed_at(vault: &mut Vault, limits: Limits, place: Place) -> Id {
    let WorkloadRef { workload } = vault.owner(verbs::WORKLOAD_PIN, &pin(), place);
    let outcome: OrderOutcome = vault.owner(verbs::ORDER_PLACE, &order_of(workload, limits), place);
    outcome.order
}

fn bytes_contain_id(bytes: &[u8], id: Id) -> bool {
    let needle = id.to_stored();
    bytes.windows(needle.len()).any(|window| window == needle)
}

fn stored_rows_in_tables_holding(vault: &mut Vault, tables: &[Name], id: Id) -> usize {
    let count = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| tables.contains(&key.table) || tables.contains(&row.kind))
        .filter(|(key, row)| bytes_contain_id(&key.key, id) || bytes_contain_id(&row.body, id))
        .count();
    vault.reopen();
    count
}

#[test]
fn erased_member_leaves_no_stale_queue_crossing_reference() {
    use pack_gpu_jobs::jobs::LOOP_PLACE;

    let mut vault = vault();
    after_ms(&mut vault, MARK);
    cap(&mut vault, 0);
    let (a, _) = placed(&mut vault, under_the_cap());
    let (b, _) = placed(&mut vault, under_the_cap());
    passes(&mut vault, 4);

    let before = history(&mut vault, b);
    let [crossing] = queued(&before)[..] else {
        panic!("one queue crossing before erase: {before:?}")
    };
    let mut expected_before = vec![a, b];
    expected_before.sort();
    let members_before: Vec<Id> = crossing.members.iter().map(|m| m.order).collect();
    assert!(crossing.queue);
    assert_eq!(members_before, expected_before);

    let receipts = vault.erase(&RowKey::by_id(kinds::ORDER, a), home());
    assert!(
        !receipts.iter().any(|r| r.verb == LOOP_PLACE),
        "immediate check runs before any subsequent placing pass"
    );
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], a),
        0,
        "no surviving gpu.wait_history row may retain erased order A"
    );
    assert!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], b) > 0,
        "surviving order B remains indexed in gpu.wait_history"
    );

    let after_erase = history(&mut vault, b);
    let [surviving] = queued(&after_erase)[..] else {
        panic!("surviving order B still reads the queue crossing: {after_erase:?}")
    };
    assert_eq!(
        (surviving.id, surviving.queue, surviving.since, surviving.at),
        (crossing.id, true, crossing.since, crossing.at)
    );
    let members_after: Vec<Id> = surviving.members.iter().map(|m| m.order).collect();
    assert_eq!(members_after, vec![b]);

    direct(&mut vault, LOOP_PLACE);
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY, waits::CURSOR], a),
        0,
        "no gpu.wait_history or gpu.wait_cursor row may retain erased order A after placing pass"
    );

    vault.erase(&RowKey::by_id(kinds::ORDER, b), home());
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], a),
        0
    );
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], b),
        0,
        "no surviving gpu.wait_history row may retain erased order B"
    );
    direct(&mut vault, LOOP_PLACE);
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY, waits::CURSOR], b),
        0
    );
}

#[test]
fn erased_member_keeps_other_surviving_members_and_place_isolation() {
    use pack_gpu_jobs::jobs::LOOP_PLACE;

    let mut vault = vault();
    after_ms(&mut vault, MARK);
    cap(&mut vault, 0);
    let (a, _) = placed(&mut vault, under_the_cap());
    let (b, _) = placed(&mut vault, under_the_cap());
    let (c, _) = placed(&mut vault, under_the_cap());
    let away = placed_at(&mut vault, under_the_cap(), elsewhere());
    passes(&mut vault, 4);

    let before = history(&mut vault, b);
    let [crossing] = queued(&before)[..] else {
        panic!("one queue crossing before erase: {before:?}")
    };
    let mut expected_before = vec![a, b, c];
    expected_before.sort();
    let members_before: Vec<Id> = crossing.members.iter().map(|m| m.order).collect();
    assert_eq!(members_before, expected_before);

    let receipts = vault.erase(&RowKey::by_id(kinds::ORDER, a), home());
    assert!(!receipts.iter().any(|r| r.verb == LOOP_PLACE));
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], a),
        0
    );

    let mut expected_after = vec![b, c];
    expected_after.sort();
    for surviving_order in [b, c] {
        let after = history(&mut vault, surviving_order);
        let [event] = queued(&after)[..] else {
            panic!("surviving order still reads the queue crossing: {after:?}")
        };
        assert_eq!(
            (event.id, event.queue, event.since, event.at),
            (crossing.id, true, crossing.since, crossing.at)
        );
        let members: Vec<Id> = event.members.iter().map(|m| m.order).collect();
        assert_eq!(members, expected_after);
    }

    let receipts_away = vault.erase(&RowKey::by_id(kinds::ORDER, away), elsewhere());
    assert!(!receipts_away.iter().any(|r| r.verb == LOOP_PLACE));
    assert_eq!(
        stored_rows_in_tables_holding(&mut vault, &[waits::HISTORY], away),
        0
    );
    let after_away = history(&mut vault, c);
    let [event] = queued(&after_away)[..] else {
        panic!("other place erase leaves home members intact: {after_away:?}")
    };
    let members: Vec<Id> = event.members.iter().map(|m| m.order).collect();
    assert_eq!(members, expected_after);
}
