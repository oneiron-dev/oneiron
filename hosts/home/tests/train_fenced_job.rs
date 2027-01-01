//! The lead stages the shipped decision program twice, first from scratch and then with its own weight.
#[path = "training_lab/mod.rs"]
mod training_lab;
use training_lab::{Lab, ROWS, Run, SETTINGS, destination};

use core_pack_api::{ContentHash, rows::store::BlobHash};
use pack_model_training::forms::skills::SKILL_FILE;
use pack_model_training::forms::{
    Base, BaseFileIn, BaseManifest, FileKind, FilePin, InputsSeen, RunSeen,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use proofs_host::program::{read, said};
use proofs_host::shows;
use serde_json::json;
use std::{fs, path::Path};
const SCRIPT: &str = "scripts/train.py";
const COMPANION: &str = "examples/rows.jsonl";
const RESULT: &str = "model.safetensors";

/// The lead's rows, one a line, in the order it trains on them. The other way round the first weight would be 0.5.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";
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

impl Lab {
    fn open() -> Self {
        let files = [(SCRIPT, DECISION_PROGRAM), (COMPANION, LINES)];
        let lab = Self::load(DECISION_SKILL, &files, LINES, "");
        lab.c.unit.runs_entries();
        lab
    }

    fn staged(&self, label: &str, base: Base) -> Run {
        let c = &self.c;
        let cut = self.cut(json!("None"));
        let made = c.ticket(&c.team, label, 8_000, |_, _| ());
        let args = [SCRIPT, ROWS, SETTINGS, RESULT];
        let mut plan = self.plan(
            &args,
            b"{\"rate\":0.5}\n".to_vec(),
            destination(&made),
            "decision/paired@1",
            RESULT,
        );
        if matches!(base, Base::Content(_)) {
            plan.argv.push(format!("base/{RESULT}"));
            plan.layout.base = Some("base".into());
        }
        plan.base = base;
        plan.evaluation.settings = b"more than twice the noise".to_vec();
        plan.evaluation.cases[0].input = BlobHash::of(br#"{"x":0.8}"#);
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

        let mut run = self.start(cut, made, plan, json!({}));
        run.inputs.manifest.sort();
        assert_eq!(run.inputs.manifest, files);
        // Restaging the same files is idempotent.
        let stage = c.scope().mirror.join(run.stage());
        assert_eq!(
            said(self.stage(&run, &[])),
            format!("{}\n", stage.display())
        );
        run
    }

    fn a_starter_reads_an_input_by_its_range(&self, run: &Run) {
        let c = &self.c;
        let ask = |input: &str, from: u64| {
            let range = json!({"from": from, "len": 14});
            json!({"run": run.cut.run, "input": input, "range": range})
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
            let path = run.stage().join("run").join(&file.name);
            (path, ContentHash(file.hash.0))
        };
        let inputs: Vec<_> = run.inputs.manifest.iter().map(mounted).collect();
        assert_eq!((launch.key, launch.inputs), (attempt, inputs));
        assert_eq!(launch.args, run.plan.argv);
        assert_eq!(launch.outputs, [Path::new(RESULT)]);
        assert_eq!(said(c.unit.ran(attempt).unwrap()), words);

        assert_eq!(self.ended(run), Ok(()));
        let seen: RunSeen = self.call("train.read", json!({"run":run.cut.run}));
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
        let rows = c.scope().mirror.join(run.stage()).join("run").join(ROWS);
        fs::remove_file(&rows).unwrap();
        fs::write(&rows, LINES.replace("\"y\":0", "\"y\":1")).unwrap();
        assert_eq!(self.stage(&run, &[]).status.code(), Some(1));
        let before = (c.unit.launches().len(), c.line());
        c.order_of(&c.team, &run.ticket);

        assert_eq!(self.ended(&run), Err("gpu.invalid_binding".into()));
        assert_eq!((c.unit.launches().len(), c.line()), before);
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
