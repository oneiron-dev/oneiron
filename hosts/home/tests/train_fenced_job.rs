//! A training run in the machine's fenced unit, from an agent lead's rows to the weight they give. The lead starts the
//! decision program the pack ships at a ticket of its own and lays out what the run pinned with `oneiron train-stage`;
//! its carrier places the order. The loops, the meter, the local scope and its journal are those of every job, and the
//! unit's stand-in runs the staged program on this machine's own CPU.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use host_home::linked::linked;
use pack_model_training::forms::skills::SKILL_FILE;
use pack_model_training::forms::{
    Base, BaseFileIn, BaseManifest, Destination, FileKind, FilePin, InputsSeen, Layout, Prepared,
    ProbeCase, ProbePlan, RunOutcome, RunSeen, RunState, SkillStart, StartPlan, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use pack_skills::forms::Saved;
use proofs_host::program::{read, said, with};
use proofs_host::seats::Company;
use proofs_host::shows;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// The program's file that the command starts, and one that only lies beside it.
const SCRIPT: &str = "scripts/train.py";
const COMPANION: &str = "examples/rows.jsonl";
/// The run's own files, as the command names them.
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "model.safetensors";

/// The lead's rows, one a line, in the order it trains on them. The other way round the first weight would be 0.5.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";

/// What the lead may do beside its own work: prepare, start and take its runs.
const TRAINS: &str = "memory.put_record skills.get train.prepare train.start train.pin_dispatch \
    train.inputs train.take train.read";

/// MUST PROVE: the weight a take keeps is the one the staged program computed from the lead's rows in their order,
/// under the one attempt of the lead's own ticket: from scratch, and from a base.
#[test]
fn train_fenced_job() {
    let lab = Lab::open();
    let first = lab.staged("from scratch", Base::Scratch);
    lab.a_starter_reads_an_input_by_its_range(&first);
    let weight = lab.trained(&first, "rows 2, rate 0.5, weight 0.0 -> 0.25\n");
    assert_eq!(number(&weight), 0.25);
    let second = lab.staged("on the first weight", lab.kept(&weight));
    let weight = lab.trained(&second, "rows 2, rate 0.5, weight 0.25 -> 0.3125\n");
    assert_eq!(number(&weight), 0.3125);
    assert_eq!(lab.c.line(), (0, 2), "a second for each run, and none held");
    lab.a_changed_stage_runs_nothing();
}

/// The company whose lead trains here, the decision skill as the Owner saved it, and the lead's rows.
struct Lab {
    c: Company,
    skill: Saved,
    rows: Vec<Value>,
}

/// A run of the lead's that waits for its ticket, its files laid out for the unit.
struct Run {
    id: Id,
    plan: StartPlan,
    /// The ticket for the run's order, not authorized yet.
    ticket: Value,
    /// Every file the run pinned, by name.
    files: Vec<FilePin>,
    /// The folder `train-stage` laid them out in, as the mirror names it.
    stage: PathBuf,
}

impl Lab {
    fn open() -> Lab {
        let c = Company::open(linked);
        c.ample();
        c.install("skills");
        c.install("train");
        c.grant_of(&c.team.lead, TRAINS, json!({}));
        c.unit.runs_entries();
        fs::write(c.file("scope.json"), json!(c.scope()).to_string()).unwrap();
        let files = [(SCRIPT, DECISION_PROGRAM), (COMPANION, LINES)]
            .map(|(path, text)| json!({"path": path, "bytes": text.as_bytes()}));
        let save =
            json!({"file": DECISION_SKILL, "files": files, "protected": false, "shipped_by": null});
        let skill = read(&c.owner("skills.save", save));
        let put = |line: &str| {
            let record = PutRecordInput {
                kind: Name::new("memory.record"),
                text: line.into(),
                fields: Default::default(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: Vec::new(),
                occurred: None,
            };
            c.by(&c.team.lead, PUT_RECORD.as_str(), json!(record))
        };
        let rows = LINES.lines().map(put).collect();
        Lab { c, skill, rows }
    }

    /// The lead cuts its rows, in their order and with none held out, starts the run at a ticket made for it, and lays
    /// out its files.
    fn staged(&self, label: &str, base: Base) -> Run {
        let Lab { c, skill, rows } = self;
        let lead = &c.team.lead;
        let cut = json!({
            "seat": {"Role": {"role": "chat"}},
            "rows": rows,
            "held_out_permille": 0,
            "order": "Input",
            "holdout": "None",
        });
        let cut: Prepared = read(&c.by(lead, "train.prepare", cut));
        let made = c.ticket(&c.team, label, 8_000, |_, _| ());
        let plan = plan(base, &made, c.scope().machine);
        let start = SkillStart {
            run: cut.run,
            skill: skill.skill,
            program: None,
            plan: plan.clone(),
        };
        let started: RunOutcome = read(&c.by(lead, "train.start", json!(start)));
        let RunState::Ticketed { workload, .. } = started.state else {
            panic!("the run waits for its ticket: {started:?}")
        };
        let (rows, settings) = (cut.training.hash, BlobHash::of(&plan.settings));
        let model = plan.base.pin().model;
        let model = if model.is_empty() { "scratch" } else { &model };
        let named = json!({
            "entry": SCRIPT,
            "inputs": [[ROWS, rows.0], [SETTINGS, settings.0]],
            "model": model,
            "revision": skill.hash,
            "rule": plan.evaluation.harness,
            "verdict_file": RESULT,
            "deliverable": RESULT,
        });
        let mut ticket = with(&made, named);
        ticket["order"]["workload"] = json!(workload);

        let whole = json!({"run": cut.run, "input": null, "range": {"from": 0, "len": 0}});
        let mut seen: InputsSeen = read(&c.by(lead, "train.inputs", whole));
        let mut files = vec![
            pin(SKILL_FILE, DECISION_SKILL.as_bytes()),
            pin(SCRIPT, DECISION_PROGRAM.as_bytes()),
            pin(COMPANION, LINES.as_bytes()),
            pin(ROWS, LINES.as_bytes()),
            pin(SETTINGS, &plan.settings),
        ];
        files.extend(plan.base.pin().files.into_iter().map(|file| FilePin {
            name: format!("base/{}", file.name),
            ..file
        }));
        files.sort();
        seen.manifest.sort();
        assert_eq!(seen.manifest, files);

        let run = Run {
            id: cut.run,
            plan,
            ticket,
            files,
            stage: Path::new("train").join(seen.spec.to_hex()),
        };
        // Laid out once, and then left as it stands.
        for _ in 0..2 {
            let stage = c.scope().mirror.join(&run.stage);
            assert_eq!(said(self.stages(&run)), format!("{}\n", stage.display()));
        }
        run
    }

    /// `oneiron train-stage` of the lead's, for this run.
    fn stages(&self, run: &Run) -> Output {
        let scope = self.c.file("scope.json").display().to_string();
        let words = ["train-stage", &run.id.to_hex(), "--local-scope", &scope];
        self.c.run_as(&self.c.team.lead, words)
    }

    /// One input is read by its name and a stretch of it: never past its end, and never by another lead.
    fn a_starter_reads_an_input_by_its_range(&self, run: &Run) {
        let c = &self.c;
        let ask = |input: &str, from: u64| {
            let range = json!({"from": from, "len": 14});
            json!({"run": run.id, "input": input, "range": range})
        };
        let second: InputsSeen = read(&c.by(&c.team.lead, "train.inputs", ask(ROWS, 14)));
        assert_eq!(second.bytes, LINES.as_bytes()[14..]);
        assert_eq!(second.manifest, [pin(ROWS, LINES.as_bytes())]);
        c.refused_each(
            &c.team.lead,
            json!([
                ["train.inputs", ask(ROWS, 15), "train.input_unreadable"],
                ["train.inputs", ask("held-out", 0), "train.input_unreadable"]
            ]),
        );
        c.grant_of(&c.rival.lead, "train.inputs", json!({}));
        let rival = c.refused(&c.rival.lead, "train.inputs", ask(ROWS, 0));
        assert_eq!(rival, "train.no_such_run");
    }

    /// The lead authorizes the run's ticket and its carrier places the order. The unit is shown what the run pinned and
    /// runs its command, which prints `words`; the lead takes the run: the file with the weight.
    fn trained(&self, run: &Run, words: &str) -> Vec<u8> {
        let (c, lead) = (&self.c, &self.c.team.lead);
        let order = c.order_of(&c.team, &run.ticket);
        let attempt = c.reach(&order, "Ended");
        let launch = c.unit.launches().pop().unwrap().request;
        let mounted = |file: &FilePin| {
            let path = run.stage.join("run").join(&file.name);
            (path, ContentHash(file.hash.0))
        };
        let inputs: Vec<_> = run.files.iter().map(mounted).collect();
        assert_eq!((launch.key, launch.inputs), (attempt, inputs));
        assert_eq!(launch.args, run.plan.argv);
        assert_eq!(launch.outputs, [Path::new(RESULT)]);
        assert_eq!(said(c.unit.ran(attempt).unwrap()), words);

        let named = json!({"run": run.id});
        c.until("the take", || {
            let taken: RunOutcome = read(&c.by(lead, "train.take", named.clone()));
            (taken.state == RunState::KeptUnproved).then_some(())
        });
        let seen: RunSeen = read(&c.by(lead, "train.read", named));
        let receipt = seen.row.receipt.unwrap();
        let of_it = json!(receipt.launch.order);
        assert_eq!(of_it, order, "the order of the lead's ticket");
        let told = receipt.take.evidence.unwrap();
        assert_eq!(told.succeeded, Some(1), "the attempt the files are of");
        shows!(c.read(&order), {"attempts": [[1, {"key": attempt, "phase": "Ended"}]]});
        let whole =
            json!({"order": order, "n": 1, "name": RESULT, "from": 0, "len": seen.files[0].bytes});
        let weight: Vec<u8> = read(&c.by(lead, "gpu.output.read", whole)["bytes"]);
        assert_eq!(seen.files, [pin(RESULT, &weight)]);
        weight
    }

    /// The Owner keeps a weight as a base that a run may start from.
    fn kept(&self, weight: &[u8]) -> Base {
        let (model, kind) = ("decision/first@1".to_string(), FileKind::Weights);
        let file = pin(RESULT, weight);
        let keep = BaseFileIn {
            model: model.clone(),
            kind,
            file: file.clone(),
            bytes: weight.to_vec(),
        };
        self.c.owner("train.base.keep_file", json!(keep));
        let files = vec![(kind, file)];
        let keep = json!(BaseManifest { model, files });
        Base::Content(read(&self.c.owner("train.base.keep", keep)))
    }

    /// Another row in the place of one the run pinned: the stage is not taken for the run's again, and its order ends
    /// with nothing launched and nothing spent.
    fn a_changed_stage_runs_nothing(&self) {
        let c = &self.c;
        let run = self.staged("a changed row", Base::Scratch);
        let rows = c.scope().mirror.join(&run.stage).join("run").join(ROWS);
        fs::remove_file(&rows).unwrap();
        fs::write(&rows, LINES.replace("\"y\":0", "\"y\":1")).unwrap();
        assert_eq!(self.stages(&run).status.code(), Some(1));
        let before = (c.unit.launches().len(), c.line());
        c.order_of(&c.team, &run.ticket);
        let named = json!({"run": run.id});
        let why = c.until("the end of the run", || {
            let taken = c.by(&c.team.lead, "train.take", named.clone());
            match read::<RunOutcome>(&taken).state {
                RunState::GivenUp { why } => Some(why),
                _ => None,
            }
        });
        assert_eq!(why.as_str(), "gpu.invalid_binding");
        assert_eq!((c.unit.launches().len(), c.line()), before);
    }
}

/// One pass of the decision program over the rows on this machine, at this ticket.
fn plan(base: Base, ticket: &Value, machine: Id) -> StartPlan {
    let folder = matches!(base, Base::Content(_)).then(|| "base".to_string());
    let from = folder.iter().map(|folder| format!("{folder}/{RESULT}"));
    let command = ["python3", "-I", "-B", SCRIPT, ROWS, SETTINGS, RESULT];
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash::of(b"{\"x\":0.8}"),
    };
    StartPlan {
        argv: command.map(String::from).into_iter().chain(from).collect(),
        settings: b"{\"rate\":0.5}\n".to_vec(),
        base,
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: ROWS.into(),
            settings: SETTINGS.into(),
            base: folder,
        },
        resources: gpu::Request {
            threads: 1,
            memory_mib: 128,
            disk_mib: 64,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        placement: vec![machine.to_hex()],
        destination: Destination::Ticket {
            ticket: read(&ticket["ticket"]),
            request: read(&ticket["target"]["request"]),
        },
        evaluation: ProbePlan {
            harness: "decision/paired@1".into(),
            settings: b"more than twice the noise".to_vec(),
            cases: vec![probe],
        },
        writes: vec![(FileKind::Weights, RESULT.into())],
    }
}

fn pin(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

/// The one number of a weight's file: its last four bytes.
fn number(weight: &[u8]) -> f32 {
    f32::from_le_bytes(*weight.last_chunk().expect("a weight"))
}
