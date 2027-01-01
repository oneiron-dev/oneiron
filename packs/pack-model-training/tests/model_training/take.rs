use crate::connector::{self, Reply, connector};
use crate::harness::{self, home, notes, prepare};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use pack_model_training::forms::CheckpointPin;
use pack_model_training::forms::{RunOutcome, RunRef, RunState, StartOutsideArgs};
use pack_model_training::{verbs, words};
use proofs_host::Vault;

pub(crate) fn open_with_service(reply: Reply) -> (Vault, connector::Requests) {
    let (d, body) = connector(reply);
    let trains = body.trains.clone();
    let mut vault = harness::installed(harness::training().with_pack(d, body));
    harness::confirm_rights(&mut vault);
    (vault, trains)
}

pub(crate) fn service_writes() -> Vec<(pack_model_training::forms::FileKind, String)> {
    use pack_model_training::forms::FileKind;
    vec![(FileKind::Weights, "model.safetensors".into()), (FileKind::Tokenizer, "tokenizer.json".into())]
}

pub(crate) fn probes() -> pack_model_training::forms::ProbePlan {
    let case = pack_model_training::forms::ProbeCase {
        id: "probe-1".into(),
        input: core_pack_api::rows::store::BlobHash::of(b"the probe's tokens"),
    };
    pack_model_training::forms::ProbePlan {
        harness: "harness/eval@7".into(),
        settings: b"temperature=0".to_vec(),
        cases: vec![case],
    }
}

pub fn outside(run: Id, base: &CheckpointPin) -> StartOutsideArgs {
    StartOutsideArgs {
        run,
        base: base.clone(),
        recipe: "lora-small".into(),
        filler: connector::PACK,
        probes: probes(),
        writes: service_writes(),
    }
}

fn started(vault: &mut Vault) -> RunOutcome {
    let rows = notes(vault, 12, "rows to train on");
    let cut = prepare(vault, rows);
    let args = outside(cut.run, &crate::base::kept_base(vault));
    let answer = vault.owner_answer(verbs::START_OUTSIDE, &args, home());
    if let CallAnswer::Done { output, .. } = answer {
        return proofs_host::decode(&output);
    }
    // Held for the Owner's word: confirmed, then the committed state is read back, never assumed.
    vault.done_or_confirmed(answer, &verbs::START_OUTSIDE);
    let seen: pack_model_training::forms::RunSeen =
        vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    RunOutcome { run: cut.run, state: seen.row.state }
}

#[test]
fn a_returned_timeline_whose_restart_names_no_reason_ends_the_run_in_train_custody_failed() {
    let (mut vault, _) = open_with_service(Reply::MissingReason);
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
}
