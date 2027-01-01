//! A lead trains through its own ticket, real staging CLI and company loop.
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::register::Name;
use core_pack_api::rows::{memory::Source, scope::level, store::BlobHash};
use host_home::linked::linked;
use pack_model_training::forms::{
    Base, Destination, FileKind, InputsSeen, Layout, Prepared, ProbeCase, ProbePlan, RunOutcome,
    RunState, StartPlan, gpu,
};
use pack_skills::forms::Saved;
use proofs_host::program::{read, said, with};
use proofs_host::seats::Company;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::process::Output;

const PYTHON: [&str; 3] = ["python3", "-I", "-B"];
pub const ROWS: &str = "rows.jsonl";
pub const SETTINGS: &str = "settings.json";

pub struct Lab {
    pub c: Company,
    pub skill: Saved,
    rows: Vec<Value>,
}

pub struct Run {
    pub cut: Prepared,
    pub plan: StartPlan,
    pub ticket: Value,
    pub inputs: InputsSeen,
}

impl Run {
    pub fn stage(&self) -> PathBuf {
        PathBuf::from("train").join(self.inputs.spec.to_hex())
    }
}

pub fn destination(ticket: &Value) -> Destination {
    Destination::Ticket {
        ticket: read(&ticket["ticket"]),
        request: read(&ticket["target"]["request"]),
    }
}

impl Lab {
    pub fn load(skill: &str, files: &[(&str, &str)], lines: &str, powers: &str) -> Self {
        let c = Company::open(linked);
        c.ample();
        c.install("skills");
        c.install("train");
        let grant = format!(
            "memory.put_record skills.get train.prepare train.start train.pin_dispatch \
             train.inputs train.take train.read {powers}"
        );
        c.grant_of(&c.team.lead, grant.trim(), json!({}));
        fs::write(c.file("scope.json"), json!(c.scope()).to_string()).unwrap();
        let files: Vec<_> = files
            .iter()
            .map(|(path, text)| json!({"path": path, "bytes": text.as_bytes()}))
            .collect();
        let save = json!({"file":skill, "files":files, "protected":false, "shipped_by":null});
        let skill = read(&c.owner("skills.save", save));
        let rows = lines
            .lines()
            .map(|text| {
                let record = PutRecordInput {
                    kind: Name::new("memory.record"),
                    text: text.into(),
                    fields: Default::default(),
                    source: Source::Generated,
                    level: level::PRIVATE,
                    written_from: vec![],
                    origin: vec![],
                    occurred: None,
                };
                c.by(&c.team.lead, PUT_RECORD.as_str(), json!(record))
            })
            .collect();
        Self { c, skill, rows }
    }

    pub fn call<T: DeserializeOwned>(&self, verb: &str, args: Value) -> T {
        read(&self.c.by(&self.c.team.lead, verb, args))
    }

    pub fn cut(&self, holdout: Value) -> Prepared {
        self.call(
            "train.prepare",
            json!({
                "seat":{"Role":{"role":"chat"}}, "rows":self.rows,
                "held_out_permille":0, "order":"Input", "holdout":holdout,
            }),
        )
    }

    pub fn plan(
        &self,
        trainer: &[&str],
        settings: Vec<u8>,
        destination: Destination,
        harness: &str,
        result: &str,
    ) -> StartPlan {
        StartPlan {
            argv: PYTHON
                .into_iter()
                .chain(trainer.iter().copied())
                .map(str::to_owned)
                .collect(),
            settings,
            base: Base::Scratch,
            layout: Layout {
                nodes: 1,
                processes: 1,
                rows: ROWS.into(),
                settings: SETTINGS.into(),
                base: None,
            },
            resources: gpu::Request {
                threads: 1,
                memory_mib: 128,
                disk_mib: 64,
                ..Default::default()
            },
            placement: vec![self.c.scope().machine.to_hex()],
            destination,
            evaluation: ProbePlan {
                harness: harness.into(),
                settings: vec![],
                cases: vec![ProbeCase {
                    id: "probe-1".into(),
                    input: BlobHash([0x22; 32]),
                }],
            },
            writes: vec![(FileKind::Weights, result.into())],
        }
    }

    pub fn start(&self, cut: Prepared, made: Value, plan: StartPlan, extra: Value) -> Run {
        let start = json!({"run":cut.run, "skill":self.skill.skill, "program":null, "plan":plan});
        let started: RunOutcome = self.call("train.start", with(&start, extra));
        let RunState::Ticketed { workload, .. } = started.state else {
            panic!("expected a pending ticket: {started:?}");
        };
        let model = plan.base.pin().model;
        let model = if model.is_empty() { "scratch" } else { &model };
        let result = &plan.writes[0].1;
        let names = json!({
            "entry": plan.argv[PYTHON.len()],
            "inputs": [[ROWS,cut.training.hash.0], [SETTINGS,BlobHash::of(&plan.settings).0]],
            "model":model, "revision":self.skill.hash, "rule":plan.evaluation.harness,
            "verdict_file":result, "deliverable":result,
        });
        let mut ticket = with(&made, names);
        ticket["order"]["workload"] = json!(workload);
        let inputs: InputsSeen = self.call(
            "train.inputs",
            json!({
                "run":cut.run, "input":null, "range":{"from":0,"len":0}
            }),
        );
        let run = Run {
            cut,
            plan,
            ticket,
            inputs,
        };
        let stage = self.c.scope().mirror.join(run.stage());
        assert_eq!(
            said(self.stage(&run, &[])),
            format!("{}\n", stage.display())
        );
        run
    }

    pub fn stage(&self, run: &Run, flags: &[&str]) -> Output {
        let scope = self.c.file("scope.json");
        let id = run.cut.run.to_hex();
        let args = ["train-stage", &id, "--local-scope", scope.to_str().unwrap()];
        self.c.run_as(
            &self.c.team.lead,
            args.into_iter().chain(flags.iter().copied()),
        )
    }

    pub fn ended(&self, run: &Run) -> Result<(), String> {
        self.c.until("the end of the run", || {
            let taken: RunOutcome = self.call("train.take", json!({"run":run.cut.run}));
            match taken.state {
                RunState::KeptUnproved => Some(Ok(())),
                RunState::GivenUp { why } => Some(Err(why.as_str().into())),
                _ => None,
            }
        })
    }
}
