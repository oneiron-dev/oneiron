//! A lead of a [`Company`] that trains a model on rows of its own: a run started by a skill at a ticket the lead makes
//! for it, its files laid out by `oneiron train-stage`, its order placed by the carrier, the staged program really run
//! by the unit's stand-in, and the run taken.
//!
//! ```text
//! let lab = Trainer::of(Company::with_cards(linked), SKILL, PROGRAM);
//! let ran = lab.runs("on a card", json!({"devices": [claim]}));
//! let seen = lab.taken(&ran);
//! ```

use super::Company;
use crate::program::{read, said, with};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use serde_json::{Value, json};

/// The program's file that the command starts, and the run's own files as the command names them.
const SCRIPT: &str = "scripts/train.py";
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "model.safetensors";

const ONE_PASS: &[u8] = b"{\"rate\":0.5}\n";
const HARNESS: &str = "decision/paired@1";

/// The lead's rows.
const LINES: [&str; 2] = [r#"{"x":1,"y":1}"#, r#"{"x":1,"y":0}"#];

/// What the lead may do beside its own work: prepare, start and take its runs.
const TRAINS: &str = "memory.put_record skills.get train.prepare train.start train.pin_dispatch \
    train.inputs train.take train.read";

/// The company whose lead trains, the skill as the Owner saved it, and the lead's rows.
pub struct Trainer {
    pub c: Company,
    skill: Value,
    rows: Vec<Value>,
}

/// A run whose unit has ended, and the attempt that unit ran for.
pub struct Ran {
    pub run: Id,
    pub attempt: Id,
}

impl Trainer {
    /// `skill` is the skill's own text, and `program` the file that its runs start.
    pub fn of(c: Company, skill: &str, program: &str) -> Trainer {
        c.ample();
        c.install("skills");
        c.install("train");
        c.grant_of(&c.team.lead, TRAINS, json!({}));
        c.unit.runs_entries();
        std::fs::write(c.file("scope.json"), json!(c.scope()).to_string())
            .expect("the file of the scope");
        let files = json!([{"path": SCRIPT, "bytes": program.as_bytes()}]);
        let save = json!({"file": skill, "files": files, "protected": false, "shipped_by": null});
        let skill = c.owner("skills.save", save);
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
        let rows = LINES.map(put).into();
        Trainer { c, skill, rows }
    }

    /// A run of the lead's, `asks` put over what it asks of its machine, from its cut to the end of its unit.
    pub fn runs(&self, label: &str, asks: Value) -> Ran {
        let Trainer { c, skill, rows } = self;
        let lead = &c.team.lead;
        let cut = json!({
            "seat": {"Role": {"role": "chat"}}, "rows": rows, "held_out_permille": 0,
            "order": "Input", "holdout": "None",
        });
        let cut = c.by(lead, "train.prepare", cut);
        let made = c.ticket(&c.team, label, 8_000, |_, _| ());
        let least = json!({
            "threads": 1, "memory_mib": 128, "disk_mib": 64, "devices": [], "tools": [],
            "whole_machine": false,
        });
        let plan = json!({
            "argv": ["python3", "-I", "-B", SCRIPT, ROWS, SETTINGS, RESULT],
            "settings": ONE_PASS,
            "base": "Scratch",
            "layout": {
                "nodes": 1, "processes": 1, "rows": ROWS, "settings": SETTINGS, "base": null,
            },
            "resources": with(&least, asks),
            "placement": [c.scope().machine.to_hex()],
            "destination": {
                "Ticket": {"ticket": made["ticket"], "request": made["target"]["request"]},
            },
            "evaluation": {
                "harness": HARNESS, "settings": b"more than twice the noise",
                "cases": [{"id": "probe-1", "input": BlobHash::of(b"{\"x\":0.8}")}],
            },
            "writes": [["Weights", RESULT]],
        });
        let start = json!({
            "run": cut["run"], "skill": skill["skill"], "program": null, "plan": plan,
        });
        let mut started = c.by(lead, "train.start", start);
        let named = json!({
            "entry": SCRIPT,
            "inputs": [[ROWS, cut["training"]["hash"]], [SETTINGS, BlobHash::of(ONE_PASS)]],
            "model": "scratch",
            "revision": skill["hash"],
            "rule": HARNESS,
            "verdict_file": RESULT,
            "deliverable": RESULT,
        });
        let mut ticket = with(&made, named);
        ticket["order"]["workload"] = started["state"]["Ticketed"]["workload"].take();

        let (run, scope): (Id, _) = (read(&cut["run"]), c.file("scope.json"));
        let stages = ["train-stage", &run.to_hex(), "--local-scope"].map(String::from);
        let stages = stages.into_iter().chain([scope.display().to_string()]);
        said(c.run_as(lead, stages));
        let order = c.order_of(&c.team, &ticket);
        let attempt = c.reach(&order, "Ended");
        Ran { run, attempt }
    }

    /// The run as its starter reads it once it is taken.
    pub fn taken(&self, ran: &Ran) -> Value {
        let (c, lead, named) = (&self.c, &self.c.team.lead, json!({"run": ran.run}));
        c.until("the take", || {
            let taken = c.by(lead, "train.take", named.clone());
            (taken["state"] == "KeptUnproved").then_some(())
        });
        c.by(lead, "train.read", named)
    }
}
