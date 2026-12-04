//! `train.take` through the port `train.compute`: every file is checked against its pin before it is kept. A part of
//! sentence 2 (the custody), on the outside path; the sentence itself waits for `gpu-jobs` (NOT PASSED).

use crate::connector::{self, Faults, connector};
use crate::harness::{home, notes, prepare};
use core_gate::types::CallAnswer;
use pack_model_training::forms::{RunOutcome, RunRef, RunState, StartOutsideArgs};
use pack_model_training::{kinds, verbs, words};
use proofs_host::{Build, Vault};

fn open_with(one_wrong_hash: bool) -> Vault {
    open_with_service(Faults { one_wrong_hash, ..Faults::default() }).0
}

/// A vault with the stand-in service and the count of train calls that reached it.
pub(crate) fn open_with_service(faults: Faults) -> (Vault, std::sync::Arc<std::sync::atomic::AtomicU32>) {
    let (d, body) = connector(faults);
    let trains = body.trains.clone();
    (vault_with(d, body), trains)
}

/// A vault with this stand-in service installed beside both packs.
fn vault_with(d: core_pack_api::Declaration, body: connector::Connector) -> Vault {
    let build = Build::default().with_pack(proofs_test_client::declaration(), proofs_test_client::body()).with_pack(pack_model_training::declaration(), pack_model_training::body()).with_pack(d.clone(), body);
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_model_training::declaration());
    vault.install(&d);
    vault
}

pub(crate) use crate::base::base;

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

#[test]
fn a_run_whose_every_returned_file_matches_its_pin_is_returned_with_one_result_row_per_file() {
    let mut vault = open_with(false);
    let run = started(&mut vault);
    assert_eq!(run.state, RunState::SentOut { key: run.run });
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved, "the files are kept; the pinned probes are not replayed by the pack's own check: never Returned");
    let again: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(again.state, RunState::KeptUnproved, "a second take changes nothing");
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
    assert_eq!(taken.state, RunState::KeptUnproved);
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
    assert_eq!(seen.row.state, RunState::KeptUnproved);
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

/// Half of sentence 8: `train.start.outside` is a send, so a member's call of it asks and is held; nothing is
/// written before the Owner's word, and the run stays prepared. (The paying verb's hold, the other half, needs a
/// connector pack of a real service: none is designed.)
#[test]
fn a_members_start_outside_asks_as_a_send_and_the_run_stays_prepared_until_the_owners_word() {
    let (mut vault, trains) = open_with_service(Faults::default());
    let member = vault.let_in("a member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person.0), None, &[verbs::PREPARE, verbs::START_OUTSIDE], core_grant::Reach::At(home()));
    let rows: Vec<_> = (0..12).map(|i| crate::harness::note(&mut vault, Some(member.key), &format!("a member's own words {i}"))).collect();
    // The Owner's own row "reversible work never asks": so a hold below is the send's, not the class's of all work.
    vault.never_ask_for_reversible_work();
    let prepare = pack_model_training::forms::PrepareArgs { seat: pack_model_training::forms::Seat::Role { role: "chat".into() }, rows, held_out_permille: 300 };
    let prepared: pack_model_training::forms::Prepared = proofs_host::decode(&proofs_host::done(vault.call_as(&member.key, verbs::PREPARE, &prepare, home()), &verbs::PREPARE).0);
    let args = StartOutsideArgs { run: prepared.run, base: crate::base::kept_base(&mut vault), recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    let answer = vault.call_as(&member.key, verbs::START_OUTSIDE, &args, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "a member's send asks: {answer:?}");
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: prepared.run }, home());
    assert_eq!(seen.row.state, RunState::Prepared, "nothing is written before the Owner's word");
    assert_eq!(trains.load(std::sync::atomic::Ordering::SeqCst), 0, "nothing reached the service before the Owner's word");
}

/// Ruling 1 (old `connector.rs` lines 231 to 269 and 303): a service that cannot tell whether it holds the run leaves
/// the run pinned as sent; no second start sends it again, by any filler; a take looks it up and takes it.
#[test]
fn a_service_that_cannot_tell_leaves_the_run_sent_unconfirmed_and_no_second_start_sends_it_again() {
    let (mut vault, trains) = open_with_service(Faults { cannot_tell_on_train: true, ..Faults::default() });
    let run = started(&mut vault);
    assert_eq!(run.state, RunState::SentUnconfirmed { key: run.run });
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!((seen.row.state, seen.row.runs_on), (RunState::SentUnconfirmed { key: run.run }, pack_model_training::forms::RunsOn::Outside { filler: connector::PACK }), "the stored row pins the binding");
    let again = StartOutsideArgs { run: run.run, base: base(), recipe: "another recipe".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::START_OUTSIDE, &again, home())).word, words::WRONG_STATE);
    assert_eq!(trains.load(std::sync::atomic::Ordering::SeqCst), 1, "the service was asked to train once");
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved, "the take looked the run up by its key");
}

/// Ruling 1: the port has no stop, so a cancel of a run sent out is refused by its word and the row stays as it was.
#[test]
fn a_cancel_of_a_run_sent_out_is_refused_as_not_stoppable_and_the_run_stays_sent_out() {
    let mut vault = open_with(false);
    let run = started(&mut vault);
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::CANCEL, &RunRef { run: run.run }, home())).word, words::OUTSIDE_NOT_STOPPABLE);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!(seen.row.state, RunState::SentOut { key: run.run });
}

/// Ruling 5: a discard of a returned run takes its result rows and the large bytes of its files with the run.
#[test]
fn a_returned_run_discarded_leaves_no_result_row_and_no_large_bytes_of_its_files() {
    let mut vault = open_with(false);
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::KeptUnproved);
    assert!(!vault.large_bytes_holding(b"weights of a small model").is_empty(), "the file's bytes stand before");
    vault.reopen();
    let discarded: RunOutcome = vault.owner(verbs::DISCARD, &RunRef { run: run.run }, home());
    assert_eq!(discarded.state, RunState::Discarded);
    let left: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| [kinds::RUN, kinds::SET, kinds::RESULT, kinds::SCORE].contains(&row.kind)).map(|(_, row)| row.kind).collect();
    assert!(left.is_empty(), "no row of the run stays: {left:?}");
    assert!(vault.large_bytes_holding(b"weights of a small model").is_empty(), "no large bytes of a returned file stay");
    assert!(vault.large_bytes_holding(b"rows to train on").is_empty(), "no large bytes of a part stay");
}

/// Rule 5: a fetch that answers more than the stretch asked is refused by its ceiling's name, and nothing is kept.
#[test]
fn a_fetch_answering_more_than_its_stretch_is_refused_train_too_large() {
    let (mut vault, _) = open_with_service(Faults { reply_past_stretch: true, ..Faults::default() });
    let run = started(&mut vault);
    let refusal = proofs_host::refused(vault.owner_answer(verbs::TAKE, &RunRef { run: run.run }, home()));
    assert_eq!(refusal.word, words::TOO_LARGE);
    assert!(refusal.why.contains("FETCH_STRETCH"), "{}", refusal.why);
    assert_eq!(vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count(), 0);
}

/// Rule 5: a pinned length past the ceiling (the largest there is: no overflow) is refused before any fetch.
#[test]
fn a_pinned_length_past_the_ceiling_is_refused_before_any_fetch_by_the_ceilings_name() {
    let (d, body) = connector(Faults { length_past_ceiling: true, ..Faults::default() });
    let fetches = body.fetches.clone();
    let mut vault = vault_with(d, body);
    let run = started(&mut vault);
    let refusal = proofs_host::refused(vault.owner_answer(verbs::TAKE, &RunRef { run: run.run }, home()));
    assert_eq!(refusal.word, words::TOO_LARGE);
    assert!(refusal.why.contains("FILE_BYTES_MAX"), "{}", refusal.why);
    assert_eq!(fetches.load(std::sync::atomic::Ordering::SeqCst), 0, "no fetch ran");
}

/// Old `training_pack/custody/stream.rs` lines 100 to 122: the manifest is validated before the first byte is
/// fetched; a manifest that names a file twice fails the custody and no fetch runs.
#[test]
fn a_manifest_naming_a_file_twice_fails_the_custody_before_any_fetch() {
    let (d, body) = connector(Faults { duplicate_file: true, ..Faults::default() });
    let fetches = body.fetches.clone();
    let mut vault = vault_with(d, body);
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
    assert_eq!(fetches.load(std::sync::atomic::Ordering::SeqCst), 0, "no fetch ran");
}

/// Ruling 1: a start reads its parts in the same act; after an erase of a row the set was cut from, its part is gone
/// and the start is refused by `train.part_gone`: the stored hash alone admits nothing.
#[test]
fn a_start_after_an_erase_of_a_cut_row_is_refused_train_part_gone_and_nothing_is_sent() {
    let (mut vault, trains) = open_with_service(Faults::default());
    let mut rows = notes(&mut vault, 11, "rows to train on");
    let marked = crate::harness::note(&mut vault, None, "lynx-amber-2290 is erased");
    rows.push(marked.clone());
    let cut = prepare(&mut vault, rows);
    vault.erase(&marked, home());
    vault.reopen();
    let args = StartOutsideArgs { run: cut.run, base: base(), recipe: "lora-small".into(), filler: connector::PACK, probes: crate::take::probes(), writes: crate::take::service_writes() };
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::START_OUTSIDE, &args, home())).word, words::PART_GONE);
    assert_eq!(trains.load(std::sync::atomic::Ordering::SeqCst), 0, "nothing reached the service");
}

/// A run the service ended without a result is written `GivenUp` with the service's word from that answer, and a later
/// take changes nothing: it no longer stays sent out for ever.
#[test]
fn a_run_the_service_ended_without_a_result_is_written_given_up_with_its_word() {
    let (mut vault, _) = open_with_service(Faults { failed_on_poll: true, ..Faults::default() });
    let run = started(&mut vault);
    let given_up = RunState::GivenUp { why: core_pack_api::base::register::Name::new("trainshop.out_of_memory") };
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, given_up);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!(seen.row.state, given_up, "the stored row says so");
}

/// The lead's group C, line 6 (old `connector.rs` lines 126 to 173): an end is taken only for THIS run and spec, and
/// a probe whose argmax flipped between the checkpoint and its export fails the custody; nothing is kept.
#[test]
fn a_flipped_probe_or_an_end_for_another_spec_fails_the_custody_and_keeps_nothing() {
    for faults in [Faults { flipped_probe: true, ..Faults::default() }, Faults { other_spec: true, ..Faults::default() }] {
        let (mut vault, _) = open_with_service(faults);
        let run = started(&mut vault);
        let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
        assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
        assert_eq!(vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count(), 0);
    }
}

/// The lead's group D, line 7: an archived part is not a gone part (it is hidden from a read and keeps its bytes):
/// a discard takes it too, and the run's row goes only once both parts are gone.
#[test]
fn a_discard_takes_a_part_the_owner_archived_and_leaves_no_byte_of_it() {
    let mut vault = open_with(false);
    let rows = notes(&mut vault, 12, "rows to train on");
    let cut = prepare(&mut vault, rows);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: cut.run }, home());
    let part = core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(seen.row.sets[0]));
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&part).expect("encodes"), ..core_pack_api::ActInput::default() };
    let archive = core_gate::core_body::part_a::memory::ARCHIVE;
    let answer = vault.owner_frame(archive.clone(), frame, home());
    vault.done_or_confirmed(answer, &archive);
    assert!(!vault.large_bytes_holding(b"rows to train on").is_empty(), "the archived part keeps its bytes");
    vault.reopen();
    let discarded: RunOutcome = vault.owner(verbs::DISCARD, &RunRef { run: cut.run }, home());
    assert_eq!(discarded.state, RunState::Discarded);
    assert!(vault.large_bytes_holding(b"rows to train on").is_empty(), "no byte of either part stays");
    let left = vault.stored_rows().into_iter().filter(|(_, row)| [kinds::RUN, kinds::SET].contains(&row.kind)).count();
    assert_eq!(left, 0, "no row of the run or its set stays");
}

/// Old `training_pack/custody/stream.rs` lines 49 to 87: a stretch is read whole, short only at the file's end; a
/// service that answers one byte at a time before the end fails the custody.
#[test]
fn a_fetch_answering_short_before_the_files_end_fails_the_custody() {
    let (mut vault, _) = open_with_service(Faults { one_byte_stretches: true, ..Faults::default() });
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
}

/// Every run has an exit: a run whose service cannot tell (sent unconfirmed) is given up by the Owner, and discarded.
#[test]
fn a_run_sent_out_that_cannot_be_settled_is_given_up_by_the_owner_and_then_discarded() {
    let (mut vault, _) = open_with_service(Faults { cannot_tell_on_train: true, ..Faults::default() });
    let run = started(&mut vault);
    assert_eq!(run.state, RunState::SentUnconfirmed { key: run.run });
    let answer = vault.owner_answer(verbs::GIVE_UP, &RunRef { run: run.run }, home());
    vault.done_or_confirmed(answer, &verbs::GIVE_UP);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!(seen.row.state, RunState::GivenUp { why: words::GIVEN_UP });
    let answer = vault.owner_answer(verbs::DISCARD, &RunRef { run: run.run }, home());
    vault.done_or_confirmed(answer, &verbs::DISCARD);
    assert_eq!(proofs_host::refused(vault.owner_answer(verbs::READ, &RunRef { run: run.run }, home())).word, words::NO_SUCH_RUN);
}

/// HIGH 6's half: the probes are the pack's, pinned in the run's spec at the dispatch (old `connector.rs` lines 126
/// to 173: the report must cover exactly the plan's probes). A report with one probe the pack did not pin fails the
/// custody, and nothing is fetched.
#[test]
fn a_probe_report_with_a_probe_the_pack_did_not_pin_fails_the_custody_and_keeps_nothing() {
    let (mut vault, _) = open_with_service(Faults { invented_probe: true, ..Faults::default() });
    let run = started(&mut vault);
    let seen: pack_model_training::forms::RunSeen = vault.owner(verbs::READ, &RunRef { run: run.run }, home());
    assert_eq!(seen.row.probes, Some(probes()), "the plan is pinned with the run");
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
    assert!(vault.tables_holding(b"a base model").iter().all(|t| !t.starts_with("train.run")), "nothing is kept beside the run");
}

/// HIGH 9's half: only the load files the recipe writes are admitted as a run's files (old `CheckpointFileKind`):
/// a returned file it does not write fails the custody, and nothing is kept beside the run.
#[test]
fn a_returned_file_the_recipe_does_not_write_fails_the_custody_and_keeps_nothing() {
    let (mut vault, _) = open_with_service(Faults { extra_file: true, ..Faults::default() });
    let run = started(&mut vault);
    let taken: RunOutcome = vault.owner(verbs::TAKE, &RunRef { run: run.run }, home());
    assert_eq!(taken.state, RunState::CustodyFailed { word: words::CUSTODY_FAILED });
    let results = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RESULT).count();
    assert_eq!(results, 0, "no result row is kept");
}
