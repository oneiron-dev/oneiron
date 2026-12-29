//! A result that wins its test takes the seat it was trained for, and gives it back. An agent trains a decision through
//! the laboratory's job stand-in, tests it at Home's evaluator and follows the win with `oneiron train-seat`. Where the
//! role goes is read from what serves the next score routed to it: a stand-in that holds the file of each model.
#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

#[path = "../../../packs/pack-model-training/tests/model_training/trainer_scope.rs"]
mod trainer_scope;

use core_gate::core_body::part_a::memory::PutRecordInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::Trigger;
use core_pack_api::decls::setting::{SeatSlotPrevious, SettingPlace};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use host_home::linked::linked;
use host_home::training_serve::DeviceEvaluator;
use pack_model_routing::forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use pack_model_training::forms::{
    AnswerText, Answers, Base, BaseFileIn, BaseManifest, BindArgs, Binding, Destination, FileKind,
    FilePin, Layout, Metric, Prepared, ProbeCase, ProbePlan, ResultSeen, RunOutcome, RunSeen,
    RunState, SeatOutcome, SkillStart, StartPlan, TestArgs, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL, ports, pure};
use pack_skills::forms::Saved;
use proofs_host::models::decision_server::{self, DecisionServer};
use proofs_host::models::decision_worker::{DecisionWorker, NO, Refuses, YES};
use proofs_host::program::{Seat, read, said};
use proofs_host::seats::{Served, id, raw};
use serde_json::{Value, json};
use std::process::Output;
use std::sync::Arc;
use trainer_scope::{FILLER, FINISH, Finish};

/// The role the run trains for: a decision asked on the wire.
const ROLE: &str = "judge.rung.decision_wire";
/// The model the season sends that role to, and its offer.
const FIRST: &str = "decision/first";

const SCRIPT: &str = "scripts/train.py";
const RESULT: &str = "model.safetensors";
const EXPORT: &str = "model.gguf";
const PROBE: &str = "{\"x\":0.8}";

/// The weight of the result, of the export it is served from, and of the model it started from. A model scores
/// `{"x":x}` with its weight times x, and says yes to it where that is more than one half.
const TRAINED: f32 = 1.00390625;
const EXPORTED: f32 = 1.0;
const BASE: f32 = 0.25;

/// What the agent may do while it trains, beside a member's own work: nothing that binds.
const TRAINS: &str = "memory.put_record train.prepare train.start train.pin_dispatch train.take \
    train.test train.pin_test";

/// MUST PROVE: with the powers of the bind alone an agent follows a win, and the next score routed to the role is the
/// result's. After a reopen its undo gives the seat back what it held, the season's route or an order of offers, and the
/// run shows the swap and the undo. A result that did not win is bound by the same bind, where its caller says so.
#[test]
fn train_winning_seat() {
    let mut scene = Scene::open();
    scene.a_result_that_did_not_win_is_bound_only_against_the_score();
    scene.an_agent_follows_a_win_and_gives_the_seat_back_after_a_reopen();
    scene.an_order_of_offers_comes_back_as_it_stood();
}

/// A home where an agent has trained a result, and what serves the models of its machine.
struct Scene {
    home: Served,
    server: DecisionServer,
    agent: Seat,
    /// The Grant the agent trained under.
    trains: String,
    run: Id,
    /// The digest of the run's result.
    result: Id,
}

/// The file of a model: whatever reads one here reads the weight from its last four bytes.
fn file(weight: f32) -> Vec<u8> {
    [b"one weight: ".as_slice(), &weight.to_le_bytes()].concat()
}

/// The agent's rows in their order: four to train on, then twelve held out. Of those the result is right on eleven, and
/// the model it started from on four.
fn rows() -> impl Iterator<Item = String> {
    let some = [
        (3, 0.25, 0),
        (1, 0.25, 1),
        (8, 0.75, 1),
        (1, 0.75, 0),
        (3, 0.25, 0),
    ];
    let rows = some.into_iter().flat_map(|(n, x, y)| vec![(x, y); n]);
    rows.enumerate()
        .map(|(of, (x, y))| format!("{{\"x\":{x},\"y\":{y},\"of\":{of}}}"))
}

/// The decision program over the run's rows, from the base, with its weights and an export of them to come back.
fn plan(base: Base) -> StartPlan {
    let command = ["python3", "-I", "-B", SCRIPT, "rows.jsonl", "settings.json"];
    let files = [RESULT, "base/model.safetensors"];
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash::of(PROBE.as_bytes()),
    };
    StartPlan {
        argv: command.into_iter().chain(files).map(String::from).collect(),
        settings: b"{\"rate\": 0.5}\n".to_vec(),
        base,
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: "rows.jsonl".into(),
            settings: "settings.json".into(),
            base: Some("base".into()),
        },
        resources: gpu::Request {
            threads: 1,
            memory_mib: 512,
            disk_mib: 64,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        placement: Vec::new(),
        destination: Destination::Here,
        evaluation: ProbePlan {
            harness: "decision/paired@1".into(),
            settings: b"more than twice the noise".to_vec(),
            cases: vec![probe],
        },
        writes: vec![
            (FileKind::Weights, RESULT.into()),
            (FileKind::Weights, EXPORT.into()),
        ],
    }
}

/// A home whose jobs run in the trainer's stand-in, whose evaluator is Home's over a worker that computes, and whose own
/// models `server` serves.
fn served(server: &DecisionServer) -> Served {
    let (server, worker) = (server.clone(), DecisionWorker::new(Refuses::Nothing));
    let home = Served::changed(linked, "skills gpu model train", move |opening| {
        let (trainer, runs) = trainer_scope::filler();
        opening.compiled.push(trainer);
        opening.bodies.push(Arc::new(runs));
        opening.compiled.push(decision_server::declaration());
        opening.bodies.push(Arc::new(server.clone()));
        let (launcher, runtime) = (worker.launcher(), worker.runtime());
        let evaluator = DeviceEvaluator::new(launcher, runtime, worker.settings());
        let evaluator = Arc::new(evaluator);
        opening.ports.local.insert(ports::EVALUATOR, evaluator);
    });
    home.install(FILLER);
    home.install(decision_server::PACK.as_str());
    home.never_ask();
    let (period_ms, first) = (50, None);
    let often = json!(Trigger::Every { period_ms, first }.to_value());
    home.set("gpu.loop.place_every", often.clone());
    home.set("gpu.loop.serve_every", often);
    home.set("gpu.scope.filled_by", json!({ "Text": FILLER }));
    home.set("gpu.machine.execution", json!({"Name": "on"}));
    home
}

/// The Owner's catalogue: this machine as a provider, the model a run starts from, and the season that sends the role
/// to it.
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

/// The base the Owner keeps for runs to start from.
fn kept_base(home: &Served) -> Base {
    let (kind, bytes) = (FileKind::Weights, file(BASE));
    let model = "decision/first@1".to_string();
    let file = FilePin {
        name: RESULT.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(&bytes),
    };
    let files = vec![(kind, file.clone())];
    let keep = BaseFileIn {
        model: model.clone(),
        kind,
        file,
        bytes,
    };
    home.owner("train.base.keep_file", json!(keep));
    let keep = json!(BaseManifest { model, files });
    Base::Content(read(&home.owner("train.base.keep", keep)))
}

/// The agent cuts its rows, starts the decision program on them, and takes the files the stand-in ends the job with: the
/// run and its result.
fn trained(home: &Served, agent: &Seat) -> (Id, Id) {
    let put = |text| {
        let record = PutRecordInput {
            kind: Name::new("memory.record"),
            text,
            fields: Default::default(),
            source: Source::Generated,
            level: level::PRIVATE,
            written_from: Vec::new(),
            origin: Vec::new(),
            occurred: None,
        };
        home.by(agent, "memory.put_record", json!(record))
    };
    let rows: Vec<Value> = rows().map(put).collect();
    let held_out: Vec<u32> = (4..16).collect();
    let cut = json!({
        "seat": {"Role": {"role": ROLE}}, "rows": rows, "held_out_permille": 0,
        "order": "Input", "holdout": {"Indices": held_out},
    });
    let Prepared { run, .. } = read(&home.by(agent, "train.prepare", cut));

    let program = json!({"path": SCRIPT, "bytes": DECISION_PROGRAM.as_bytes()});
    let skill = json!({
        "file": DECISION_SKILL, "files": [program], "protected": false, "shipped_by": null,
    });
    let Saved { skill, .. } = read(&home.owner("skills.save", skill));
    let start = SkillStart {
        run,
        skill,
        program: None,
        plan: plan(kept_base(home)),
    };
    let started: RunOutcome = read(&home.by(agent, "train.start", json!(start)));
    let RunState::Ordered { order } = started.state else {
        panic!("a start here is ordered: {started:?}")
    };
    let key: Id = home.until("the job's place", || {
        let seen = home.owner("gpu.order.read", json!({ "order": order }));
        let key = &seen["placements"][0][1]["key"];
        (!key.is_null()).then(|| read(key))
    });
    let outputs = [(RESULT, TRAINED), (EXPORT, EXPORTED)];
    let outputs = outputs.map(|(name, weight)| (name.to_string(), file(weight)));
    let finish = raw(&Finish {
        key,
        outputs: outputs.to_vec(),
    });
    let finish = json!({"verb": FINISH, "place": null, "args_raw": finish});
    let ended = home.ask("call", finish);
    assert_eq!(ended["result"]["answer"], "done", "{ended}");

    let named = json!({ "run": run });
    home.until("the take", || {
        let taken = home.by(agent, "train.take", named.clone());
        (read::<RunOutcome>(&taken).state == RunState::KeptUnproved).then_some(())
    });
    let taken: RunSeen = read(&home.by(agent, "train.read", named));
    (run, taken.row.checkpoint.expect("a result"))
}

impl Scene {
    fn open() -> Scene {
        let server = DecisionServer::default();
        let home = served(&server);
        catalogue(&home);
        server.holds(FIRST, &file(BASE));
        home.owner("model.here.report", Value::Null);
        let agent = home.seat("agent");
        home.member(&agent);
        let trains = home.grant_of(&agent, TRAINS, json!({}));
        let (run, result) = trained(&home, &agent);
        Scene {
            home,
            server,
            agent,
            trains,
            run,
            result,
        }
    }

    /// The run as the agent reads it.
    fn reads(&self) -> RunSeen {
        let run = json!({"run": self.run});
        read(&self.home.by(&self.agent, "train.read", run))
    }

    /// The agent tests the result against the model it started from. Then the host has a while to itself.
    fn tests(&self) -> RunState {
        let [no, yes] = [NO, YES].map(|(text, token)| AnswerText {
            text: text.into(),
            token,
        });
        let args = TestArgs {
            run: self.run,
            campaign: None,
            incumbent: None,
            metric: Metric::Answers,
            margin: None,
            answers: Answers { no, yes },
            probes: vec![PROBE.into()],
        };
        let tested = self.home.by(&self.agent, "train.test", json!(args));
        self.home.passes(5);
        read::<RunOutcome>(&tested).state
    }

    /// `oneiron train-seat` of the run, by the agent, or with none by the Owner at his own door.
    fn seat(&self, by: Option<&Seat>, more: &[&str]) -> Output {
        let (run, place) = (self.run.to_hex(), self.home.place.to_string());
        let words = [&["train-seat", &run, "--place", &place][..], more].concat();
        match by {
            Some(seat) => self.home.run_as(seat, words),
            None => self.home.run(words),
        }
    }

    /// The same by the agent, and done.
    fn seated(&self, more: &[&str]) -> SeatOutcome {
        let told = said(self.seat(Some(&self.agent), more));
        serde_json::from_str(&told).expect("the run and its binding")
    }

    /// The same, and refused with this word: why.
    #[track_caller]
    fn kept_out(&self, by: Option<&Seat>, more: &[&str], word: &str) -> String {
        let told = self.seat(by, more);
        let why = String::from_utf8_lossy(&told.stderr);
        let of_the_word = why.strip_prefix(&format!("train-seat: {word}: "));
        let why = of_the_word.unwrap_or_else(|| panic!("no {word}: {told:?}"));
        assert_eq!(told.status.code(), Some(1));
        why.trim_end().to_string()
    }

    /// The next score the agent asks of the role: the offer that served it, and the score.
    fn routed(&self) -> (String, f32) {
        let says = |text: &str| {
            let (text, signature) = (text.to_string(), None);
            let parts = vec![Part::Text { text, signature }];
            let role = Role::User;
            Message { role, parts }
        };
        let asked = CallAsked {
            bind: Bind::Role(ROLE.into()),
            messages: vec![says("Is it?"), says(PROBE)],
            tools: Vec::new(),
            params: Default::default(),
            schema: None,
            deadline: None,
            nobody_waits: false,
            voice: None,
        };
        let (home, agent) = (&self.home, &self.agent);
        let told: CallAnswered = home.typed(agent, &home.place, "model.score", &asked);
        let [Part::Score { index: 0, score }] = told.parts[..] else {
            panic!("one score: {told:?}")
        };
        (told.served.offer, score)
    }

    /// What [`Scene::routed`] tells while the role goes to the result.
    fn to_the_result(&self) -> (String, f32) {
        (pure::offer_of(self.result), EXPORTED * 0.8)
    }

    /// What `model.roles` holds at the vault as the door writes it, or null where it holds nothing of its own.
    fn roles(&self) -> Value {
        let slot = json!({"key": "model.roles", "place": "Vault"});
        self.home.owner("setting.read_slot", slot)["value"].take()
    }

    /// The export is not its reference to the last place, and no tolerance is said: however much better it answers, the
    /// result fails its test.
    fn a_result_that_did_not_win_is_bound_only_against_the_score(&self) {
        // The word `recipe` says no tolerance; left unset it is the shipped 50 thousandths (good defaults B22).
        self.home
            .set("train.probe.tolerance", json!({"Name": "recipe"}));
        let lost = RunState::Scored { better: false };
        assert_eq!(self.tests(), lost);
        self.kept_out(None, &[], "train.not_better");

        // The Owner's choice, while the machine serves no such model: the route read back is not the result's.
        let digest = self.result.to_hex();
        let chosen = ["--checkpoint", &digest, "--against-the-score"];
        let why = self.kept_out(None, &chosen, "train.not_served");
        assert!(why.ends_with("NotReadyHere"), "the pack listed it: {why}");
        assert_eq!((self.reads().row.state, self.roles()), (lost, Value::Null));
        assert_eq!(self.routed(), to_the_first());

        // The same bind asked of the vault itself, once the machine serves the file the run kept.
        let len = file(EXPORTED).len();
        let ask = json!({"run": self.run, "name": EXPORT, "from": 0, "len": len});
        let kept: ResultSeen = read(&self.home.owner("train.result.file", ask));
        self.server.holds(&pure::offer_of(kept.result), &kept.bytes);
        self.home.owner("model.here.report", Value::Null);
        let chosen = json!(BindArgs {
            run: self.run,
            checkpoint: self.result,
            against_the_score: true,
        });
        let bound: SeatOutcome = read(&self.home.owner("train.bind", chosen));
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(self.routed(), self.to_the_result());
        let run = json!({"run": self.run});
        let freed: SeatOutcome = read(&self.home.owner("train.unbind", run));
        assert_eq!(freed.state, RunState::Unbound);
        assert_eq!(self.routed(), to_the_first());
    }

    /// With a tolerance the same result wins. The agent binds it after the Grant it trained under is taken back: it holds
    /// the bind and its undo, and the power over a Setting that the core asks of whoever signs its change.
    fn an_agent_follows_a_win_and_gives_the_seat_back_after_a_reopen(&mut self) {
        let (home, agent) = (&self.home, &self.agent);
        home.set("train.probe.tolerance", json!({"Name": "50"}));
        assert_eq!(self.tests(), RunState::Scored { better: true });
        home.take_back(&self.trains);
        self.kept_out(Some(agent), &[], "grant.missing_power");
        home.give(agent.holder(), &["train.bind", "train.unbind"]);
        let signs = json!({
            "holder": agent.holder(), "role": null, "powers": ["setting.set"], "reach": "Vault",
            "kind": "Ordinary", "line_maxima": {}, "widens": null,
        });
        home.owner("grant.give", signs);

        let bound = self.seated(&[]);
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(self.routed(), self.to_the_result());
        let swap = bound.binding;
        assert_eq!(self.reads().binding.as_ref(), Some(&swap));

        self.home.reopen();
        assert_eq!(self.routed(), self.to_the_result());
        assert_eq!(self.seated(&["--undo"]).state, RunState::Unbound);
        assert_eq!(self.routed(), to_the_first());
        assert_eq!(self.roles(), Value::Null);

        // The run shows both: over which revision of the seat it was taken, and that it was given back.
        let run = self.reads();
        let shown = run.binding.expect("the run was bound");
        let [revision, swapped, undone] = [
            Some(&shown.revision),
            shown.swapped.as_ref(),
            shown.undone.as_ref(),
        ];
        assert!(revision != swapped && swapped != undone && undone.is_some());
        let expected = Binding {
            slot: SettingPlace::Vault,
            role: ROLE.into(),
            offer: pure::offer_of(self.result),
            previous: SeatSlotPrevious::SlotAbsent,
            undone: undone.cloned(),
            ..swap
        };
        assert_eq!((run.row.state, shown), (RunState::Unbound, expected));
    }

    /// An order the Owner wrote, one entry of it a map, beside another role's: a bind takes the one role alone, by a
    /// digest that the run does hold, and its undo leaves the Setting as the Owner wrote it.
    fn an_order_of_offers_comes_back_as_it_stood(&self) {
        let agent = Some(&self.agent);
        let of_chat = json!({"List": [{"Text": "elsewhere"}]});
        let order = json!({"List": [{"Map": {"model": {"Text": FIRST}}}, {"Text": "elsewhere"}]});
        let written = json!({"Map": {"chat": of_chat, (ROLE): order}});
        self.home.set("model.roles", written.clone());
        let another = id("another result").to_hex();
        self.kept_out(agent, &["--checkpoint", &another], "train.not_this_result");
        assert_eq!(self.roles(), written);

        let bound = self.seated(&["--checkpoint", &self.result.to_hex()]);
        assert_eq!(bound.state, RunState::Bound);
        let alone = json!({"List": [{"Text": pure::offer_of(self.result)}]});
        let taken = json!({"Map": {"chat": of_chat, (ROLE): alone}});
        assert_eq!(self.roles(), taken);
        assert_eq!(self.routed(), self.to_the_result());
        assert_eq!(self.seated(&["--undo"]).state, RunState::Unbound);
        assert_eq!(self.roles(), written);
        assert_eq!(self.routed(), to_the_first());
    }
}

/// What [`Scene::routed`] tells while the role goes where the season sends it.
fn to_the_first() -> (String, f32) {
    (FIRST.into(), BASE * 0.8)
}
