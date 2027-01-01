//! Local placement and settlement through the company loop, including lost launch replies.
use core_gate::meter::Stage;
use core_pack_api::base::fingerprint::Id;
use host_home::linked::linked;
use host_job_unit::{Cause, Observation};
use proofs_host::program::Seat;
use proofs_host::seats::{Company, Team, id, shows};
use proofs_host::shows;
use serde_json::{Value, json};

fn accepted(c: &mut Company, attempt: Id, holder: Value) {
    let held = c.metered(attempt).unwrap();
    assert_eq!((held.stage, held.hold.amount), (Stage::Accepted, 6));
    assert!(held.receipts.iter().any(|r| json!(r.for_whom) == holder));
}

fn full(c: &Company, team: &Team, order: &Value) -> bool {
    let bound = c.by(&team.lead, "gpu.order.bound", json!({"order": order}));
    let full = json!([{"word": "gpu.cap_full", "machine": c.status["machine"], "key": null, "clears_at": null}]);
    bound["order"]["state"]["state"]["Open"]["blocked"] == full
}

fn cancel(c: &Company, by: &Seat, order: &Value) -> Value {
    let args = json!({"order": order, "why": "gpu.cancelled", "key": null});
    c.call_as(by, &c.place, "gpu.order.cancel", args)
}

#[test]
fn local_order_reaches_unit_through_normal_loop_passes() {
    let mut c = Company::open(linked);
    c.execution("off");
    c.ample();
    let order = c.order(&c.team, "normal loop", 6_000);
    c.passes(4);
    assert_eq!((c.unit.launches().len(), c.line()), (0, (0, 0)));
    c.execution("on");
    let attempt = c.running(&order);
    c.passes(4);
    assert_eq!((c.unit.launches().len(), c.line()), (1, (6, 0)));
    let plan = c.unit.launches().remove(0);
    let bounds = &plan.request.bounds;
    assert_eq!(
        (bounds.memory_bytes, bounds.disk_bytes),
        (64 << 20, 128 << 20)
    );
    assert_eq!((bounds.tasks, bounds.grace_ms), (16, 1_000));
    assert!(bounds.device.is_none() && !plan.network && plan.file_wall);
    assert_eq!(c.turns(&c.team.room, 32)["turns"], json!([]));
    let rival = &c.rival.lead;
    let read = c.refused(rival, "gpu.order.read", json!({"order": order}));
    assert_eq!(read, "gpu.no_such_order");
    let cancelled = cancel(&c, rival, &order);
    shows!(cancelled, {"error": {"data": {"word": "gpu.no_such_order"}}});
    let holder = c.team.lead.holder();
    accepted(&mut c, attempt, holder);
    c.execution("off");
    c.wakes("paused");
    c.until("the stop", || (c.unit.stops(attempt) > 0).then_some(()));
    c.ended(attempt, Cause::Stopped, None, 1_500);
    c.reach(&order, "Ended");
    assert_eq!(c.line(), (0, 2));
}

#[test]
fn placed_without_attempt_is_not_running_in_reads() {
    let c = Company::open(linked);
    let order = c.order(&c.team, "placed only", 6_000);
    let placed = || (c.read(&order)["state"]["state"]["Placed"]["n"] == 1).then_some(());
    c.until("the placement", placed);
    c.passes(3);
    assert_eq!(c.read(&order)["attempts"], json!([]));
    assert_eq!((c.unit.launches().len(), c.line()), (0, (0, 0)));
    c.ample();
    let attempt = c.running(&order);
    assert_eq!(c.read(&order)["placements"].as_array().unwrap().len(), 1);
    cancel(&c, &c.team.lead, &order);
    assert_eq!(c.reach(&order, "Stopping"), attempt);
    assert!(c.unit.stops(attempt) > 0);
    c.ended(attempt, Cause::Stopped, None, 1_100);
    c.reach(&order, "Ended");
}

#[test]
fn measured_end_verified_with_same_attempt_key() {
    let mut c = Company::open(linked);
    c.ample();
    c.passes(3);
    assert_eq!(
        (c.unit.launches().len(), c.line()),
        (0, (0, 0)),
        "the loops alone buy nothing"
    );
    let order = c.order(&c.team, "measured", 10_000);
    let attempt = c.running(&order);
    assert_eq!(c.line(), (10, 0));
    c.finish(attempt, 0, 2_500);
    c.reach(&order, "Ended");
    let end = &c.read(&order)["attempts"][0][1]["end"];
    shows!(end, {"cause": "gpu.exited", "exit": 0, "occupied_ms": 2_500});
    c.home.reopen();
    c.passes(3);
    let settled = c.metered(attempt).unwrap();
    assert_eq!((settled.stage, settled.hold.charged), (Stage::Settled, 3));
    assert_eq!((c.unit.launches().len(), c.line()), (1, (0, 3)));
}

#[test]
fn race_for_last_allowance_has_one_winner() {
    for (seconds, slots) in [(10, Value::Null), (100, json!(1))] {
        let mut c = Company::of_equals(linked);
        let mut whole = c.limit(None, seconds);
        whole["slots"] = slots;
        let teams = [&c.team, &c.rival];
        let [lead, rival] = teams.map(|team| c.limit(Some(&team.lead), 20));
        c.sign("the last room", vec![whole, lead, rival]);
        let orders = teams.map(|team| c.order(team, &team.grant, 6_000));
        let wins = |i: usize| Some((i, c.attempt(&orders[i], "Running")?));
        let (won, attempt) = c.until("a winner", || wins(0).or_else(|| wins(1)));
        let lost = 1 - won;
        c.until("a word", || {
            full(&c, teams[lost], &orders[lost]).then_some(())
        });
        c.passes(3);
        assert_eq!((c.unit.launches().len(), c.line()), (1, (6, 0)));
        assert_eq!(c.read(&orders[lost])["attempts"], json!([]));
        let holder = teams[lost].lead.holder();
        c.home.reopen();
        c.finish(attempt, 0, 2_000);
        let second = c.running(&orders[lost]);
        accepted(&mut c, second, holder);
    }
}

#[test]
fn ample_home_short_person_room_suspends_visibly_without_send() {
    let c = Company::open(linked);
    c.limits(&[(None, 100), (Some(&c.team.lead), 3)]);
    let order = c.order(&c.team, "short person", 6_000);
    c.until("the word", || full(&c, &c.team, &order).then_some(()));
    c.passes(4);
    let placed = json!({"state": {"state": {"Placed": {"n": 1}}}, "attempts": []});
    shows(&c.read(&order), placed);
    assert_eq!((c.unit.launches().len(), c.line()), (0, (0, 0)));
    cancel(&c, &c.team.lead, &order);
    assert!(!full(&c, &c.team, &order));
    let state = || c.read(&order)["state"]["state"].take();
    c.until("the cancel", || (state() == "Cancelled").then_some(()));
    let bound = c.by(&c.team.lead, "gpu.order.bound", json!({"order": order}));
    shows!(bound, {"order": {"state": {"state": "Cancelled"}}});
}

#[test]
fn seat_gpu_loop_hold_fixes() {
    let c = Company::open(linked);
    let (lead, rival) = (&c.team.lead, &c.rival.lead);
    let mut elsewhere = c.place.clone();
    elsewhere["facet"] = json!({"One": id("another facet")});
    let changed = |person, cap, at: &str, value: Value| {
        let mut limit = c.limit(person, cap);
        *limit.pointer_mut(at).unwrap() = value;
        limit
    };
    let not_here = |kind: &str, at: &str, value: Value| {
        let mut limit = changed(None, 1, at, value);
        limit["kind"] = json!(kind);
        limit
    };
    let windows = json!([{"label": "past", "from": 0, "until": 100, "cap": 1}, {"label": "now", "from": 0, "until": u64::MAX / 2, "cap": 40}]);
    let limits = vec![
        changed(Some(lead), 50, "/windows", windows),
        changed(Some(rival), 50, "/kind", json!("Pause")),
        changed(Some(rival), 50, "/scope/place", elsewhere.clone()),
        not_here("Pause", "/until", json!(100)),
        not_here("Pause", "/scope/place", elsewhere),
        not_here("Pause", "/scope/line/provider", json!("other")),
        not_here("Ceiling", "/scope/account", json!("other")),
        not_here("Ceiling", "/until", json!(100)),
    ];
    c.sign("many limits", limits);
    let runs = c.order(&c.team, "in the window", 6_000);
    let paused = c.order(&c.rival, "paused", 6_000);
    let over = c.order(&c.team, "over the window", 41_000);
    c.running(&runs);
    c.passes(4);
    for order in [&paused, &over] {
        assert_eq!(c.read(order)["attempts"], json!([]));
    }

    let mut c = Company::open(linked);
    c.ample();
    let ordered = |c: &Company, at: &str, value: Value| {
        let label = format!("{at} {value}");
        let ticket = c.ticket(&c.team, &label, 6_000, |_, order| {
            *order.pointer_mut(at).unwrap() = value
        });
        c.order_of(&c.team, &ticket)
    };
    let (here, second) = (c.status["machine"].clone(), json!(id("a second")));
    ordered(&c, "/wait", json!("No"));
    ordered(&c, "/limits/machines", json!([second]));
    c.passes(6);
    assert_eq!(c.unit.launches().len(), 0);
    for (n, machines) in [json!([]), json!([here, second])].into_iter().enumerate() {
        let order = ordered(&c, "/limits/machines", machines);
        let attempt = c.running(&order);
        c.passes(4);
        assert_eq!(
            (c.unit.launches().len(), c.line()),
            (n + 1, (6, 2 * n as u64))
        );
        c.finish(attempt, 0, 1_100);
        c.reach(&order, "Ended");
    }

    c.unit.loses_the_next_answer();
    let order = c.order(&c.team, "lost answer", 6_000);
    let attempt = c.reach(&order, "Unconfirmed");
    c.unit.show(attempt, Observation::Live);
    assert_eq!(c.running(&order), attempt);
    for previous in [Some(order), None] {
        let pause = previous.is_some();
        let order = previous.unwrap_or_else(|| c.order(&c.team, "after the loss", 6_000));
        let attempt = c.running(&order);
        c.home.close();
        std::fs::remove_file(c.file("state/receipts.bin")).unwrap();
        c.home.open();
        if pause {
            c.wakes("paused");
        } else {
            cancel(&c, &c.team.lead, &order);
        }
        c.reach(&order, "Stopping");
        assert!(c.unit.stops(attempt) > 0);
        c.ended(attempt, Cause::Stopped, None, 1_400);
        c.reach(&order, "Ended");
        assert_eq!(c.metered(attempt).unwrap().stage, Stage::Settled);
        c.wakes("resumed");
    }
    assert_eq!((c.unit.launches().len(), c.line()), (4, (0, 8)));
}
