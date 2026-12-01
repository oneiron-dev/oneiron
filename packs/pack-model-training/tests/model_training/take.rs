//! `train.take` through the port `train.compute`: every file is checked against its pin before it is kept. A part of
//! sentence 2 (the custody), on the outside path; the sentence itself waits for `gpu-jobs` (NOT PASSED).

use crate::connector::{self, connector};
use crate::harness::{home, notes, prepare};
use core_gate::types::CallAnswer;
use pack_model_training::forms::{CheckpointPin, FilePin, RunOutcome, RunRef, RunState, StartOutsideArgs};
use pack_model_training::{kinds, verbs, words};
use proofs_host::{Build, Vault};
use core_pack_api::rows::store::BlobHash;

fn open_with(one_wrong_hash: bool) -> Vault {
    let (d, body) = connector(one_wrong_hash);
    let build = Build::default().with_pack(pack_notes::declaration(), pack_notes::body()).with_pack(pack_model_training::declaration(), pack_model_training::body()).with_pack(d.clone(), body);
    let mut vault = Vault::open(build);
    vault.install(&pack_notes::declaration());
    vault.install(&pack_model_training::declaration());
    vault.install(&d);
    vault
}

fn base() -> CheckpointPin {
    let bytes = b"a base model";
    CheckpointPin { model: "base/small@1".into(), files: vec![FilePin { name: "model.safetensors".into(), bytes: bytes.len() as u64, hash: BlobHash::of(bytes) }] }
}

fn started(vault: &mut Vault) -> RunOutcome {
    let rows = notes(vault, 12, "rows to train on");
    let cut = prepare(vault, rows);
    let args = StartOutsideArgs { run: cut.run, base: base(), recipe: "lora-small".into(), filler: connector::PACK };
    let answer = vault.owner_answer(verbs::START_OUTSIDE, &args, home());
    let bytes = match answer {
        CallAnswer::Done { output, .. } => output,
        other => {
            vault.done_or_confirmed(other, &verbs::START_OUTSIDE);
            return RunOutcome { run: cut.run, state: RunState::SentOut { key: cut.run } };
        }
    };
    proofs_host::decode(&bytes)
}

#[test]
fn a_run_whose_every_returned_file_matches_its_pin_is_returned_with_one_result_row_per_file() {
    let mut vault = open_with(false);
    let run = started(&mut vault);
    assert_eq!(run.state, RunState::SentOut { key: run.run });
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::Returned);
    let again: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(again.state, RunState::Returned, "a second take changes nothing");
    let results = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count();
    assert_eq!(results, connector::files().len());
}

#[test]
fn a_returned_file_with_one_wrong_hash_ends_the_run_in_train_custody_failed_and_keeps_nothing() {
    let mut vault = open_with(true);
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
    let results = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count();
    assert_eq!(results, 0, "no file of a failed custody is kept");
}
