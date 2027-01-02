//! An attached resident forks itself through the stock program's JSON doors. The harness
//! is the attaching Owner; the lead spawns and reads its inbox with its own key.

use proofs_host::program::{Home, Seat, definition, output, wait_for, with, word};
use proofs_host::seats::key_of;
use serde_json::{Value, json};

/// The vault's own place: the world of its root project, whole, in which every project's place lies.
fn vaults_place(home: &Home) -> Value {
    let root = home.ask("project_frame", json!({}))["result"]["place"].take();
    with(&root, json!({"project": "Whole"}))
}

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

/// The real Supervisor on a real vault, its harness a driver that stands in for the model: a fork spawns a shadow clone
/// through the Door, both report, and a third is stopped by the Owner's cancel.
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

/// Residents as they stand on a vault that was moved in: admitted and bound at the vault's own place, and given their
/// powers at one project alone. Each reads its OWN definition through `agentdef`, and so spawns, and reads nothing else
/// of the vault's.
mod bound_at_the_vault {
    use super::*;
    use core_pack_api::rows::memory::EntityId;

    const NO_SUCH: &str = "agentdef.no_such_definition";

    struct Lead {
        seat: Seat,
        made: Value,
        place: Value,
    }

    impl Lead {
        fn named(&self) -> Value {
            json!({"definition": self.made["definition"]})
        }
    }

    fn fields(name: &str, places: &[&Value], entries: Value) -> Value {
        let powers = ["agentdef.get", "agentdef.seat_of", "dispatch.inbox", "dispatch.spawn", "memory.read", "notes.create"];
        let mut fields = with(&definition(&powers, json!([])), json!({"name": name, "instructions": format!("You are {name}."), "seat": "seatattach"}));
        fields["bound"]["places"] = json!(places);
        let fields = fields.as_object_mut().unwrap();
        fields.remove("models");
        fields.insert("model_entries".into(), entries);
        json!(fields)
    }

    fn entries(names: &[(&str, &str)]) -> Value {
        names.iter().map(|(name, model)| json!({"name": name, "model": model, "when": format!("for {name} work")})).collect()
    }

    fn save(home: &Home, place: &Value, fields: Value) -> Value {
        home.owner_at(place, "agentdef.save", json!({"definition": null, "after": null, "fields": fields}))["made"].take()
    }

    /// The live shape: an invited agent with a key, member at its project and nothing at the vault, bound at the vault
    /// to a definition saved there.
    fn lead(home: &Home, name: &str, project: &str, models: Value) -> Lead {
        let place = home.start_project(project);
        let invite = json!({"kind": "Agent", "label": name, "lasts": 86_400_000, "by_link": false, "asks_account": false});
        let invite = home.owner("people.invite", invite);
        home.owner("people.accept", json!({"invitation": invite["invitation"]}));
        let seat = home.keyed(name, &invite["person"]);
        home.member_at(&seat, &place);
        home.give_at(&place, seat.holder(), &["seatattach.attach"], json!("Ordinary"));
        let vault = vaults_place(home);
        let made = save(home, &vault, fields(name, &[&place], models));
        home.owner_at(&vault, "agentdef.bind", with(&made, json!({"agent": seat.id})));
        Lead { seat, made, place }
    }

    fn vault() -> (Home, Lead, Lead) {
        let (home, _) = Home::of_a_making(&["--stock"]);
        home.never_ask();
        let wonder = lead(&home, "wonder", "Wonder Lab", entries(&[("Deep", "claude-opus-5-6"), ("Quick", "gemini-4-neon")]));
        let neon = lead(&home, "neon", "Neon Speedups", entries(&[("Only", "claude-opus-5-6")]));
        (home, wonder, neon)
    }

    fn of(home: &Home, lead: &Lead, verb: &str, args: Value) -> Value {
        home.call_as(&lead.seat, &lead.place, verb, args)
    }

    /// One wood clone from its spawn to its end, every step under the lead's own key at the lead's own project.
    fn clone_to_its_end(home: &Home, lead: &Lead, more: Value, while_it_runs: impl FnOnce()) {
        let brief = home::note_at(home, lead, "Say hello.");
        let args = with(&json!({"kind": "solo", "need": "review", "prompt": {"table": "memory.entity", "key": key_of(&brief)}}), more);
        let child = output(of(home, lead, "dispatch.spawn", args))["child"].take();
        let agent = json!({"agent": lead.seat.id});
        let page = wait_for("the harness carries this clone", || {
            let page = output(of(home, lead, "seatattach.wakes.take", with(&agent, json!({"cursor": 0}))));
            (page["run"] == child).then_some(page)
        });
        while_it_runs();
        let run = with(&agent, json!({"run": child}));
        assert_eq!(output(of(home, lead, "seatattach.alive", run.clone()))["result"], false);
        let acked = output(of(home, lead, "seatattach.wakes.ack", with(&run, json!({"wakes": page["wakes"]}))));
        assert_eq!(acked["marked"], 1);
        assert_eq!(output(of(home, lead, "seatattach.result", result(&lead.seat, &child)))["first"], true);
        let cause = json!({"kind": "dispatch.child", "row": {"table": "dispatch.child", "key": key_of(&child)}});
        wait_for("the lead hears that its clone ended", || {
            let page = output(of(home, lead, "dispatch.inbox", agent.clone()));
            page["wakes"].as_array().unwrap().iter().any(|wake| wake["cause"] == cause).then_some(())
        });
    }

    mod home {
        use super::*;
        pub fn note_at(home: &Home, lead: &Lead, text: &str) -> Value {
            let note = with(&proofs_host::program::note("observation", "Brief", text, &[]), json!({"source": null}));
            output(of(home, lead, "notes.create", note))["note"].take()
        }
    }

    /// Refused, or answered with nothing of the row.
    fn hidden(answer: &Value, words: &str) {
        assert!(!answer.to_string().contains(words), "{answer}");
        let nothing = answer["result"]["answer"] == "done" && answer["result"]["output"].is_null();
        assert!(nothing || word(answer).contains('.'), "{answer}");
    }

    #[test]
    fn a_lead_with_powers_at_its_project_alone_spawns_itself_and_its_projects_template() {
        let (home, wonder, neon) = vault();
        save(&home, &wonder.place, fields("Opus", &[], entries(&[("Only", "claude-opus-5-6")])));
        for lead in [&wonder, &neon] {
            let seated = output(of(&home, lead, "agentdef.seat_of", json!({"agent": lead.seat.id})));
            assert_eq!(seated, with(&lead.made, json!({"on": true, "retired": false, "seat": "seatattach"})));
            let got = output(of(&home, lead, "agentdef.get", lead.made.clone()));
            assert!(got.to_string().contains("You are "), "{got}");
            output(of(&home, lead, "seatattach.attach", json!({"agent": lead.seat.id, "harness": "house"})));
        }
        // The names of its models come with it: they lie in rows of their own beside the version.
        let got = output(of(&home, &wonder, "agentdef.get", wonder.made.clone()));
        assert_eq!(got["fields"]["model_entries"], entries(&[("Deep", "claude-opus-5-6"), ("Quick", "gemini-4-neon")]), "{got}");

        let vault = vaults_place(&home);
        let secret = proofs_host::program::note("observation", "Ledger", "The owner's ledger words.", &[]);
        let secret = home.owner_at(&vault, "notes.create", secret)["note"].take();
        clone_to_its_end(&home, &wonder, json!({}), || {
            // The clone acts under the lead's key at the lead's project: it reads no more than the lead does.
            hidden(&of(&home, &wonder, "memory.read_document", secret.clone()), "ledger words");
            for place in [&vault, &neon.place] {
                let rows = home.call_as(&wonder.seat, place, "memory.read_by_place", json!({"table": "memory.entity", "limit": 50}));
                assert_eq!(word(&rows), "grant.missing_power");
                let document = home.call_as(&wonder.seat, place, "memory.read_document", secret.clone());
                assert_eq!(word(&document), "grant.missing_power");
            }
        });
        clone_to_its_end(&home, &wonder, json!({"template": "Opus"}), || ());
        clone_to_its_end(&home, &neon, json!({}), || ());
    }

    #[test]
    fn a_lead_reads_no_other_definition_and_no_other_row_of_the_vaults() {
        let (home, wonder, neon) = vault();
        let vault = vaults_place(&home);
        let template = save(&home, &vault, fields("Vault template", &[], entries(&[("Only", "claude-opus-5-6")])));
        let opus = save(&home, &wonder.place, fields("Opus", &[], entries(&[("Only", "claude-opus-5-6")])));

        // Another resident's definition, and one nobody is bound to.
        let other = of(&home, &wonder, "agentdef.seat_of", json!({"agent": neon.seat.id}));
        assert_eq!(word(&other), NO_SUCH);
        for made in [&neon.made, &template] {
            for named in [made.clone(), json!({"definition": made["definition"]})] {
                assert_eq!(word(&of(&home, &wonder, "agentdef.get", named)), NO_SUCH);
            }
        }
        let listed = output(of(&home, &wonder, "agentdef.list", json!({}))).to_string();
        assert!(listed.contains(opus["definition"].as_str().unwrap()), "{listed}");
        for made in [&neon.made, &template] {
            assert!(!listed.contains(made["definition"].as_str().unwrap()), "{listed}");
        }

        // The Owner's notes: at the vault, at the other project, and in a facet of its own.
        let facet = with(&vault, json!({"facet": {"One": proofs_host::program::world()["world"]}}));
        for place in [&vault, &neon.place, &facet] {
            let note = proofs_host::program::note("observation", "Kept", "Words kept from the leads.", &[]);
            let note = home.owner_at(place, "notes.create", note)["note"].take();
            assert!(home.owner_at(place, "memory.read_document", note.clone()).to_string().contains("Words kept"));
            hidden(&of(&home, &wonder, "memory.read_document", note.clone()), "Words kept");
            assert_eq!(word(&home.call_as(&wonder.seat, place, "memory.read_document", note)), "grant.missing_power");
            let rows = json!({"table": "memory.entity", "limit": 50});
            assert_eq!(word(&home.call_as(&wonder.seat, place, "memory.read_by_place", rows)), "grant.missing_power");
        }
        // Its own document too, where it is asked of Memory and not of `agentdef`.
        let definition = wonder.made["definition"].as_str().unwrap();
        let document = json!(EntityId::of(&[b"agentdef.document", definition.as_bytes()]));
        assert!(home.owner_at(&vault, "memory.read_document", document.clone()).is_string(), "the Owner reads it");
        let asked = of(&home, &wonder, "memory.read_document", document.clone());
        assert!(asked["result"]["output"].is_null(), "{asked}");
        let row = json!({"table": "memory.entity", "key": key_of(&document)});
        assert_eq!(home.owner_at(&vault, "memory.read_row", row.clone())["row"]["body"]["kind"], "agentdef.document");
        hidden(&of(&home, &wonder, "memory.read_row", row), "agentdef.document");
        assert_eq!(word(&home.call_as(&wonder.seat, &vault, "memory.read_document", document)), "grant.missing_power");

        // A later save it is not bound to: neither that version, nor its words under the label of the one it is bound to.
        let later = with(&fields("wonder", &[&wonder.place], entries(&[("Only", "claude-opus-5-6")])), json!({"instructions": "You are changed."}));
        let later = json!({"definition": wonder.made["definition"], "after": 1, "fields": later});
        let later = home.owner_at(&vault, "agentdef.save", later)["made"].take();
        assert_eq!(later["version"], 2);
        assert_eq!(word(&of(&home, &wonder, "agentdef.get", later)), NO_SUCH);
        for named in [wonder.made.clone(), wonder.named()] {
            let got = output(of(&home, &wonder, "agentdef.get", named));
            assert_eq!(got["fields"]["instructions"], "You are wonder.", "{got}");
        }
        let seated = output(of(&home, &wonder, "agentdef.seat_of", json!({"agent": wonder.seat.id})));
        assert_eq!((&seated["definition"], &seated["version"]), (&wonder.made["definition"], &wonder.made["version"]), "{seated}");
    }
}

/// A scheduled occurrence of the Dreamer in a real vault, from the vault's own clock to the Dreamer's note. The pack's
/// job fires and calls `dispatch.wake`; the real Supervisor, attached as the Dreamer under the Dreamer's own key, takes
/// that wake from the seat and runs the native recipe through the Door. The test calls no step of the recipe for it: as
/// the Owner it sets the vault up and switches the wakes on, and then it reads what was done.
///
/// The vault is served in this process by the home's own host, with every pack the program links and ONE stand-in:
/// the model on this machine ([`text_server`], a filler with no host, as the pack of the local weights is one). The
/// program as it is built gives nobody but a native builder's turn a quote for a send to a named server
/// (`wire_chat.servers`), so a server on loopback that the Owner says stays here is no route of the Dreamer's yet.
mod scheduled_dreamer {
    use super::*;
    use core_gate::kinds::TABLE_RECEIPT;
    use core_gate::types::Receipt;
    use host_node::kagebunshin::door::{DoorResult, HostDoor, KagebunshinDoor};
    use host_node::kagebunshin::dreamer_recipe;
    use host_node::kagebunshin::drivers::{DriverFactory, TurnOutcome};
    use host_node::kagebunshin::supervisor::{ForkStatus, Supervisor, SupervisorConfig};
    use host_node::outside::SystemClock;
    use host_node::program::Linked;
    use pack_model_routing::forms::Part;
    use proofs_host::models::text_server::{self, TextServer};
    use proofs_host::program::tagged;
    use proofs_host::seats::Served;
    use proofs_host::{Answer, Build, Route, Service};
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, LazyLock, Mutex};
    use std::time::{Duration, Instant};

    const OWNERS_WORDS: &str = "Mira rows on Sundays.";
    const PUBLIC_WORDS: &str = "The ferry leaves at nine.";
    /// A chat server beyond this machine, as the vault names it.
    const FAR: &str = "far.invalid";
    const FAR_MODEL: &str = "family/muse-ember-1.1";
    /// The powers of a seat and of its lane. The Dreamer's own Grant holds none of them: the Owner gives them where the
    /// Dreamer is to carry its wakes by itself.
    const SEAT: [&str; 8] = [
        "seatattach.attach",
        "seatattach.wakes.take",
        "seatattach.alive",
        "seatattach.wakes.ack",
        "seatattach.result",
        "dispatch.lane.claim",
        "dispatch.lane.renew",
        "dispatch.lane.settle",
    ];

    /// The model on this machine.
    static HERE: LazyLock<TextServer> = LazyLock::new(TextServer::default);

    fn linked() -> Linked {
        let mut linked = host_home::linked::linked();
        linked.compiled.push(text_server::declaration());
        linked.bodies.push(Arc::new(HERE.clone()));
        linked
    }

    /// Extraction's model: one candidate about Mira from every source that names her, quoting it whole.
    fn candidates(request: &Value) -> String {
        let named = |source: &&Value| source["text"].as_str().is_some_and(|text| text.contains("Mira"));
        let sources: Vec<&Value> = request["sources"].as_array().into_iter().flatten().filter(named).collect();
        let refs: Vec<&Value> = sources.iter().map(|source| &source["ref"]).collect();
        let person = json!({"id": "new:P1", "name": "Mira", "evidence_turn_refs": refs});
        let persons = if sources.is_empty() { json!([]) } else { json!([person]) };
        let candidate = |source: &&Value| {
            json!({"subject": "new:P1", "predicate": "noted", "value": "said", "confidence": 0.5,
                "evidence_refs": [{"source": source["ref"], "quote": source["text"]}]})
        };
        let candidates: Vec<Value> = sources.iter().map(candidate).collect();
        json!({"candidates": candidates, "persons": persons}).to_string()
    }

    /// What a model says to what it is asked: extraction's object where sources are asked about, the conversation
    /// pass's where imported turns are, else one line.
    fn said_to(asked: &str) -> String {
        match serde_json::from_str::<Value>(asked) {
            Ok(request) if request["sources"].is_array() => candidates(&request),
            Ok(request) if request["turns"].is_array() => json!({"note": "One thing was said.", "findings": []}).to_string(),
            _ => "One thing was said, and it is kept.".to_owned(),
        }
    }

    /// Answers the model on this machine until told to stop, and keeps the words of every request it was handed.
    fn answers_here(stop: Arc<AtomicBool>, kept: Arc<Mutex<Vec<String>>>) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let Some(request) = HERE.heard() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let words = |part: &Part| match part {
                    Part::Text { text, .. } => Some(text.clone()),
                    _ => None,
                };
                let messages: Vec<String> =
                    request.messages.iter().map(|message| message.parts.iter().filter_map(words).collect()).collect();
                HERE.says(&said_to(messages.last().map_or("", String::as_str)));
                kept.lock().unwrap().push(messages.join("\n"));
            }
        })
    }

    /// A chat server the vault reaches over HTTP, which keeps every request. Nobody says of it that it stays on this
    /// machine: for the fence it is a third party, as a cloud is.
    fn far_model() -> Service {
        let route = Route::new("POST", "/v1/chat/completions", |seen| {
            let asked: Value = serde_json::from_slice(&seen.body).unwrap_or_default();
            let messages = asked["messages"].as_array().cloned().unwrap_or_default();
            let user = messages.iter().rev().find(|message| message["role"] == "user");
            let asked = match user.map(|message| &message["content"]) {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Array(parts)) => parts.iter().filter_map(|part| part["text"].as_str()).collect(),
                _ => String::new(),
            };
            let answer = json!({
                "id": "1", "object": "chat.completion", "model": "scripted",
                "choices": [{"index": 0, "finish_reason": "stop",
                    "message": {"role": "assistant", "content": said_to(&asked)}}],
                "usage": {"prompt_tokens": 10, "completion_tokens": 3},
            });
            Answer::new(200, answer.to_string())
        });
        Service::start(vec![route])
    }

    /// The requests the far server was sent that hold these words.
    fn sent_far(far: &Service, words: &str) -> usize {
        let holds = |seen: &proofs_host::Seen| String::from_utf8_lossy(&seen.body).contains(words);
        far.seen().iter().filter(|seen| holds(seen)).count()
    }

    /// Which offers the Dreamer's role is bound to, in their order; extraction's stays the model here.
    fn bind(home: &Home, dreamers: &[&str]) {
        let position = pack_dreamer::model_switch::FIRST;
        let roles = json!({(position.as_str()): dreamers, "extraction": ["here-own"]});
        home.set("model.roles", tagged(&roles));
    }

    /// The catalogue at a world: the Dreamer's own model on this machine, another on the far server, one free
    /// offer each. The Dreamer's role is bound to the far server FIRST; extraction to the model here alone.
    fn catalogue(home: &Home, place: &Value) {
        home.set("wire_chat.own_server", json!({"Text": FAR}));
        let first = pack_dreamer::model::row(&pack_dreamer::model_switch::FIRST).expect("the first position has its row");
        let own = format!("family/{}", first.model);
        let here = json!({"filler": text_server::PACK, "locality": "OnDevice", "host": null, "base_path": "",
            "codecs": {"Generate": "local"}});
        let far = json!({"filler": "wire_chat", "locality": "ThirdParty", "host": FAR, "base_path": "/v1",
            "codecs": {"Generate": "openai.chat"}});
        let served = [
            ("here", here, own.as_str(), "here-own", text_server::MODEL),
            ("far", far, FAR_MODEL, "far-ember", "far-ember"),
        ];
        for (provider, reached, id, offer, wire_model) in served {
            let row = json!({
                "name": provider, "login": null, "requests_a_minute": 0,
                "cache": {"warm_secs": 0, "long_warm_secs": 0, "blocks": 0}, "prepaid": false,
                "sends_output_cap": true, "max_output_tokens": 0,
            });
            home.owner_at(place, "model.provider.put", with(&row, reached));
            let row = json!({
                "id": id, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
                "context_tokens": 100_000, "max_output_tokens": 12_288, "descriptions": [id, "", "", ""],
                "scores": [], "retires_at": null, "abilities": [],
                "prices": {"input": 0, "output": 0, "cache_read": 0, "cache_write": 0, "image": 0,
                    "audio_in_second": 0, "audio_out_second": 0},
            });
            home.owner_at(place, "model.model.put", row);
            let row = json!({"name": offer, "model": id, "provider": provider, "wire_model": wire_model, "kinds": ["Generate"], "paid": "Free"});
            home.owner_at(place, "model.offer.put", row);
        }
        bind(home, &["far-ember", "here-own"]);
        home.owner_at(place, "model.here.report", Value::Null);
    }

    #[test]
    fn the_vaults_clock_wakes_the_dreamer_and_its_seat_runs_the_recipe_to_a_note_behind_the_fence() {
        // The runner reads the pack's rows and switches by their names: they are the pack's own.
        assert_eq!(dreamer_recipe::RECIPE_KIND, pack_dreamer::kinds::RECIPE.as_str());
        assert_eq!(dreamer_recipe::RECIPE_PATH, pack_dreamer::RECIPE_PATH);
        assert_eq!(dreamer_recipe::CONTINUOUS_FILE, pack_dreamer::files::CONTINUOUS);
        assert_eq!(dreamer_recipe::SUGGEST_FILE, pack_dreamer::files::SUGGEST);
        assert_eq!(dreamer_recipe::WAKES_ON, pack_dreamer::keys::WAKES_ON.as_str());
        assert_eq!(dreamer_recipe::SUGGEST_ON, pack_dreamer::keys::SUGGEST_ON.as_str());
        for (recipe, job) in [(dreamer_recipe::Recipe::Continuous, pack_dreamer::jobs::CONTINUOUS), (dreamer_recipe::Recipe::Suggest, pack_dreamer::jobs::SUGGEST)] {
            assert_eq!(recipe.job(), job.as_str());
        }

        // The home, served here by its own host on this machine's clock, and the two models.
        let _one = ONE_BED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let far = far_model();
        let network = Build::default().reaching(FAR, &far).network;
        let mut home = Served::changed(linked, &host_home::linked::STOCK_PACKS.join(" "), move |opening| {
            opening.clock = Arc::new(SystemClock);
            opening.network = network.clone();
        });
        home.never_ask();
        for pack in ["resolve", "dreamer", text_server::PACK.as_str()] {
            home.install(pack);
        }
        HERE.begins();
        let (stop, here) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let answering = answers_here(Arc::clone(&stop), Arc::clone(&here));
        let sent_here = |words: &str| here.lock().unwrap().iter().filter(|sent| sent.contains(words)).count();
        catalogue(&home, &home.place);

        // The person the note is about, who goes by another name, and the Owner's own note of her: private words.
        let contact = json!({"kind": "memory.contact", "origin": b"contact/miriam".to_vec(), "label": "Miriam Vale",
            "fields": {"alias.0": "Mira"}, "level": 1, "written_from": []});
        home.owner("memory.put_entity", contact);
        let note = home.note("observation", "Rowing", OWNERS_WORDS, &[]);
        let note = json!({"table": "memory.entity", "key": key_of(&note["note"])});
        let owed = || {
            let page = home.owner("extract.owed.page", json!({"state": "Owed", "after": null, "limit": 100}));
            page["spans"].as_array().unwrap().iter().any(|span| span["source"]["key"] == note)
        };
        // The Owner's look at the list, before any wake: the vault has heard the note, and a reading of it is owed.
        wait_for("the note is owed a reading", || owed().then_some(()));

        // The Dreamer: admitted at the vault, a key of its own on this machine, and the powers of a seat.
        let admitted = home.owner_at(&Value::Null, "dreamer.admit", Value::Null);
        let dreamer = home.keyed("dreamer-seat", &admitted["agent"]);
        let grant = json!({"holder": dreamer.holder(), "role": null, "powers": SEAT, "reach": "Vault",
            "kind": "Ordinary", "line_maxima": {}, "widens": null});
        home.owner("grant.give", grant);

        // Its seat: the real Supervisor at the vault's place, where a job's wake stands. No harness is ever asked for.
        let dir = tempfile::tempdir().unwrap();
        let door = Arc::new(HostDoor::new(home.seats.clone(), dreamer.folder.clone(), Value::Null));
        let harnesses = Arc::new(AtomicUsize::new(0));
        let asked = Arc::clone(&harnesses);
        let factory: Arc<DriverFactory> = Arc::new(move |_| {
            asked.fetch_add(1, Ordering::SeqCst);
            None
        });
        let mut cfg = SupervisorConfig::new("Dreamer", "scheduled", &dir.path().join("state"));
        cfg.heartbeat = Duration::from_millis(500);
        cfg.inbox_every = Duration::from_millis(300);
        cfg.recipe_places = vec![home.place.clone()];
        let mut sup = Supervisor::open(cfg, Arc::clone(&door), factory).unwrap();
        let began = Instant::now();
        while let Err(e) = sup.tick() {
            assert!(began.elapsed() < Duration::from_secs(20), "{:?} {e}", sup.said);
        }

        // The Owner's switch, and nothing more of the test's: the two jobs fire, and the seat carries each in its turn.
        home.set("dreamer.wakes.on", json!({"Bool": true}));
        let reports = |sup: &Supervisor<HostDoor>| -> Vec<(String, String)> {
            let posted = sup.state.forks.values().filter(|r| r.firing.is_some() && r.status == ForkStatus::Posted);
            let read = |run: &String| std::fs::read_to_string(sup.fork_dir(run).join("report.md")).unwrap_or_default();
            posted.map(|r| (r.run.clone(), read(&r.run))).collect()
        };
        let began = Instant::now();
        while reports(&sup).len() < 2 {
            if let Err(e) = sup.tick() {
                eprintln!("tick: {e}");
            }
            assert!(began.elapsed() < Duration::from_secs(120), "two occurrences posted: {:#?}\n{:#?}", sup.said, sup.state.forks);
            std::thread::sleep(Duration::from_millis(100));
        }
        let reports = reports(&sup);
        let of = |job: &str| {
            let starts = format!("Takeaway: {job}:");
            let mut of_the_job = reports.iter().filter(|(_, report)| report.starts_with(&starts));
            let (_, report) = of_the_job.next().unwrap_or_else(|| panic!("{job}: {reports:#?}\n{:#?}", sup.said)).clone();
            assert!(of_the_job.next().is_none(), "{job} fired once: {reports:#?}");
            report
        };
        let (continuous, suggest) = (of("dreamer.continuous"), of("dreamer.suggest"));
        assert!(sup.state.forks.values().all(|r| r.word.is_none()), "{:#?}", sup.state.forks);
        assert_eq!(harnesses.load(Ordering::SeqCst), 0, "a recipe is run by the vault's verbs, not by a harness");
        assert!(!sup.said.iter().any(|line| line.contains("not_a_spawn")), "{:#?}", sup.said);

        // The continuous recipe: the Owner's note was read, what it says of her settled as a new claim, its span was
        // marked done, and the pass wrote the Dreamer's note.
        let first = continuous.lines().next().unwrap();
        assert!(first.contains("1 span(s) owed at 1 place(s), ") && first.contains(" marked done, 0 left owed; outcomes: NewClaim 1; note "), "{continuous}");
        // The vault marks a settled span by itself too: whichever came first, it is marked once.
        assert!(first.contains(" 1 marked done") || continuous.contains("1 span(s) were left as they stood"), "{continuous}");
        assert!(!continuous.contains(OWNERS_WORDS) && !continuous.contains("Mira"), "a report holds no word of a row: {continuous}");
        assert!(suggest.contains("no suggestion was written") || suggest.contains("switched off"), "{suggest}");
        assert!(!owed(), "settled, the note's span is owed no more");
        let written = first.rsplit("note ").next().unwrap().trim_end_matches('.');
        let written = json!({"table": "memory.entity", "key": key_of(&json!(written))});
        let shown = home.owner("memory.read_row", written);
        assert_eq!(shown["row"]["body"]["kind"], pack_dreamer::kinds::NOTE.as_str(), "{shown}");

        // The fence, inside that occurrence: the Dreamer's role is bound to the far server first, and the private words
        // went to the model on this machine (extraction's reading, then the pass), and the far server was sent nothing.
        assert_eq!((sent_here(OWNERS_WORDS), far.seen().len()), (2, 0));

        // The fence again, as the Dreamer's own calls at the Door. Public words take the binding as the Owner made it:
        // they reach the far server, and nothing private rides with them.
        let public = json!({"kind": "memory.record", "text": PUBLIC_WORDS, "fields": {}, "source": "UserStated",
            "level": 0, "written_from": [], "origin": b"said/public".to_vec()});
        let public = home.owner("memory.put_record", public);
        // A send takes its time: the pass is held until it ends, and is asked again under its one name.
        let pass = json!({"verb": "dreamer.pass", "place": home.place, "args": {"rows": [public]}, "call": "the public pass"});
        let passed = wait_for("the public pass ends", || {
            let answer = home.tell_as(&dreamer, pass.clone());
            (answer["result"]["answer"] != "held").then_some(answer)
        });
        assert!(output(passed.clone())["note"].is_string(), "{passed}");
        assert_eq!((sent_far(&far, PUBLIC_WORDS), far.seen().len(), sent_far(&far, "Mira")), (1, 1, 0));
        // Bound to the far server alone, the private note is read by no model at all: a server nobody says stays on
        // this machine is a third party, and the pass is refused before a request is made.
        bind(&home, &["far-ember"]);
        let before = (here.lock().unwrap().len(), far.seen().len());
        let refused = home.call_as(&dreamer, &home.place, "dreamer.pass", json!({"rows": [note]}));
        assert_eq!(word(&refused), "dreamer.route_not_proved", "{refused}");
        assert_eq!((here.lock().unwrap().len(), far.seen().len()), before, "refused before any request");

        // The receipts of the whole: every step is the Dreamer's own act at the Door, and no act of anybody is a
        // `recall.ask`.
        stop.store(true, Ordering::SeqCst);
        answering.join().unwrap();
        home.close();
        let rows = home.machine.stored_rows();
        let receipts = rows.iter().filter(|(key, _)| key.table == TABLE_RECEIPT);
        let receipts: Vec<Receipt> = receipts.map(|(_, row)| row.read_in_form().expect("a receipt reads")).collect();
        let mut by_the_dreamer: BTreeMap<String, usize> = BTreeMap::new();
        for receipt in receipts.iter().filter(|receipt| json!(receipt.actor.id) == dreamer.id) {
            *by_the_dreamer.entry(receipt.verb.as_str().to_owned()).or_default() += 1;
        }
        // A refused call is receipted too, so this holds for a call outside a Grant as well: nobody asked recall anything.
        assert!(!receipts.iter().any(|receipt| receipt.verb.as_str() == "recall.ask"));
        let count = |verb: &str| by_the_dreamer.get(verb).copied().unwrap_or(0);
        // One reading of the one note, one settling, one span marked; each of the two wakes acknowledged and reported.
        for (verb, times) in [("extract.candidates", 1), ("consolidate.settle", 1), ("extract.owed.done", 1), ("seatattach.wakes.ack", 2), ("seatattach.result", 2)] {
            assert_eq!(count(verb), times, "{verb}: {by_the_dreamer:#?}");
        }
        assert!(count("dreamer.pass") > 0, "{by_the_dreamer:#?}");
    }

    /// One bed at a time: the model on this machine is one for the whole program.
    static ONE_BED: Mutex<()> = Mutex::new(());

    /// The Door as the Dreamer's seat calls it, and what was asked through it. The lane of an occurrence is the
    /// seat's, and has its own tests: here it is always held.
    struct Heard {
        door: HostDoor,
        fence: Value,
        asked: Mutex<Vec<(String, Value, Value)>>,
    }

    impl KagebunshinDoor for Heard {
        fn call(&self, verb: &str, args: &Value, place: Option<&Value>, name: Option<&str>) -> DoorResult<Value> {
            match verb {
                "dispatch.lane.claim" => return Ok(json!({"output": {"Claimed": self.fence}})),
                "dispatch.lane.settle" => return Ok(json!({"output": {}})),
                _ => {}
            }
            let asked = (verb.to_owned(), place.cloned().unwrap_or_default(), args.clone());
            self.asked.lock().unwrap().push(asked);
            self.door.call(verb, args, place, name)
        }
    }

    /// A served home with the Dreamer admitted at its vault, the model on this machine, and Mira known to it.
    struct Dreaming {
        home: Served,
        /// The world the projects lie in, whole.
        world: Value,
        door: Heard,
        recipe: Value,
        lane: Value,
        runs: std::cell::Cell<u32>,
        here: Arc<Mutex<Vec<String>>>,
        stop: Arc<AtomicBool>,
        answering: Option<std::thread::JoinHandle<()>>,
        _one: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for Dreaming {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            let _ = self.answering.take().map(std::thread::JoinHandle::join);
        }
    }

    impl Dreaming {
        fn new() -> Dreaming {
            let one = ONE_BED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let home = Served::changed(linked, &host_home::linked::STOCK_PACKS.join(" "), |opening| {
                opening.clock = Arc::new(SystemClock);
            });
            home.never_ask();
            for pack in ["resolve", "dreamer", text_server::PACK.as_str()] {
                home.install(pack);
            }
            HERE.begins();
            let (stop, here) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
            let answering = Some(answers_here(Arc::clone(&stop), Arc::clone(&here)));
            let world = vaults_place(&home);
            catalogue(&home, &world);
            bind(&home, &["here-own"]);
            let contact = json!({"kind": "memory.contact", "origin": b"contact/miriam".to_vec(), "label": "Miriam Vale",
                "fields": {"alias.0": "Mira"}, "level": 1, "written_from": []});
            home.owner_at(&world, "memory.put_entity", contact);
            let admitted = home.owner_at(&Value::Null, "dreamer.admit", Value::Null);
            let dreamer = home.keyed("dreamer-seat", &admitted["agent"]);
            home.set("dreamer.wakes.on", json!({"Bool": true}));
            let recipe = json!(pack_dreamer::recipe_row(dreamer_recipe::CONTINUOUS_FILE));
            let id = &dreamer.id;
            let lane = json!({"vault": id, "principal": id, "lane": {"Fork": id}});
            let fence = json!({"home_term": 0, "lane": lane, "generation": 1, "run_id": id, "fork_incarnation": 1, "stop_rev": 0,
                "queue_rev": 0, "expires_at": 1});
            let door = HostDoor::new(home.seats.clone(), dreamer.folder.clone(), Value::Null);
            let door = Heard { door, fence, asked: Mutex::default() };
            Dreaming { home, world, door, recipe, lane, runs: std::cell::Cell::new(0), here, stop, answering, _one: one }
        }

        fn note_at(&self, place: &Value, words: &str) -> Value {
            let note = proofs_host::program::note("observation", "Rowing", words, &[]);
            let note = self.home.owner_at(place, "notes.create", note);
            json!({"table": "memory.entity", "key": key_of(&note["note"])})
        }

        fn refuse(&self, entries: &[&str]) {
            let list: Vec<Value> = entries.iter().map(|text| json!({"Text": text})).collect();
            self.home.set(dreamer_recipe::REFUSED_PLACES, json!({"List": list}));
        }

        /// The spans still owed a reading at that world and in it, as the Owner sees them.
        fn owed(&self) -> Vec<Value> {
            let page = self.home.owner_at(&self.world, "extract.owed.page", json!({"state": "Owed", "after": null, "limit": 100}));
            page["spans"].as_array().unwrap().iter().map(|span| span["source"]["key"].clone()).collect()
        }

        fn wait_until_owed(&self, rows: &[&Value]) {
            wait_for("every row is owed a reading", || {
                let owed = self.owed();
                rows.iter().all(|row| owed.contains(row)).then_some(())
            });
        }

        /// One occurrence of the continuous recipe at `places`: its outcome, and what was asked at the Door, each with
        /// its place.
        fn occurrence(&self, places: &[&Value]) -> (TurnOutcome, Vec<(String, Value, Value)>) {
            self.runs.set(self.runs.get() + 1);
            let lane = json!({"lane": self.lane, "run_id": self.lane["principal"], "home_term": 0, "fork_incarnation": self.runs.get(),
                "ttl_ms": 600_000, "spec": null});
            let occurrence = dreamer_recipe::Occurrence {
                run: format!("{:064}", self.runs.get()),
                recipe: self.recipe.clone(),
                place: Value::Null,
                work_places: places.iter().map(|place| (*place).clone()).collect(),
                lane: serde_json::from_value(lane).unwrap(),
                step_wait: Duration::from_secs(60),
            };
            self.door.asked.lock().unwrap().clear();
            let outcome = dreamer_recipe::run(&self.door, &occurrence, &Arc::new(AtomicBool::new(false)));
            (outcome, self.door.asked.lock().unwrap().clone())
        }

        fn sent_here(&self, words: &str) -> usize {
            self.here.lock().unwrap().iter().filter(|sent| sent.contains(words)).count()
        }

        fn is_a_note(&self, note: &str) {
            let row = json!({"table": "memory.entity", "key": key_of(&json!(note))});
            let shown = self.home.owner_at(&self.world, "memory.read_row", row);
            assert_eq!(shown["row"]["body"]["kind"], pack_dreamer::kinds::NOTE.as_str(), "{shown}");
        }
    }

    fn report(outcome: TurnOutcome) -> String {
        match outcome {
            TurnOutcome::Report { text, .. } => text,
            other => panic!("no report: {other:?}"),
        }
    }

    /// The ids of the notes the report's first line names.
    fn notes_of(report: &str) -> Vec<String> {
        let first = report.lines().next().unwrap();
        let (_, named) = first.rsplit_once("; note ").unwrap_or_else(|| panic!("no note: {report}"));
        named.trim_end_matches('.').split(", ").map(str::to_owned).collect()
    }

    /// The verbs asked at one place, in their order, without the reads of single rows.
    fn at<'a>(asked: &'a [(String, Value, Value)], place: &Value) -> Vec<&'a str> {
        let here = asked.iter().filter(|(verb, at, _)| at == place && verb != "memory.read_row");
        here.map(|(verb, ..)| verb.as_str()).collect()
    }

    #[test]
    fn a_place_the_owner_keeps_the_dreamer_out_of_is_neither_listed_nor_read_nor_settled() {
        assert_eq!(dreamer_recipe::REFUSED_PLACES, pack_dreamer::keys::REFUSED_PLACES.as_str());
        let bed = Dreaming::new();
        let home = &bed.home;
        let kept: Vec<Value> = ["one", "two", "three", "four"].iter().map(|name| home.start_project(&format!("Kept {name}"))).collect();
        let open = home.start_project("Open");
        let world = bed.world.clone();
        let kept_notes: Vec<Value> = kept.iter().map(|place| bed.note_at(place, "Mira hides a kept secret on Saturdays.")).collect();
        let open_note = bed.note_at(&open, "Mira rows on Sundays.");
        let world_note = bed.note_at(&world, "Mira bakes on Mondays.");
        bed.wait_until_owed(&kept_notes.iter().chain([&open_note, &world_note]).collect::<Vec<_>>());

        // Each of the four is named in another spelling: the whole id, its short text, a beginning, capitals.
        let hex: Vec<&str> = kept.iter().map(|place| place["project"]["One"].as_str().unwrap()).collect();
        bed.refuse(&[hex[0], &hex[1][2..], &hex[2][2..12], &hex[3].to_uppercase()]);
        let places: Vec<&Value> = kept.iter().chain([&open, &world]).collect();
        let (outcome, asked) = bed.occurrence(&places);
        let said = report(outcome);
        for place in &kept {
            assert_eq!(at(&asked, place), ["setting.read"], "{said}");
        }
        let whole = ["setting.read", "extract.owed.page", "extract.candidates", "consolidate.settle", "extract.owed.done", "dreamer.pass"];
        for place in [&open, &world] {
            let mut verbs = at(&asked, place);
            verbs.dedup();
            assert_eq!(verbs, whole, "{said}");
        }
        assert!(said.contains("at 2 place(s) (4 more kept out by dreamer.refused_places), ") && said.contains(" marked done, 0 left owed"), "{said}");
        let notes = notes_of(&said);
        assert_eq!(notes.len(), 2, "{said}");
        notes.iter().for_each(|note| bed.is_a_note(note));
        // The world holds the four projects: their spans were taken out before the reading, went to no model, and
        // are owed still.
        assert!(said.contains("4 span(s) stand where the Dreamer is kept out"), "{said}");
        let read = asked.iter().filter(|(verb, ..)| verb == "extract.candidates");
        let read: Vec<&Value> = read.flat_map(|(.., args)| args["sources"].as_array().unwrap()).map(|source| &source["key"]).collect();
        assert_eq!(read, [&open_note, &world_note]);
        assert_eq!((bed.sent_here("kept secret"), bed.sent_here("rows on Sundays") > 0), (0, true));
        let owed = bed.owed();
        assert!(kept_notes.iter().all(|note| owed.contains(note)) && !owed.contains(&open_note), "{owed:?}");
        assert!(!said.contains("Mira") && !said.contains("secret"), "{said}");

        // A list that does not read as one of ids keeps the runner out of every place, and the occurrence says so.
        for wrong in ["0132e28", "the owner's home"] {
            bed.refuse(&[hex[0], wrong]);
            let (outcome, asked) = bed.occurrence(&[&open, &world]);
            assert_eq!(outcome.word(), Some(dreamer_recipe::WORD_STEP_REFUSED));
            let TurnOutcome::Failed { why, .. } = outcome else { panic!("a failure: {outcome:?}") };
            assert!(why.contains(dreamer_recipe::WORD_PLACE_REFUSED), "{why}");
            for place in [&open, &world] {
                assert_eq!(at(&asked, place), ["setting.read"], "{why}");
            }
        }

        // The world itself: every place in it is kept out, and the occurrence ends well with nothing done.
        bed.refuse(&[world["world"].as_str().unwrap()]);
        let (outcome, asked) = bed.occurrence(&[&open, &world]);
        let said = report(outcome);
        assert!(said.contains("at 0 place(s) (2 more kept out by dreamer.refused_places)") && said.contains("no note"), "{said}");
        for place in [&open, &world] {
            assert_eq!(at(&asked, place), ["setting.read"], "{said}");
        }
    }

    /// The words of an imported session reach the Dreamer's conversation pass: the turn is read, settled and marked,
    /// and is handed to `dreamer.pass`, which reads it and writes the note. A live turn of a room is settled and marked
    /// beside it and is never handed on.
    #[test]
    fn an_imported_turn_goes_from_the_owed_list_to_the_dreamers_note_and_a_live_one_stays_out_of_the_pass() {
        let bed = Dreaming::new();
        let home = &bed.home;
        let project = home.start_project("Imported");
        let ingest = |place: &Value, native: &str, words: &str| {
            let message = json!({"messageId": native, "platformSource": "local", "conversationId": native, "role": "user",
                "speakerId": "stated-user", "occurredAt": 1_700_000_000_000_u64, "content": words,
                "parts": [{"kind": "text", "text": words}]});
            let raw = json!([message]).to_string().into_bytes();
            let session = json!({"source": "local:made-up", "nativeSession": native, "root": null, "parent": null, "thread": null,
                "messages": [message], "raw": raw});
            home.owner_at(place, "talk.session.ingest", session);
        };
        // A session has the readers of a room at its place; where there is none it is its importer's alone.
        let room = home.room_at(&bed.world, &[]).id;
        let rooms = home.owner_at(&project, "scope.read_rooms", Value::Null);
        let of_the_project = rooms.as_array().unwrap().iter().find(|room| room["place"] == project).expect("the project's room");
        let joins = json!({"room": of_the_project["room"], "who": bed.lane["principal"], "history": "Full", "role": null});
        home.owner_at(&project, "scope.add_to_room", joins);
        let owed_turns = |count: usize| {
            wait_for("the turns are owed a reading", || {
                let turns: Vec<Value> = bed.owed().into_iter().filter(|key| key["table"] == "memory.turn").collect();
                (turns.len() == count).then_some(turns)
            })
        };
        // What the model finds no claim in: a claim out of an import is held for a person (below).
        ingest(&bed.world, "session-one", "The boat sails on Tuesdays.");
        ingest(&project, "session-two", "The hull is painted on Fridays.");
        home.owner_at(&bed.world, "talk.turn.post", home.post_at(&bed.world, &room, "Mira swims on Wednesdays.", json!([])));
        let turns = owed_turns(3);

        let (outcome, asked) = bed.occurrence(&[&bed.world]);
        let said = report(outcome);
        assert!(said.contains("3 span(s) owed at 1 place(s), ") && said.contains(" marked done, 0 left owed"), "{said}");
        assert!(said.contains("1 turn(s) of them are live"), "{said}");
        let passes: Vec<(&Value, Vec<&Value>)> = asked.iter().filter(|(verb, ..)| verb == "dreamer.pass")
            .map(|(_, at, args)| (at, args["rows"].as_array().unwrap().iter().filter(|row| row["table"] == "memory.turn").collect()))
            .collect();
        // One pass at the world, one where the other session stands, one imported turn in each.
        let mut passes = passes;
        passes.dedup();
        assert_eq!(passes.iter().map(|(at, _)| (*at).clone()).collect::<Vec<_>>(), [bed.world.clone(), project.clone()], "{said}");
        assert!(passes.iter().all(|(_, turns)| turns.len() == 1) && passes[0].1 != passes[1].1, "{passes:?}");
        assert!(passes.iter().all(|(_, handed)| turns.contains(handed[0])));
        let notes = notes_of(&said);
        assert_eq!(notes.len(), 2, "{said}");
        notes.iter().for_each(|note| bed.is_a_note(note));
        assert!(!asked.iter().any(|(verb, ..)| verb == "recall.ask"));
        for words in ["sails", "painted", "swims", "Mira"] {
            assert!(!said.contains(words), "a report holds no word of a row: {said}");
        }
        assert!(bed.owed().iter().all(|key| key["table"] != "memory.turn"));

        // A session beside a note of the Owner's is held to this machine with it: with no model proved to stay here the
        // pass is refused before a request is made. (Imported rows alone are PUBLIC, and go wherever the role is bound.)
        bind(home, &["far-ember"]);
        ingest(&bed.world, "session-three", "The oars are oiled on Thursdays.");
        owed_turns(1);
        bed.wait_until_owed(&[&bed.note_at(&bed.world, "The mast is varnished in May.")]);
        let (outcome, asked) = bed.occurrence(&[&bed.world]);
        let said = report(outcome);
        let handed: Vec<&Value> = asked.iter().filter(|(verb, ..)| verb == "dreamer.pass").map(|(.., args)| &args["rows"]).collect();
        assert_eq!(handed.first().map(|rows| rows.as_array().unwrap().len()), Some(2), "{said}");
        assert!(said.contains("dreamer.pass was refused (dreamer.route_not_proved)") && said.contains("; no note"), "{said}");

        // A claim out of an import waits for a person: its turn stays owed, and the pass is not handed it.
        bind(home, &["here-own"]);
        ingest(&bed.world, "session-four", "Mira rests on Sundays.");
        let kept = owed_turns(1);
        let (outcome, asked) = bed.occurrence(&[&bed.world]);
        let said = report(outcome);
        assert!(said.contains("Held 1; no note") && !asked.iter().any(|(verb, ..)| verb == "dreamer.pass"), "{said}");
        assert!(bed.owed().contains(&kept[0]), "{said}");
    }
}
