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
    use host_node::kagebunshin::door::HostDoor;
    use host_node::kagebunshin::dreamer_recipe;
    use host_node::kagebunshin::drivers::DriverFactory;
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
        let candidate = |source: &&Value| {
            json!({"subject": "new:P1", "predicate": "noted", "value": "said", "confidence": 0.5,
                "evidence_refs": [{"source": source["ref"], "quote": source["text"]}]})
        };
        let candidates: Vec<Value> = sources.iter().map(candidate).collect();
        json!({"candidates": candidates, "persons": [person]}).to_string()
    }

    /// What a model says to what it is asked: extraction's object where sources are asked about, else one line.
    fn said_to(asked: &str) -> String {
        match serde_json::from_str::<Value>(asked) {
            Ok(request) if request["sources"].is_array() => candidates(&request),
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

    /// The catalogue at the home's world: the Dreamer's own model on this machine, another on the far server, one free
    /// offer each. The Dreamer's role is bound to the far server FIRST; extraction to the model here alone.
    fn catalogue(home: &Home) {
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
            home.owner("model.provider.put", with(&row, reached));
            let row = json!({
                "id": id, "kinds": ["Generate"], "takes_images": false, "takes_audio": false,
                "context_tokens": 100_000, "max_output_tokens": 12_288, "descriptions": [id, "", "", ""],
                "scores": [], "retires_at": null, "abilities": [],
                "prices": {"input": 0, "output": 0, "cache_read": 0, "cache_write": 0, "image": 0,
                    "audio_in_second": 0, "audio_out_second": 0},
            });
            home.owner("model.model.put", row);
            let row = json!({"name": offer, "model": id, "provider": provider, "wire_model": wire_model, "kinds": ["Generate"], "paid": "Free"});
            home.owner("model.offer.put", row);
        }
        bind(home, &["far-ember", "here-own"]);
        home.owner("model.here.report", Value::Null);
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
        catalogue(&home);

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
        assert!(first.contains("1 span(s) owed at 1 place(s), 1 marked done, 0 left owed; outcomes: NewClaim 1; note "), "{continuous}");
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
}
