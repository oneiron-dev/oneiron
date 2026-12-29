//! What becomes of an attempt whose host could not make its unit, or cannot say whether it started it. And what a
//! decider is asked on an order's way, and what becomes of its picks.

use crate::laboratory::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_gpu_jobs::declaration::defaults::WRITE_OFF_WAIT_MS;
use pack_gpu_jobs::forms::*;
use pack_gpu_jobs::rank::RANK_RULE;
use pack_gpu_jobs::{jobs, keys, verbs, words};
use proofs_host::refused;

/// What the base host says when systemd 262 refuses the held service of an attempt, as it refused the first card
/// proof's (`hosts/job-unit/README.md`).
const SAID: &str = "`systemd-run --unit=oneiron-job-01ab --slice=oneiron-job-01ab.slice` exited with 1: \
    Failed to start transient path unit: Failed to set unit properties: Invalid argument";

/// A named decider is asked at each slot that leaves a choice, with a phrase of facts for every option, and its pick
/// stands: which order goes first, which machine it takes or that it waits for a better one, and what follows an end.
/// A pick it was not offered leaves the rule's. An order that does not wait is offered no wait, and one for a single
/// machine asks nobody.
#[test]
fn gpu_decide_wires_rank_place_wait_and_after_with_facts() {
    let mut rig = Rig::open();
    let (home, node) = (rig.home_id, rig.node_id);
    rig.home
        .put_setting(keys::DECIDE_FILLED_BY, Value::Text(STAND_IN.to_string()));
    rig.home
        .put_setting(keys::DECIDE_PLACE_WAIT_REASK_MS, Value::Int(5_000));
    let asks = |rig: &Rig| std::mem::take(&mut rig.scope.known().slot_asks);
    let ids = |ask: &SlotAsk| -> Vec<String> {
        let mut options = ask.options.iter();
        assert!(options.all(|one| !one.facts.is_empty()), "{ask:?}");
        ask.options.iter().map(|one| one.id.clone()).collect()
    };

    // Home alone offers itself, and a wait is a choice beside it. It stands until its moment: nobody is asked before.
    let _: PassReport = rig.home.owner(jobs::LOOP_SERVE, &(), world());
    let waits = order(&mut rig.home, &pin("waits"), world(), |o| {
        o.retry_on = vec![words::EXITED];
    });
    rig.scope.known().slot_picks.push_back("wait".into());
    assert!(rig.place().placed.is_empty());
    let reask = Some(Moment(rig.home.now() + 5_000));
    assert!(rig.place().placed.is_empty());
    let state = rig.seen(waits).state;
    assert_eq!(state.retry_not_before, reask);
    let told = Blocker {
        word: words::RETRY_NOT_BEFORE,
        machine: None,
        key: Some(keys::DECIDE_PLACE_WAIT_REASK_MS),
        clears_at: reask,
    };
    let open = OrderState::Open {
        blocked: vec![told],
        earliest: reask,
    };
    assert_eq!(state.state, open);
    let asked = asks(&rig);
    assert_eq!((asked.len(), &asked[0].slot), (1, &slots::PLACE));
    assert_eq!(ids(&asked[0]), [home.to_hex(), "wait".into()]);

    // It is asked again at that moment. The node offers nothing yet, so a pick of it leaves the rule's.
    rig.later(5_000);
    rig.scope.known().slot_picks.push_back(node.to_hex());
    assert_eq!(rig.place().placed, [(waits, 1, home)]);
    let placed = rig.seen(waits);
    let kept = &placed.placements[0].1.placed;
    assert_eq!(kept.by, DECIDED_BY_DEFAULT);
    assert!(kept.why.contains("picked none of the options"));

    // The order lists the exit, so the rule would try again. The decider gives it up.
    rig.serve();
    let key = key_of(&placed, 1);
    rig.scope.end(home, key, words::EXITED, Some(1), 100);
    rig.serve();
    rig.scope.known().slot_picks.push_back("give_up".into());
    assert_eq!(rig.place().closed, [waits]);
    let given_up = OrderState::GivenUp { why: words::EXITED };
    assert_eq!(rig.seen(waits).state.state, given_up);
    let asked = asks(&rig);
    let after = asked.last().expect("a question");
    assert_eq!((&after.slot, &*after.default), (&slots::AFTER, "retry_at"));
    assert_eq!(ids(after), ["retry_at", "give_up"]);

    // The third goes first and the others keep their order. It takes the node, though it wishes for home.
    let [first, second, third] = ["first", "second", "third"].map(|tag| {
        order(&mut rig.home, &pin(tag), world(), |o| {
            o.wishes.machine = Some(home);
        })
    });
    rig.scope.known().slot_picks = [third.to_hex(), node.to_hex()].into();
    let placed = [(third, 1, node), (first, 1, home), (second, 1, home)];
    assert_eq!(rig.place().placed, placed);
    let row = &rig.seen(third).placements[0].1;
    assert_eq!([&row.ranked.by, &row.placed.by], [&STAND_IN; 2]);
    let asked = asks(&rig);
    let (rank, place) = (&asked[0], &asked[1]);
    assert_eq!((&rank.slot, &rank.default), (&slots::RANK, &first.to_hex()));
    assert_eq!(ids(rank), [first, second, third].map(|id| id.to_hex()));
    let default = home.to_hex();
    assert_eq!((&place.slot, &place.default), (&slots::PLACE, &default));
    assert_eq!(ids(place), [default, node.to_hex(), "wait".into()]);

    // A wait ends with the order's own at the latest.
    let until = Moment(rig.home.now() + 1_000);
    let timed = order(&mut rig.home, &pin("timed"), world(), |o| {
        o.wait = Wait::Until(until);
    });
    rig.scope.known().slot_picks.push_back("wait".into());
    assert!(rig.place().placed.is_empty());
    assert_eq!(rig.seen(timed).state.retry_not_before, Some(until));
    rig.later(1_000);
    assert_eq!(rig.place().closed, [timed]);

    order(&mut rig.home, &pin("now"), world(), |o| o.wait = Wait::No);
    assert_eq!(rig.place().placed.len(), 1);
    let asked = asks(&rig);
    let now = asked.last().expect("a question");
    assert_eq!((&now.slot, now.options.len()), (&slots::PLACE, 2));
    assert!(!ids(now).contains(&"wait".to_owned()));

    let bound = rig.order("bound", node, world());
    assert_eq!(rig.place().placed, [(bound, 1, node)]);
    assert!(asks(&rig).is_empty());
}

/// Under steering a placement tells of the line at its own place alone, and so it does of a decider's pick: neither the
/// orders of another place that it was picked from, nor what the decider said of them all. After a miss the line's own
/// reason stands, and the miss behind it. Looking ahead asks nobody.
#[test]
fn a_rank_pick_tells_a_place_of_its_own_orders_alone_and_a_miss_keeps_the_lines_reason() {
    let mut rig = Rig::open();
    let home = rig.home_id;
    let steered = Value::List(vec![Value::Text(world().world.to_hex())]);
    rig.home.put_setting(keys::STEER_WORLDS, steered);
    rig.home
        .put_setting(keys::DECIDE_FILLED_BY, Value::Text(STAND_IN.to_string()));
    let _: PassReport = rig.home.owner(jobs::LOOP_SERVE, &(), world());
    let at_two_places = |rig: &mut Rig, tags: [&str; 2]| {
        tags.map(|tag| order(&mut rig.home, &pin(tag), facet(tag), |_| {}))
    };

    let [older, newer] = at_two_places(&mut rig, ["a", "b"]);
    rig.scope.known().slot_picks.push_back(newer.to_hex());
    assert_eq!(rig.place().placed, [(newer, 1, home), (older, 1, home)]);
    let asked = std::mem::take(&mut rig.scope.known().slot_asks);
    let asked: Vec<_> = asked.into_iter().map(|ask| ask.slot).collect();
    assert_eq!(asked, [slots::RANK, slots::PLACE, slots::PLACE]);
    let ranked = &rig.seen(newer).placements[0].1.ranked;
    assert_eq!((&ranked.by, &ranked.pick), (&STAND_IN, &newer.to_hex()));
    assert_eq!(ranked.options, [newer.to_hex()]);
    assert!(!ranked.why.contains("the test's pick"), "{}", ranked.why);

    let [first, _] = at_two_places(&mut rig, ["c", "d"]);
    rig.scope.known().slot_picks.push_back("nobody".into());
    rig.place();
    let ranked = &rig.seen(first).placements[0].1.ranked;
    assert_eq!(ranked.by, DECIDED_BY_DEFAULT);
    let why = &ranked.why;
    assert!(why.starts_with(RANK_RULE), "{why}");
    assert!(why.contains("gpu.order.steer"), "{why}");
    assert!(why.ends_with("picked none of the options"), "{why}");
}

#[test]
fn an_attempt_whose_arm_failed_ends_with_the_backends_words_and_is_never_left_unconfirmed() {
    let (mut vault, scope) = vault(false, None);
    serving(&mut vault);
    scope.fails_to_arm(SAID);
    let order = order(&mut vault, &pin("fails to arm"), world(), |_| {});
    let mut phases = Vec::new();
    let mut first = None;
    for _ in 0..6 {
        passes(&mut vault, 1);
        first = seen(&mut vault, order)
            .attempts
            .first()
            .map(|(_, a)| a.clone());
        phases.extend(first.as_ref().map(|attempt| attempt.phase));
        if first.as_ref().is_some_and(|attempt| attempt.end.is_some()) {
            break;
        }
    }
    let first = first.expect("attempt 1 was launched");
    assert!(!phases.contains(&AttemptPhase::Unconfirmed), "{phases:?}");
    assert_eq!(first.unconfirmed_since, None);
    assert_eq!(first.end, Some(end(words::NEVER_STARTED, None, 0)));
    let ask = |n| OutputAsk {
        order,
        n,
        name: None,
        from: 0,
        len: 0,
    };
    let told: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(1), world());
    assert_eq!(told.said.as_deref(), Some(SAID));

    // The order goes on by its retry rule: attempt 2 starts, with no words of its own.
    passes(&mut vault, 3);
    let read = seen(&mut vault, order);
    assert_eq!(read.state.state, OrderState::Placed { n: 2 });
    assert_eq!(read.attempts[1].1.phase, AttemptPhase::Running);
    let told: OutputsSeen = vault.owner(verbs::OUTPUT_READ, &ask(2), world());
    assert_eq!(told.said, None);
}

#[test]
fn an_exec_the_manager_cannot_answer_is_decided_by_observe_under_a_bound_that_clears() {
    let (mut vault, scope) = vault(false, None);
    serving(&mut vault);
    scope.cannot_tell_the_next_launch();
    let order = order(&mut vault, &pin("cannot tell"), world(), |_| {});
    passes(&mut vault, 4);
    let read = seen(&mut vault, order);
    let attempt = &read.attempts[0].1;
    assert_eq!(attempt.phase, AttemptPhase::Unconfirmed);
    let since = attempt
        .unconfirmed_since
        .expect("unconfirmed from a moment");
    let clears_at = Some(Moment(since.0 + WRITE_OFF_WAIT_MS as u64));
    let OrderState::Open { blocked, earliest } = &read.state.state else {
        panic!("the order does not wait: {:?}", read.state.state)
    };
    let reasons: Vec<_> = blocked
        .iter()
        .map(|reason| (reason.word.clone(), reason.key.clone(), reason.clears_at))
        .collect();
    let unconfirmed = words::ATTEMPT_UNCONFIRMED;
    assert_eq!(
        reasons,
        [(unconfirmed, Some(keys::WRITE_OFF_WAIT_MS), clears_at)]
    );
    assert_eq!(*earliest, clears_at);
    // That moment is the write-off's own: before it the Owner's write-off is refused.
    let first = AttemptRef { order, n: 1 };
    let early = refused(vault.owner_answer(verbs::ATTEMPT_WRITE_OFF, &first, world()));
    assert_eq!(early.word, words::WRITE_OFF_TOO_EARLY);

    // The host's own look decides: once it sees the unit run, the attempt runs and the order is placed again.
    let running = ScopeState::Running { cutoff_at: None };
    let run = (vault.this_machine().id, key_of(&read, 1));
    scope.known().runs.insert(run, running);
    passes(&mut vault, 2);
    let read = seen(&mut vault, order);
    assert_eq!(read.attempts[0].1.phase, AttemptPhase::Running);
    assert_eq!(read.state.state, OrderState::Placed { n: 1 });
}
