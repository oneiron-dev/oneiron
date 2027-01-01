use crate::{
    laboratory::id,
    seats::{Job, Seats},
};
use core_gate::types::CallAnswer;
use core_pack_api::{base::fingerprint::Id, rows::scope::Moment};
use pack_gpu_jobs::{forms::*, verbs};
use proofs_host::{decode, done};

/// What the machine saw of attempt one, which ended so and left these files.
pub fn measured(
    s: &mut Seats,
    job: &Job,
    order: Id,
    end: End,
    files: &[(&str, &[u8])],
) -> EndEvidence {
    let seen = s.seen(order);
    let (placed, start) = (&seen.placements[0].1, seen.attempts[0].1.started_at);
    let outputs = s
        .scope
        .ended(placed.machine, placed.key, end.clone(), files);
    EndEvidence {
        attempt: AttemptRef { order, n: 1 },
        key: placed.key,
        machine: placed.machine,
        devices: placed.devices.clone(),
        start,
        empty: Moment(start.0 + end.occupied_ms),
        end,
        evidence: id("what the machine measured"),
        evaluated_model: job.ticket.model.clone(),
        worker_model: None,
        outputs,
        charge: None,
    }
}

pub fn observed(s: &mut Seats, evidence: &EndEvidence) -> Cost {
    let answer = s.machine(verbs::RESULT_OBSERVE, evidence);
    decode(&done(answer, &verbs::RESULT_OBSERVE).0)
}

pub fn finish(s: &mut Seats, order: Id, last: Option<u16>, verdict: &str) -> CallAnswer {
    let verdict = verdict.into();
    s.machine(
        verbs::RESULT_FINISH,
        &Finish {
            order,
            last,
            verdict,
        },
    )
}

pub fn finished(s: &mut Seats, order: Id, last: Option<u16>, verdict: &str) -> ResultRecord {
    decode(&done(finish(s, order, last, verdict), &verbs::RESULT_FINISH).0)
}
