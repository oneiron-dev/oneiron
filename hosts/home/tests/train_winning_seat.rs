//! The agent trains and binds through the door. A score against the role
//! identifies the actual model before the swap, after restart and after undo.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use crate::train_paired_result::{
    decision::{self, BASE, EXPORT, EXPORTED, HELD_OUT, PROBE, file},
    trainer_scope,
};
use core_gate::core_body::part_a::memory::PutRecordInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SeatSlotPrevious, SettingPlace};
use core_pack_api::rows::{memory::Source, scope::level};
use host_home::{linked::linked, training_serve::DeviceEvaluator};
use pack_model_routing::forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use pack_model_training::forms::{
    BaseManifest, BindArgs, Binding, Metric, Prepared, ResultSeen, RunOutcome, RunSeen, RunState,
    SeatOutcome,
};
use pack_model_training::{ports, pure};
use proofs_host::models::decision_server::{self, DecisionServer};
use proofs_host::models::decision_worker::{DecisionWorker, Refuses};
use proofs_host::program::{Seat, read, said};
use proofs_host::seats::{Served, id, raw};
use serde_json::{Value, json};
use std::process::Output;
use std::sync::Arc;

const ROLE: &str = "judge.rung.decision_wire";
const FIRST: &str = "decision/first";
const TRAINS: &str = "memory.put_record train.prepare train.start train.pin_dispatch train.take \
    train.test train.pin_test";

#[test]
fn train_winning_seat() {
    let server = DecisionServer::default();
    let home = served(&server);
    catalogue(&home);
    server.holds(FIRST, &file(BASE));
    home.owner("model.here.report", Value::Null);
    let agent = home.seat("agent");
    home.member(&agent);
    let grant = home.grant_of(&agent, TRAINS, json!({}));
    let (run, result) = train(&home, &agent);
    let mut scene = Scene {
        home,
        agent,
        run,
        result,
    };
    scene.owner_overrides_score(&server);
    scene.agent_follows_win(&grant);
    scene.restore_previous_order();
}

struct Scene {
    home: Served,
    agent: Seat,
    run: Id,
    result: Id,
}

fn served(server: &DecisionServer) -> Served {
    let server = server.clone();
    let worker = DecisionWorker::new(Refuses::Nothing);
    let home = Served::changed(linked, "skills gpu model train", move |opening| {
        let (trainer, runs) = trainer_scope::filler();
        opening.compiled.push(trainer);
        opening.bodies.push(Arc::new(runs));
        opening.compiled.push(decision_server::declaration());
        opening.bodies.push(Arc::new(server.clone()));
        let evaluator =
            DeviceEvaluator::new(worker.launcher(), worker.runtime(), worker.settings());
        opening
            .ports
            .local
            .insert(ports::EVALUATOR, Arc::new(evaluator));
    });
    home.install(trainer_scope::FILLER);
    home.install(decision_server::PACK.as_str());
    home.never_ask();
    let often = Trigger::Every {
        period_ms: 50,
        first: None,
    };
    home.runs_jobs(&often, &often);
    home.set(
        "gpu.scope.filled_by",
        json!({"Text": trainer_scope::FILLER}),
    );
    home.set("gpu.machine.execution", json!({"Name": "on"}));
    home
}

fn catalogue(home: &Served) {
    let provider = json!({
        "name": "this-machine", "filler": decision_server::PACK, "locality": "OnDevice",
        "host": null, "base_path": "", "login": null, "codecs": {"Score": "local"},
        "requests_a_minute": 0, "cache": {"warm_secs": 0, "long_warm_secs": 0, "blocks": 0},
        "prepaid": false, "sends_output_cap": false, "max_output_tokens": 0,
    });
    let model = json!({
        "id": FIRST, "kinds": ["Score"], "takes_images": false, "takes_audio": false,
        "context_tokens": 0, "max_output_tokens": 0, "scores": [], "retires_at": null,
        "descriptions": ["the first", "", "", ""], "abilities": [],
        "prices": {
            "input": 0, "output": 0, "cache_read": 0, "cache_write": 0, "image": 0,
            "audio_in_second": 0, "audio_out_second": 0,
        },
    });
    let offer = json!({
        "name": FIRST, "model": FIRST, "provider": "this-machine", "wire_model": FIRST,
        "kinds": ["Score"], "paid": "Free",
    });
    let season = json!({"name": "latest", "roles": {(ROLE): [FIRST]}, "replaced": null});
    home.owner("model.provider.put", provider);
    home.owner("model.model.put", model);
    home.owner("model.offer.put", offer);
    home.owner("model.season.put", season);
}

fn train(home: &Served, agent: &Seat) -> (Id, Id) {
    let rows: Vec<_> = decision::records()
        .map(|text| {
            let record = PutRecordInput {
                kind: Name::new("memory.record"),
                text,
                fields: Default::default(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: vec![],
                origin: vec![],
                occurred: None,
            };
            home.by(agent, "memory.put_record", json!(record))
        })
        .collect();
    let cut = json!({
        "seat": {"Role": {"role": ROLE}}, "rows": rows, "held_out_permille": 0,
        "order": "Input", "holdout": {"Indices": HELD_OUT.collect::<Vec<_>>()},
    });
    let Prepared { run, .. } = read(&home.by(agent, "train.prepare", cut));
    let saved = read(&home.owner("skills.save", json!(decision::skill())));
    let keep = decision::base();
    home.owner("train.base.keep_file", json!(keep));
    let manifest = BaseManifest {
        model: keep.model,
        files: vec![(keep.kind, keep.file)],
    };
    let base = read(&home.owner("train.base.keep", json!(manifest)));
    let start = decision::start(run, saved, base);
    let started: RunOutcome = read(&home.by(agent, "train.start", json!(start)));
    let RunState::Ordered { order } = started.state else {
        panic!("expected one order: {started:?}")
    };
    let key = home.until("the job's place", || {
        let seen = home.owner("gpu.order.read", json!({"order": order}));
        let key = &seen["placements"][0][1]["key"];
        (!key.is_null()).then(|| read(key))
    });
    let finish = json!({"verb": trainer_scope::FINISH, "place": null, "args_raw": raw(&decision::finish(key))});
    let ended = home.ask("call", finish);
    assert_eq!(ended["result"]["answer"], "done", "{ended}");
    let named = json!({"run": run});
    home.until("the take", || {
        let taken: RunOutcome = read(&home.by(agent, "train.take", named.clone()));
        (taken.state == RunState::KeptUnproved).then_some(())
    });
    let taken: RunSeen = read(&home.by(agent, "train.read", named));
    (run, taken.row.checkpoint.expect("a result"))
}

impl Scene {
    fn read_run(&self) -> RunSeen {
        read(
            &self
                .home
                .by(&self.agent, "train.read", json!({"run": self.run})),
        )
    }

    fn tested(&self, tolerance: &str) -> RunState {
        self.home
            .set("train.probe.tolerance", json!({"Name": tolerance}));
        let args = decision::comparison(self.run, None, Metric::Answers, None);
        let outcome: RunOutcome = read(&self.home.by(&self.agent, "train.test", json!(args)));
        self.home.passes(5);
        outcome.state
    }

    fn seat(&self, by: Option<&Seat>, more: &[&str]) -> Output {
        let (run, place) = (self.run.to_hex(), self.home.place.to_string());
        let args = [&["train-seat", &run, "--place", &place][..], more].concat();
        match by {
            Some(agent) => self.home.run_as(agent, args),
            None => self.home.run(args),
        }
    }

    fn agent_seats(&self, more: &[&str]) -> SeatOutcome {
        let reply = said(self.seat(Some(&self.agent), more));
        serde_json::from_str(&reply).expect("the run and its binding")
    }

    #[track_caller]
    fn refused(&self, by: Option<&Seat>, more: &[&str], word: &str) -> String {
        let out = self.seat(by, more);
        assert_eq!(out.status.code(), Some(1));
        String::from_utf8(out.stderr)
            .unwrap()
            .strip_prefix(&format!("train-seat: {word}: "))
            .unwrap_or_else(|| panic!("expected {word}"))
            .trim_end()
            .to_owned()
    }

    fn route(&self) -> (String, f32) {
        let messages = ["Is it?", PROBE].map(|text| Message {
            role: Role::User,
            parts: vec![Part::Text {
                text: text.into(),
                signature: None,
            }],
        });
        let ask = CallAsked {
            bind: Bind::Role(ROLE.into()),
            messages: messages.into(),
            tools: vec![],
            params: Default::default(),
            schema: None,
            deadline: None,
            nobody_waits: false,
            voice: None,
        };
        let answer: CallAnswered =
            self.home
                .typed(&self.agent, &self.home.place, "model.score", &ask);
        let [Part::Score { index: 0, score }] = answer.parts[..] else {
            panic!("expected one score: {answer:?}")
        };
        (answer.served.offer, score)
    }

    fn winner(&self) -> (String, f32) {
        (pure::offer_of(self.result), EXPORTED * 0.8)
    }

    fn roles(&self) -> Value {
        let slot = json!({"key": "model.roles", "place": "Vault"});
        self.home.owner("setting.read_slot", slot)["value"].take()
    }

    fn owner_overrides_score(&self, server: &DecisionServer) {
        // The export improves answers but "recipe" requires exact reference logits.
        let lost = RunState::Scored { better: false };
        assert_eq!(self.tested("recipe"), lost);
        self.refused(None, &[], "train.not_better");
        let digest = self.result.to_hex();
        let force = ["--checkpoint", &digest, "--against-the-score"];
        let why = self.refused(None, &force, "train.not_served");
        assert!(why.ends_with("NotReadyHere"), "{why}");
        assert_eq!(
            (self.read_run().row.state, self.roles()),
            (lost, Value::Null)
        );
        assert_eq!(self.route(), first());

        let ask = json!({"run": self.run, "name": EXPORT, "from": 0, "len": file(EXPORTED).len()});
        let kept: ResultSeen = read(&self.home.owner("train.result.file", ask));
        assert_eq!(kept.result, self.result);
        assert_eq!(kept.bytes, file(EXPORTED));
        server.holds(&pure::offer_of(kept.result), &kept.bytes);
        self.home.owner("model.here.report", Value::Null);
        let force = BindArgs {
            run: self.run,
            checkpoint: self.result,
            against_the_score: true,
        };
        let bound: SeatOutcome = read(&self.home.owner("train.bind", json!(force)));
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(self.route(), self.winner());
        let freed: SeatOutcome = read(&self.home.owner("train.unbind", json!({"run": self.run})));
        assert_eq!(freed.state, RunState::Unbound);
        assert_eq!(self.route(), first());
    }

    fn agent_follows_win(&mut self, grant: &str) {
        assert_eq!(self.tested("50"), RunState::Scored { better: true });
        self.home.take_back(grant);
        self.refused(Some(&self.agent), &[], "grant.missing_power");
        self.home
            .give(self.agent.holder(), &["train.bind", "train.unbind"]);
        let signs = json!({
            "holder": self.agent.holder(), "role": null, "powers": ["setting.set"], "reach": "Vault",
            "kind": "Ordinary", "line_maxima": {}, "widens": null,
        });
        self.home.owner("grant.give", signs);
        let bound = self.agent_seats(&[]);
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(self.route(), self.winner());
        assert_eq!(self.read_run().binding.as_ref(), Some(&bound.binding));

        self.home.reopen();
        assert_eq!(self.route(), self.winner());
        assert_eq!(self.agent_seats(&["--undo"]).state, RunState::Unbound);
        assert_eq!(self.route(), first());
        assert_eq!(self.roles(), Value::Null);

        let run = self.read_run();
        let shown = run.binding.expect("a binding");
        let undo = shown.undone.as_ref().expect("an undo");
        let swap = shown.swapped.as_ref().expect("a swap");
        assert_ne!(&shown.revision, swap);
        assert_ne!(undo, swap);
        let expected = Binding {
            slot: SettingPlace::Vault,
            role: ROLE.into(),
            offer: pure::offer_of(self.result),
            previous: SeatSlotPrevious::SlotAbsent,
            undone: Some(undo.clone()),
            ..bound.binding
        };
        assert_eq!((run.row.state, shown), (RunState::Unbound, expected));
    }

    fn restore_previous_order(&self) {
        let chat = json!({"List": [{"Text": "elsewhere"}]});
        let order = json!({"List": [{"Map": {"model": {"Text": FIRST}}}, {"Text": "elsewhere"}]});
        let written = json!({"Map": {"chat": chat, (ROLE): order}});
        self.home.set("model.roles", written.clone());
        let another = id("another result").to_hex();
        self.refused(
            Some(&self.agent),
            &["--checkpoint", &another],
            "train.not_this_result",
        );
        assert_eq!(self.roles(), written);

        let bound = self.agent_seats(&["--checkpoint", &self.result.to_hex()]);
        assert_eq!(bound.state, RunState::Bound);
        let alone = json!({"List": [{"Text": pure::offer_of(self.result)}]});
        assert_eq!(self.roles(), json!({"Map": {"chat": chat, (ROLE): alone}}));
        assert_eq!(self.route(), self.winner());
        assert_eq!(self.agent_seats(&["--undo"]).state, RunState::Unbound);
        assert_eq!(self.roles(), written);
        assert_eq!(self.route(), first());
    }
}

fn first() -> (String, f32) {
    (FIRST.into(), BASE * 0.8)
}
