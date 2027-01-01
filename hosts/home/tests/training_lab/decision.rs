//! A one-weight decision. The first four examples calibrate both models to 3:1.
//! On the twelve held out the export gains eight, loses one and agrees on three.
use super::trainer_scope::Finish;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::BlobHash;
use pack_model_training::forms::{
    AnswerText, Answers, Base, BaseFileIn, CheckpointPin, Destination, FileKind, FilePin, Layout,
    Margin, Metric, ProbeCase, ProbePlan, SkillStart, StartPlan, TestArgs, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use pack_skills::forms::{FilePart, SaveArgs, Saved};
use proofs_host::models::decision_worker::{NO, YES};
use std::ops::Range;

const SCRIPT: &str = "scripts/train.py";
pub const RESULT: &str = "model.safetensors";
pub const EXPORT: &str = "model.gguf";
pub const PROBE: &str = r#"{"x":0.8}"#;
pub const HELD_OUT: Range<u32> = 4..16;
pub const BASE: f32 = 0.25;
pub const TRAINED: f32 = 1.00390625;
pub const EXPORTED: f32 = 1.0;

pub fn examples() -> impl Iterator<Item = (f32, bool)> {
    [
        (3, 0.25, false),
        (1, 0.25, true),
        (8, 0.75, true),
        (1, 0.75, false),
        (3, 0.25, false),
    ]
    .into_iter()
    .flat_map(|(count, x, y)| std::iter::repeat_n((x, y), count))
}

pub fn records() -> impl Iterator<Item = String> {
    examples().enumerate().map(|(of, (x, yes))| {
        let y = u8::from(yes);
        format!(r#"{{"x":{x},"y":{y},"of":{of}}}"#)
    })
}

/// The decision worker takes the weight from the last four bytes.
pub fn file(weight: f32) -> Vec<u8> {
    [b"one weight: ".as_slice(), &weight.to_le_bytes()].concat()
}

pub fn pin(name: &str, weight: f32) -> FilePin {
    let bytes = file(weight);
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(&bytes),
    }
}

pub fn base() -> BaseFileIn {
    BaseFileIn {
        model: "decision/first@1".into(),
        kind: FileKind::Weights,
        file: pin(RESULT, BASE),
        bytes: file(BASE),
    }
}

pub fn skill() -> SaveArgs {
    SaveArgs {
        file: DECISION_SKILL.into(),
        files: vec![FilePart {
            path: SCRIPT.into(),
            bytes: DECISION_PROGRAM.into(),
        }],
        ..SaveArgs::default()
    }
}

pub fn evaluation() -> ProbePlan {
    ProbePlan {
        harness: "decision/paired@1".into(),
        settings: b"more than twice the noise".to_vec(),
        cases: vec![ProbeCase {
            id: "probe-1".into(),
            input: BlobHash::of(PROBE.as_bytes()),
        }],
    }
}

pub fn start(run: Id, saved: Saved, base: CheckpointPin) -> SkillStart {
    let command = ["python3", "-I", "-B", SCRIPT, "rows.jsonl", "settings.json"];
    let files = [RESULT, "base/model.safetensors"];
    let plan = StartPlan {
        argv: command.into_iter().chain(files).map(String::from).collect(),
        settings: b"{\"rate\": 0.5}\n".to_vec(),
        base: Base::Content(base),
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
            ..gpu::Request::default()
        },
        placement: vec![],
        destination: Destination::Here,
        evaluation: evaluation(),
        writes: vec![
            (FileKind::Weights, RESULT.into()),
            (FileKind::Weights, EXPORT.into()),
        ],
    };
    SkillStart {
        run,
        skill: saved.skill,
        program: None,
        plan,
    }
}

pub fn finish(key: Id) -> Finish {
    Finish {
        key,
        outputs: vec![
            (RESULT.into(), file(TRAINED)),
            (EXPORT.into(), file(EXPORTED)),
        ],
    }
}

pub fn comparison(
    run: Id,
    campaign: Option<Id>,
    metric: Metric,
    margin: Option<Margin>,
) -> TestArgs {
    let [no, yes] = [NO, YES].map(|(text, token)| AnswerText {
        text: text.into(),
        token,
    });
    TestArgs {
        run,
        campaign,
        incumbent: None,
        metric,
        margin,
        answers: Answers { no, yes },
        probes: vec![PROBE.into()],
    }
}
