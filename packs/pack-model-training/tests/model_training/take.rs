//! `train.take` through the port `train.compute`: every file is checked against its pin before it is kept. A part of
//! sentence 2 (the custody), on the outside path; the sentence itself waits for `gpu-jobs` (NOT PASSED).

use crate::connector::{self, Faults, connector};
use crate::harness::{home, notes, prepare};
use core_gate::types::CallAnswer;
use pack_model_training::forms::{RunOutcome, RunRef, RunState, StartOutsideArgs};
use pack_model_training::{verbs, words};
use proofs_host::{Build, Vault};

/// A vault with the stand-in service and the count of train calls that reached it.
pub(crate) fn open_with_service(faults: Faults) -> (Vault, std::sync::Arc<std::sync::atomic::AtomicU32>) {
    let (d, body) = connector(faults);
    let trains = body.trains.clone();
    (vault_with(d, body), trains)
}

/// A vault with this stand-in service installed beside both packs.
fn vault_with(d: core_pack_api::Declaration, body: connector::Connector) -> Vault {
    let build = Build::default()
        .with_pack(proofs_test_client::declaration(), proofs_test_client::body())
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(pack_model_training::declaration(), pack_model_training::body())
        .with_pack(d.clone(), body);
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_gpu_jobs::declaration());
    vault.install(&pack_model_training::declaration());
    vault.install(&d);
    crate::harness::confirm_rights(&mut vault);
    vault
}


/// The files the stand-in service's recipe writes (`connector::files`), by kind.
pub(crate) fn service_writes() -> Vec<(pack_model_training::forms::FileKind, String)> {
    use pack_model_training::forms::FileKind;
    vec![(FileKind::Weights, "model.safetensors".into()), (FileKind::Tokenizer, "tokenizer.json".into())]
}

/// The pack's own probes of a run: the harness, its settings, and each probe by its id and the hash of its input.
pub(crate) fn probes() -> pack_model_training::forms::ProbePlan {
    let case = pack_model_training::forms::ProbeCase { id: "probe-1".into(), input: core_pack_api::rows::store::BlobHash::of(b"the probe's tokens") };
    pack_model_training::forms::ProbePlan { harness: "harness/eval@7".into(), settings: b"temperature=0".to_vec(), cases: vec![case] }
}

fn started(vault: &mut Vault) -> RunOutcome {
    let rows = notes(vault, 12, "rows to train on");
    started_from(vault, rows)
}

fn started_from(vault: &mut Vault, rows: Vec<core_pack_api::rows::store::RowKey>) -> RunOutcome {
    let cut = prepare(vault, rows);
    let args = StartOutsideArgs { run: cut.run, base: crate::base::kept_base(vault), recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    let answer = vault.owner_answer(verbs::START_OUTSIDE, &args, home());
    if let CallAnswer::Done { output, .. } = answer {
        return proofs_host::decode(&output);
    }
    // Held for the Owner's word: confirmed, then the committed state is read back, never assumed.
    vault.done_or_confirmed(answer, &verbs::START_OUTSIDE);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    RunOutcome { run: cut.run, state: seen.row.state }
}

/// The run's data timeline is checked with the files (old `training_pack/timeline.rs`): a restart that names no reason
/// leaves a result that cannot say which mixture trained it.
#[test]
fn a_returned_timeline_whose_restart_names_no_reason_ends_the_run_in_train_custody_failed() {
    let (mut vault, _) = open_with_service(Faults { broken_timeline: true, ..Faults::default() });
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
}
