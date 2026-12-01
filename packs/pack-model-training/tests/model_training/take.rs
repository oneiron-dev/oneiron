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
    open_with_service(one_wrong_hash, false)
}

fn open_with_service(one_wrong_hash: bool, broken_timeline: bool) -> Vault {
    let (d, body) = connector(one_wrong_hash, broken_timeline);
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
    started_from(vault, rows)
}

fn started_from(vault: &mut Vault, rows: Vec<core_pack_api::rows::store::RowKey>) -> RunOutcome {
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

/// The owner's ruling of 30 Nov ("a model is not deleted for an erased row"): an erase of a row its set was cut from
/// takes that row's words and its part of the set, and the returned result stays, file by file.
#[test]
fn a_returned_result_stays_after_an_erase_of_a_row_its_set_was_cut_from() {
    let mut vault = open_with(false);
    let mut rows = notes(&mut vault, 11, "rows to train on");
    let marked = crate::harness::note(&mut vault, None, "okapi-violet-7713 is erased");
    rows.push(marked.clone());
    let run = started_from(&mut vault, rows);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::Returned);
    assert!(!vault.tables_holding(b"okapi-violet-7713").is_empty(), "the words stand before the erase");
    vault.reopen();
    vault.erase(&marked, home());
    assert!(vault.tables_holding(b"okapi-violet-7713").is_empty(), "no stored row holds the erased words");
    vault.reopen();
    let kinds_left: Vec<_> = vault.stored_rows().into_iter().map(|(_, row)| row.kind).collect();
    assert_eq!(kinds_left.iter().filter(|k| **k == kinds::SET).count(), 1, "the part cut from the erased row went");
    assert_eq!(kinds_left.iter().filter(|k| **k == kinds::RESULT).count(), connector::files().len(), "the result stays");
    vault.reopen();
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!(seen.row.state, RunState::Returned);
}

/// The run's data timeline is checked with the files (old `training_pack/timeline.rs`): a restart that names no reason
/// leaves a result that cannot say which mixture trained it.
#[test]
fn a_returned_timeline_whose_restart_names_no_reason_ends_the_run_in_train_custody_failed() {
    let mut vault = open_with_service(false, true);
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
}

/// Half of sentence 8: `train.start.outside` is a send, so a member's call of it asks and is held; nothing is
/// written before the Owner's word, and the run stays prepared. (The paying verb's hold, the other half, needs a
/// connector pack of a real service: none is designed.)
#[test]
fn a_members_start_outside_asks_as_a_send_and_the_run_stays_prepared_until_the_owners_word() {
    let mut vault = open_with(false);
    let member = vault.let_in("a member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person.0), None, &[verbs::PREPARE, verbs::START_OUTSIDE], core_grant::Reach::At(home()));
    let rows: Vec<_> = (0..12).map(|i| crate::harness::note(&mut vault, Some(member.key), &format!("a member's own words {i}"))).collect();
    // The Owner's own row "reversible work never asks": so a hold below is the send's, not the class's of all work.
    vault.never_ask_for_reversible_work();
    let prepare = pack_model_training::forms::PrepareArgs { seat: pack_model_training::forms::Seat::Role { role: "chat".into() }, rows, held_out_permille: 300 };
    let prepared: pack_model_training::forms::Prepared = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::PREPARE, &prepare, home()), &verbs::PREPARE).0);
    let args = StartOutsideArgs { run: prepared.run, base: base(), recipe: "lora-small".into(), filler: connector::PACK };
    let answer = vault.call_as(&member.key, verbs::START_OUTSIDE, &args, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "a member's send asks: {answer:?}");
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: prepared.run }, home());
    assert_eq!(seen.row.state, RunState::Prepared, "nothing is written before the Owner's word");
}
