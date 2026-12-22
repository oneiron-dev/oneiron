//! A counted seat at the same callback used in the program; no model service.
#[path = "../src/start_judgment.rs"]
mod start_judgment;
use host_home as _;
use host_node::hook::{
    outcome,
    stream::{self, Hit, RankedLine, Request, Settings},
};
use pack_typed_judgments::{
    start::{self, Tier::*, *},
    values::*,
    walk::*,
};
use serde_json::{Value, json};
use start_judgment::*;
use std::{
    fs,
    sync::Mutex,
    time::{Duration, Instant},
};

struct StandIn {
    mode: Mutex<&'static str>,
    reads: Mutex<Vec<Rung>>,
    fit: Accepted,
}
impl ScoreSeat for StandIn {
    fn inspect(&self, source: &Value, deadline: Instant) -> Option<Admission> {
        let mode = *self.mode.lock().unwrap();
        if mode == "missing" {
            return None;
        }
        let actual = Destination {
            provider: "fixture".into(),
            model: "tiny".into(),
            revision: "r1".into(),
            endpoint: "local".into(),
        };
        let mut permitted = actual.clone();
        if mode == "endpoint" {
            permitted.endpoint = "another".into();
        }
        Some(Admission {
            actual,
            permitted,
            source: source.clone(),
            intent: start::NAME.into(),
            route: "score".into(),
            policy_revision: if mode == "drift" { 2 } else { 1 },
            expires: if mode == "expired" {
                Instant::now()
            } else {
                deadline
            },
            lease: (mode != "no lease").then(|| "one read".into()),
            trial_granted: false,
            no_cash_score: mode != "denied",
            m4_green: mode != "red",
            sensitivity_allowed: mode != "sensitive",
            paused: mode == "paused",
            nonblocking: mode != "blocking",
        })
    }
    fn try_read(
        &self,
        _: &Admission,
        rung: Rung,
        q: &DecisionQuestion,
        state: &str,
        _: Instant,
    ) -> (Read, u64) {
        self.reads.lock().unwrap().push(rung);
        assert_eq!(q.name, start::NAME);
        let data: Value = serde_json::from_str(state).unwrap();
        assert_eq!(data["quoted_data"]["task"], "task");
        assert_eq!(data["quoted_data"]["candidate"], "- note 01: \"a line\"");
        let rule = rung == Rung::Rule;
        let pin = ProviderPin {
            rung,
            model: "tiny".into(),
            version: "r1".into(),
        };
        let mode = *self.mode.lock().unwrap();
        if mode == "unknown" && !rule {
            return (Read::Errored { pin: Some(pin) }, 0);
        }
        (
            Read::Answer(RungAnswer {
                pin,
                answer: if rule {
                    DecisionAnswer::Abstain
                } else {
                    DecisionAnswer::Noul(true)
                },
                chance_permille: (!rule).then_some(if mode == "bad" { 1001 } else { 900 }),
                ask_up_permille: None,
                think_more_permille: None,
            }),
            0,
        )
    }
    fn accepted(&self, _: &Value) -> Option<&Accepted> {
        Some(&self.fit)
    }
}
fn checked() -> Accepted {
    let rows: Vec<_> = (0..12)
        .map(|i| {
            let (raw, sufficient, bears) = [
                (100, Title, false),
                (500, Snippet, true),
                (500, Snippet, false),
                (900, Whole, true),
            ][i % 4];
            Case {
                group: Group {
                    question: NAME.into(),
                    revision: REVISION,
                    policy: 1,
                    route: json!(["score", "local"]).to_string(),
                    provider: "fixture".into(),
                    model: "tiny".into(),
                    version: "r1".into(),
                },
                at: i as u64,
                session: format!("s{i}"),
                turn: format!("t{i}"),
                fact: format!("f{i}"),
                answer_id: format!("a{i}"),
                label: Some(start::Label {
                    bears,
                    sufficient,
                    essential: bears,
                    weight_permille: 1000,
                }),
                raw: Some(raw),
                answer: Some(raw >= 500),
                in_band: raw == 500,
                base: Title,
                admitted: true,
                sizes: [Some(10), Some(20), Some(40)],
                budget: 100,
                baseline: Service::default(),
                trial: Service::default(),
            }
        })
        .collect();
    evaluate(
        &rows,
        Windows {
            calibration_from: 4,
            blind_from: 8,
        },
        4,
    )
    .1
    .unwrap()
}

#[test]
fn production_post_blend_gate_and_counted_walk() {
    let seat = Box::leak(Box::new(StandIn {
        mode: Mutex::new("missing"),
        reads: Mutex::new(vec![]),
        fit: checked(),
    }));
    assert!(SCORE_SEAT.set(seat).is_ok());
    stream::install_judge(start_judgment::judge);
    let scope = json!({"session":"morning","person":"writer","place":"project","room":"drafts"});
    let hit = Hit {
        reference: RankedLine {
            kind: "note".into(),
            id: "01".into(),
            at: 1,
            raw: 1.,
            blend: 1.,
            score_milli: 500,
        },
        version: json!(["v1"]),
        text: "- note 01: \"a line\"".into(),
        read: "read 01".into(),
    };
    let fit = json!({"value":{"Map":{"revision":{"Text":pin(&scope,&seat.fit).unwrap()}}}});
    let run = |mode: &str, offer: &'static str, visible: bool| {
        *seat.mode.lock().unwrap() = offer;
        seat.reads.lock().unwrap().clear();
        let settings = Settings::read(
            &json!({"value":{"Text":mode},"mark":"Risky"}),
            &fit,
            &json!({"value":{"Int":4}}),
        );
        let request = settings.as_ref().map(|settings| Request {
            settings,
            scope: &scope,
            task: "task",
            deadline: Instant::now() + Duration::from_secs(1),
            bytes: 500,
        });
        stream::present(request.as_ref(), &hit, true, || {
            visible.then(|| ("the body".into(), true))
        })
    };
    let base = run("off", "ready", true);
    assert!(base.judgment.is_none());
    for denied in [
        "missing",
        "denied",
        "expired",
        "red",
        "paused",
        "blocking",
        "no lease",
        "endpoint",
        "sensitive",
    ] {
        let shown = run("trial", denied, true);
        assert_eq!(shown.line.as_bytes(), base.line.as_bytes());
        assert!(shown.judgment.is_none());
        assert!(seat.reads.lock().unwrap().is_empty());
    }
    let shadow = run("shadow", "ready", true);
    assert_eq!(shadow.line, base.line);
    let j = shadow.judgment.unwrap();
    assert_eq!(j.calls, 1);
    assert_eq!(j.trace["raw"], 900);
    assert_eq!(j.trace["fitted"], 1000);
    assert_eq!(
        *seat.reads.lock().unwrap(),
        [Rung::Rule, Rung::DecisionWire]
    );
    let row = json!({"at":5,"session":"morning","turn":"a1","trace":j.trace,"strong":null});
    let replay = replay_case(
        &row,
        Replay {
            budget: 500,
            sizes: [Some(20), Some(40), Some(50)],
            baseline: Service::default(),
            trial: Service::default(),
        },
    )
    .unwrap();
    assert_eq!(replay.raw, Some(900));
    assert!(replay.label.is_none());
    let mut trial = run("trial", "ready", true);
    assert_eq!(trial.tier, 2);
    assert!(trial.line.contains("the body"));
    assert!(trial.reduce() && trial.reduce());
    assert_eq!(trial.line, base.line);
    assert_eq!(run("trial", "ready", false).line, base.line);
    for offer in ["drift", "bad", "unknown"] {
        let shown = run("trial", offer, true);
        assert_eq!(shown.line, base.line);
        assert_eq!(shown.judgment.unwrap().calls, 1);
    }
}

#[test]
fn only_own_completion_joins_and_only_a_current_review_labels() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    fs::create_dir(root.join("start-receipts")).unwrap();
    let scope = json!({"person":"writer","session":"morning","room":"drafts"});
    let other = json!({"person":"writer","session":"evening","room":"drafts"});
    let open =
        |turn: &str| json!({"turn":turn,"end":"Incomplete","row":{"author":"writer","at":5}});
    for (turn, owner, mode) in [
        ("a1", &scope, "shadow"),
        ("a2", &other, "trial"),
        ("a3", &scope, "off"),
    ] {
        let traces:Vec<_>=["01","02","03"].iter().map(|&id|json!({"id":id,"kind":"note","version":1,"shown":id=="01","read":format!("read {id}")})).collect();
        let receipt = json!({"turn":turn,"scope":owner,"session":owner["session"],"judge":mode,"judgments":traces});
        fs::write(
            root.join(format!("start-receipts/{turn}.json")),
            receipt.to_string(),
        )
        .unwrap();
    }
    let finish = |turn: &str| {
        outcome::join(
            root,
            &scope,
            &open(turn),
            "read 01",
            "\nwrote: plan 01",
            |t| t["id"] != "03",
        )
        .unwrap()
    };
    for orphan in ["a0", "a2", "a3"] {
        finish(orphan);
    }
    assert!(!root.join("start-outcomes").exists());
    finish("a1");
    let rows = || outcome::authorized(root, &scope, "a1", |_| true).unwrap();
    assert_eq!(rows().len(), 2);
    assert_eq!(
        rows()[0]["weak"],
        json!({"cited":true,"expanded":true,"wrote":true})
    );
    assert!(rows().iter().all(|row| row["strong"].is_null()));
    let items = outcome::sample(root, &scope, "a1", "seed", |_| true).unwrap();
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| i.get("shown").is_none()));
    let item = items.iter().find(|i| i["id"] == "01").unwrap();
    let revise = |revision, yes: Option<bool>| {
        outcome::correct(
            root,
            &scope,
            item,
            revision,
            yes.map(|bears| outcome::Label {
                bears,
                sufficient: 1,
                essential: false,
                weight_permille: 1000,
                fact: "fact".into(),
                answer_id: "answer".into(),
            }),
            |_| true,
        )
        .unwrap()
    };
    assert!(revise(1, Some(true)));
    assert!(revise(2, Some(false)));
    finish("a1");
    assert_eq!(rows()[0]["strong"]["bears"], false);
    assert!(!revise(1, Some(true)));
    assert!(
        outcome::authorized(root, &scope, "a1", |_| false)
            .unwrap()
            .is_empty()
    );
    assert!(revise(3, None));
    assert!(rows()[0]["strong"].is_null());
}

#[test]
fn no_route_preserves_bytes_and_failed_ranking_only_shows_state() {
    use core_gate::core_body::part_b::people;
    use core_pack_api::{
        base::fingerprint::{Id, Purpose},
        rows::scope::Place,
    };
    use host_node::{
        door::{self, OwnKey},
        hook,
    };
    use proofs_host::{Build, Vault};
    use std::{
        io::Write,
        os::unix::net::UnixStream,
        process::{Command, Stdio},
        thread,
    };
    let build = || {
        Build::default()
            .with_pack(pack_notes::declaration(), pack_notes::body())
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(
                pack_context_board::declaration(),
                pack_context_board::body(),
            )
    };
    let place = Place::whole_world(Id::of(Purpose::new("start.test"), &[b"garden"]));
    let mut vault = Vault::open(build());
    vault.install(&pack_notes::declaration());
    vault.install(&pack_talk::declaration());
    vault.install(&pack_context_board::declaration());
    vault.never_ask_for_reversible_work();
    let person = vault.owner_person();
    let folder = vault.machine.folder().join("seat");
    let id = vault.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(&folder).unwrap().enrol_args(id, person);
    let enrolled = vault.owner_answer(people::ENROL_KEY, &args, place);
    vault.done_or_confirmed(enrolled, &people::ENROL_KEY);
    vault.close();
    let socket = vault.machine.folder().join("door");
    struct Stop<'a>(&'a std::path::Path);
    impl Drop for Stop<'_> {
        fn drop(&mut self) {
            let _ = door::ask(self.0, "stop", &json!({}));
        }
    }
    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = vault.machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![
                pack_notes::forms,
                pack_talk::forms,
                pack_context_board::forms,
            ];
            proofs_host::open(opening).serve(&socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        let _stop = Stop(&socket);
        let call = |verb: &str, args: Value| {
            let reply = door::ask(
                &socket,
                "call",
                &json!({"verb":verb,"args":args,"place":place}),
            )
            .unwrap();
            assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
            reply["result"]["output"].clone()
        };
        let room = call("scope.make_room", Value::Null);
        let create = |kind: &str, title: &str| {
            call(
                "notes.kind.register",
                json!({"kind":kind,"name":kind,"level":"vault","extraction":"allowed","retention":"durable","archive_after_days":null}),
            );
            call("notes.create",json!({"kind":kind,"title":title,"text":title,"tags":[],"about":[],"source":"UserStated","written_from":[],"origin":null,"overrides":{"extraction":null,"level":null,"retention":null,"archive_after_days":null}}))["note"].as_str().unwrap().to_owned()
        };
        let state = create("plan", "garden plan");
        let note = create("memory", "primrose");
        let hook = |args: &[&str], input: Value| {
            let mut child = Command::new(env!("CARGO_BIN_EXE_oneiron"))
                .env(door::DOOR_VAR, &socket)
                .env(hook::AS_VAR, &folder)
                .env(hook::PLACE_VAR, json!(place).to_string())
                .env(hook::ROOM_VAR, room.as_str().unwrap())
                .env_remove(hook::TABLE_VAR)
                .env_remove(hook::SESSION_VAR)
                .arg("hook")
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(out.status.success(), "{:?}", out);
            String::from_utf8(out.stdout).unwrap()
        };
        let run = |session: &str, args: &[&str]| {
            let out = hook(args, json!({"session_id":session,"prompt":"primrose"}));
            let end = hook(
                &["end"],
                json!({"session_id":session,"asked":"primrose","said":"finished"}),
            );
            let turn = end.split_whitespace().nth(2).unwrap();
            let receipt: Value = serde_json::from_slice(
                &fs::read(folder.join(format!("start-receipts/{turn}.json"))).unwrap(),
            )
            .unwrap();
            assert_eq!(receipt["judge"], "off");
            assert_eq!(receipt["model_calls"], 0);
            assert!(!folder.join("start-outcomes").exists());
            (out, receipt)
        };
        let (base, _) = run("one", &["start"]);
        assert!(base.contains(&note), "{base}");
        for mode in ["shadow", "trial"] {
            call(
                "setting.set",
                json!({"key":"board.start.judge","place":"Vault","value":{"Text":mode}}),
            );
            let (text, _) = run(mode, &["start"]);
            assert_eq!(text.as_bytes(), base.as_bytes());
        }
        let (text, r) = run("last", &["start", "--count", "4294967296"]);
        assert!(text.contains(&state) && !text.contains(&note));
        assert!(r["rank"].as_str().unwrap().contains("failed") && r["recall"] == json!([]));
    });
}
