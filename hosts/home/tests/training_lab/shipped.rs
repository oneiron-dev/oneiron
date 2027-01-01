//! The shipped decision skill and its ticket for the two-row training example.
use super::training_lab::{Lab, ROWS, SETTINGS, destination};
use core_pack_api::rows::store::BlobHash;
use pack_model_training::forms::{FilePin, Prepared, StartPlan};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use serde_json::{Value, json};

pub(super) const SCRIPT: &str = "scripts/train.py";
pub(super) const COMPANION: &str = "examples/rows.jsonl";
pub(super) const RESULT: &str = "model.safetensors";

// Reversing the rows would make the first weight 0.5.
pub(super) const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";

impl Lab {
    pub(super) fn decision() -> Self {
        let files = [(SCRIPT, DECISION_PROGRAM), (COMPANION, LINES)];
        Self::load(DECISION_SKILL, &files, LINES, "")
    }

    pub(super) fn decision_ticket(&self, label: &str) -> (Prepared, Value, StartPlan) {
        let cut = self.cut(json!("None"));
        let made = self.c.ticket(&self.c.team, label, 8_000, |_, _| ());
        let mut plan = self.plan(
            &[SCRIPT, ROWS, SETTINGS, RESULT],
            b"{\"rate\":0.5}\n".to_vec(),
            destination(&made),
            "decision/paired@1",
            RESULT,
        );
        plan.evaluation.settings = b"more than twice the noise".to_vec();
        (cut, made, plan)
    }
}

pub(super) fn pin(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}
