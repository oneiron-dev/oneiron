//! An attached resident forks itself through the stock program's JSON doors. The harness
//! is the attaching Owner; the lead spawns and reads its inbox with its own key.

use proofs_host::program::{Home, Seat, definition, output, wait_for, with, word};
use proofs_host::seats::key_of;
use serde_json::{Value, json};

fn attached() -> (Home, Seat) {
    let (home, _) = Home::of_a_making(&["--stock"]);
    home.never_ask();
    let powers = [
        "agentdef.get",
        "agentdef.seat_of",
        "dispatch.inbox",
        "dispatch.spawn",
        "memory.read",
    ];
    let fields = with(
        &definition(&powers, json!([])),
        json!({"seat": "seatattach"}),
    );
    let (lead, _) = home.resident("lead", fields);
    home.give(lead.holder(), &powers);
    let args = json!({"agent": lead.id, "harness": "house"});
    let attached = home.owner("seatattach.attach", args);
    assert_eq!(attached["agent"], lead.id);
    (home, lead)
}

fn fork(home: &Home, lead: &Seat, task: &str) -> Value {
    let note = home.note("observation", "Brief", task, &[]);
    let prompt = json!({"table": "memory.entity", "key": key_of(&note["note"])});
    let args = json!({"kind": "solo", "need": "review", "prompt": prompt});
    home.by(lead, "dispatch.spawn", args)["child"].take()
}

fn take(home: &Home, lead: &Seat, run: &Value, cursor: u64) -> Value {
    let args = json!({"agent": lead.id, "cursor": cursor});
    wait_for("the harness carries this fork", || {
        let page = home.owner("seatattach.wakes.take", args.clone());
        (&page["run"] == run).then_some(page)
    })
}

fn result(lead: &Seat, run: &Value) -> Value {
    json!({"agent": lead.id, "run": run, "end": "Ended", "streams": []})
}

#[test]
fn seatattach_verbs_accept_json_at_door_and_drive_dispatch_spawn_wood_clone_end_to_end() {
    let (home, lead) = attached();
    let inbox = || {
        let args = json!({"agent": lead.id});
        let shown = home.by(&lead, "dispatch.inbox", args);
        shown["wakes"].as_array().unwrap().clone()
    };
    let first = fork(&home, &lead, "Check the plan.");
    let page = take(&home, &lead, &first, 0);
    // Make the second try reach the busy attachment before returning the first result.
    let second = fork(&home, &lead, "Check the materials.");
    assert_ne!(first, second);
    let starts = wait_for("both children dispatched", || {
        let wakes = inbox();
        let starts = wakes
            .iter()
            .filter(|w| w["cause"]["kind"] == "dispatch.spawn");
        (starts.count() == 2).then_some(wakes)
    });
    assert!(
        !starts
            .iter()
            .any(|w| w["cause"]["kind"] == "dispatch.child")
    );
    let next = page["cursor"].as_u64().unwrap();
    for child in [&first, &second] {
        let page = if child == &first {
            page.clone()
        } else {
            take(&home, &lead, child, next)
        };
        let wakes = page["wakes"].as_array().unwrap();
        assert_eq!(wakes.len(), 1);
        let row = json!({"table": "dispatch.child", "key": key_of(child)});
        assert!(
            starts
                .iter()
                .any(|w| w["wake"] == wakes[0] && w["cause"]["row"] == row)
        );
        let args = json!({"agent": lead.id, "run": child});
        let alive = home.owner("seatattach.alive", args.clone());
        assert_eq!(alive["result"], false);
        let ack = home.owner("seatattach.wakes.ack", with(&args, json!({"wakes": wakes})));
        assert_eq!(ack["marked"], 1);
        let posted = home.owner("seatattach.result", result(&lead, child));
        assert_eq!(posted["first"], true);
        let cause = json!({"kind": "dispatch.child", "row": row});
        let after = wait_for("the lead receives this child's completion", || {
            let page = inbox();
            page.iter().any(|w| w["cause"] == cause).then_some(page)
        });
        assert_eq!(after.iter().filter(|w| w["cause"] == cause).count(), 1);
        assert!(!after.iter().any(|w| w["wake"] == wakes[0]));
    }
}

#[test]
fn seatattach_refuses_foreign_actor_result_or_detach() {
    let (home, lead) = attached();
    let other = home.person("other");
    home.give(other.holder(), &["seatattach.result", "seatattach.detach"]);
    let owner = home.owner_key("owner");
    let child = fork(&home, &lead, "Check the plan.");
    let page = take(&home, &lead, &child, 0);
    let forged = home.call_as(
        &other,
        &home.place,
        "seatattach.result",
        result(&lead, &child),
    );
    assert_eq!(word(&forged), "seatattach.not_attached");

    // The ordinary detach power is not the Owner's permission to detach somebody else.
    let agent = json!({"agent": lead.id});
    let detach = home.call_as(&other, &home.place, "seatattach.detach", agent.clone());
    assert_eq!(detach["result"]["answer"], "held", "{detach}");
    let asks = home.asks_of_at(&owner, &home.place);
    let ask = asks
        .iter()
        .find(|a| a["verb"] == "seatattach.detach" && a["asker"] == other.id)
        .expect("the Owner must open detach for another person");
    output(home.answer_power_ask_as(&owner, ask, "Deny"));
    let again = home.owner("seatattach.wakes.take", with(&agent, json!({"cursor": 0})));
    assert_eq!(again["wakes"], page["wakes"]);
    let detached = home.owner("seatattach.detach", agent);
    assert_eq!(detached["ended"], child);
}

#[test]
fn wood_clone_reattach_and_result_without_ack_with_stream_succeed() {
    let (mut home, lead) = attached();
    let child = fork(&home, &lead, "Check the joinery.");
    let row = json!({"table": "dispatch.child", "key": key_of(&child)});
    let wait_for_wake = |kind: &str| {
        let cause = json!({"kind": kind, "row": row});
        wait_for(kind, || {
            let inbox = home.by(&lead, "dispatch.inbox", json!({"agent": lead.id}));
            inbox["wakes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|w| w["cause"] == cause)
                .map(|w| w["wake"].clone())
        })
    };
    let spawn = wait_for_wake("dispatch.spawn");
    let again = json!({"agent": lead.id, "harness": "house"});
    let attached = home.owner("seatattach.attach", again.clone());
    assert_eq!(attached["agent"], lead.id);
    let page = take(&home, &lead, &child, 0);
    assert_eq!(page["wakes"], json!([spawn]));
    let args = json!({"agent": lead.id, "run": child});
    assert_eq!(home.owner("seatattach.alive", args)["result"], false);
    let streams = json!([{
        "label": "tool.report", "bytes": b"good fit".to_vec(), "used_a_secret": false
    }]);
    let post = with(&result(&lead, &child), json!({"streams": streams}));
    assert_eq!(home.owner("seatattach.result", post)["first"], true);
    wait_for_wake("dispatch.child");
    assert_eq!(home.owner("seatattach.attach", again)["agent"], lead.id);

    // Find the settled try rather than assuming a particular number of polls.
    home.stop();
    let rows = home.machine.stored_rows();
    let attempt = rows
        .iter()
        .find(|(key, _)| key.table == pack_agent_dispatch::kinds::EXHAUST)
        .expect("dispatch recorded the unacknowledged wake and stream")
        .1
        .field_in_form::<pack_agent_dispatch::forms::ExhaustArgs>("attempt")
        .unwrap();
    assert_eq!(json!(attempt.run), child);
    home.open();
    let exhaust = home.owner("dispatch.exhaust", json!(attempt));
    assert_eq!(exhaust["streams"], streams);
    assert_eq!(exhaust["undone"], page["wakes"]);
}

// SCRATCH-E2E (not committed)
mod scratch_kagebunshin {
    use super::*;
    use host_node::kagebunshin::door::{HostDoor, KagebunshinDoor};
    use host_node::kagebunshin::drivers::raw_api::{DoorShadowSpawner, ShadowAsk, ShadowSpawner};
    use host_node::kagebunshin::drivers::*;
    use host_node::kagebunshin::supervisor::{ForkStatus, Supervisor, SupervisorConfig};
    use host_node::kagebunshin::{Effort, ForkArchetype, HarnessKind, ModelHarnessTuple};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    struct Fake(HarnessKind, Arc<HostDoor>, Arc<Mutex<Vec<String>>>);
    impl HarnessDriver for Fake {
        fn kind(&self) -> HarnessKind { self.0 }
        fn probe(&mut self) -> Result<ProbeReport, DriverError> { unreachable!() }
        fn open_or_resume(&mut self, _: &TurnRequest) -> Result<SessionRef, DriverError> {
            Ok(SessionRef { harness: self.0, instance: "fake".into(), native_ref: None, resumed: false })
        }
        fn submit_turn(&mut self, _: &SessionRef, req: &TurnRequest, _: &mut dyn TurnObserver) -> TurnOutcome {
            let said = format!("{:?} {} {} depth {}", req.archetype, req.tuple.model, req.tuple.effort.wire(), req.depth);
            self.2.lock().unwrap().push(said);
            let report = |text: String| TurnOutcome::Report { text, served_model: "fake".into(), native_ref: None, usage: Value::Null };
            if req.archetype == ForkArchetype::ShadowClone {
                assert!(req.prompt.ends_with("count the rows"), "{}", req.prompt);
                return report("Counted.\n\nTakeaway: 42 rows".into());
            }
            if req.prompt.contains("SPAWN") {
                let mut spawner = DoorShadowSpawner::new(Arc::clone(&self.1));
                spawner.timeout = Duration::from_secs(60);
                let ask = ShadowAsk { parent_run: req.run_id.clone(), ordinal: 0, brief: "count the rows".into(),
                    tuple: ModelHarnessTuple::new("muse-ember-1.1", HarnessKind::RawApiCpa, Effort::Max), depth: 1 };
                return match spawner.spawn_shadow(&ask, &req.cancel) {
                    Ok(s) => report(format!("PARENT GOT takeaway={} deliverable={}", s.takeaway, s.deliverable)),
                    Err(e) => report(format!("PARENT FAILED {e}")),
                };
            }
            let began = Instant::now();
            while !req.cancelled() && began.elapsed() < Duration::from_secs(60) { std::thread::sleep(Duration::from_millis(20)); }
            if req.cancelled() { TurnOutcome::Cancelled } else { report("never stopped".into()) }
        }
        fn stream_events(&mut self) -> Vec<TurnEvent> { vec![] }
        fn park(&mut self, _: &SessionRef) -> Result<ParkReceipt, DriverError> { unreachable!() }
        fn cancel(&mut self, _: &str) -> Result<bool, DriverError> { Ok(false) }
    }

    #[test]
    fn scratch_supervisor_on_a_real_vault() {
        let (home, _) = Home::of_a_making(&["--stock"]);
        home.never_ask();
        let powers = ["agentdef.get", "agentdef.seat_of", "agentdef.resolve", "dispatch.inbox", "dispatch.spawn", "memory.read", "memory.write",
            "dispatch.forks.list", "dispatch.lane.claim", "dispatch.lane.settle", "dispatch.fork.transition",
            "seatattach.attach", "seatattach.wakes.take", "seatattach.alive", "seatattach.wakes.ack", "seatattach.result"];
        let fields = with(&definition(&powers, json!([])), json!({"seat": "seatattach", "models": ["claude-opus-5-5"]}));
        let (lead, _) = home.resident("lead", fields);
        home.give(lead.holder(), &powers);
        let dir = tempfile::tempdir().unwrap();
        let door = Arc::new(HostDoor::new(home.seats.clone(), lead.folder.clone(), home.place.clone()));
        let turns = Arc::new(Mutex::new(vec![]));
        let (d, t) = (Arc::clone(&door), Arc::clone(&turns));
        let factory: Arc<DriverFactory> = Arc::new(move |kind| Some(Box::new(Fake(kind, Arc::clone(&d), Arc::clone(&t))) as Box<dyn HarnessDriver>));
        let mut cfg = SupervisorConfig::new("Lead", "scratch", &dir.path().join("state"));
        cfg.heartbeat = Duration::from_millis(500);
        cfg.inbox_every = Duration::from_millis(300);
        let mut sup = Supervisor::open(cfg, Arc::clone(&door), factory).unwrap();
        let until = |sup: &mut Supervisor<HostDoor>, what: &str, done: &dyn Fn(&Supervisor<HostDoor>) -> bool| {
            let began = Instant::now();
            while !done(sup) {
                if let Err(e) = sup.tick() { eprintln!("tick: {e}"); }
                assert!(began.elapsed() < Duration::from_secs(90), "{what}: {:#?} turns {:?}", sup.said, turns.lock().unwrap());
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let began = Instant::now();
        while let Err(e) = sup.tick() { assert!(began.elapsed() < Duration::from_secs(20), "{:?} {e}", sup.said); }
        let parent = fork(&home, &lead, "SPAWN a clone");
        let parent = parent.as_str().unwrap().to_owned();
        until(&mut sup, "parent posted", &|s| s.record(&parent).is_some_and(|r| r.status == ForkStatus::Posted));
        let report = std::fs::read_to_string(sup.fork_dir(&parent).join("report.md")).unwrap();
        eprintln!("REPORT {report}\nAFTER {:?}", began.elapsed());
        assert!(report.contains("takeaway=42 rows"), "{report}");
        until(&mut sup, "clone posted", &|s| s.state.forks.values().filter(|r| r.status == ForkStatus::Posted).count() == 2);
        let listed = door.output("dispatch.forks.list", &json!({"principal": lead.id, "include_ended": true}), None, None).unwrap();
        eprintln!("LISTED {listed:#}");
        let last = fork(&home, &lead, "wait to be stopped");
        let last = last.as_str().unwrap().to_owned();
        until(&mut sup, "running", &|s| s.record(&last).is_some_and(|r| r.status == ForkStatus::Running && r.acked));
        let stop = Instant::now();
        let cancelled = home.owner("seatattach.cancel", json!({"agent": lead.id, "run": last, "reason": "enough"}));
        assert_eq!(cancelled["stop_rev"], 1);
        until(&mut sup, "stopped", &|s| s.record(&last).is_some_and(|r| r.status == ForkStatus::Posted));
        eprintln!("STOPPED after {:?}; turns {:?}\nSAID {:#?}", stop.elapsed(), turns.lock().unwrap(), sup.said);
        assert_eq!(sup.record(&last).unwrap().word.as_deref(), Some("kagebunshin.stopped"));
        assert!(stop.elapsed() < Duration::from_secs(20));
    }
}
