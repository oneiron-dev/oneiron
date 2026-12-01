//! The sentences of the gate (brief, section 6), each once, and the four every pack owes.

use crate::{agent, capture, done_as, fork, fork_at, home, record_rows, vault};
use pack_correction_record::forms::{CaptureArgs, Captured, Lane, Pairs, PairsArgs, ReadArgs, RecordSeen, Settled, Streak, StreakArgs, Tally, TallyArgs, VoidArgs, Voided};
use pack_correction_record::{declaration, kinds, verbs};
use proofs_host::{holds, refused};
use serde::Serialize;

const PROPOSED: &str = "the heron stood in the shallows at dawn";
const FINAL: &str = "the grey heron stood still in the shallows at dawn";

/// Sentence 1, the part this pack owns: a capture that hands in a size is refused, and changed work is measured by
/// the pack from its two ends. (The size from RECORDED EDITS waits for `document-editing`: NOT PASSED.)
#[test]
fn a_call_of_correction_capture_that_hands_in_a_size_is_refused() {
    #[derive(Serialize)]
    struct WithASize {
        capture: CaptureArgs,
        size_per_mille: u32,
    }
    let mut vault = vault();
    let (settlement, proposed, last) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED), fork(&mut vault, FINAL));
    let args = capture(&settlement, Settled::Changed, &proposed, Some(&last));
    let refusal = refused(vault.owner_answer(verbs::CAPTURE, &WithASize { capture: args.clone(), size_per_mille: 3 }, home()));
    assert_eq!(refusal.word.as_str(), "correction.input_unreadable");
    assert!(record_rows(&mut vault).is_empty(), "a refused capture writes no record");
    let captured: Captured = vault.owner(verbs::CAPTURE, &args, home());
    let seen: RecordSeen = vault.owner(verbs::READ, &ReadArgs { record: captured.record }, home());
    let measured = seen.measured.expect("changed work is measured");
    assert_eq!((seen.settled, measured.lane), (Settled::Changed, Lane::TextDiff));
    assert!(measured.size_per_mille > 0 && measured.counts.added > 0, "the pack measured a change: {measured:?}");
}

/// Sentence 2.
#[test]
fn work_let_stand_writes_untouched_with_no_delta_and_rejected_work_writes_rejected_with_no_final_version() {
    let mut vault = vault();
    let (stood, proposed) = (fork(&mut vault, "settled one"), fork(&mut vault, PROPOSED));
    let (rejected, other) = (fork(&mut vault, "settled two"), fork(&mut vault, "a draft nobody wanted"));
    let untouched: Captured = vault.owner(verbs::CAPTURE, &capture(&stood, Settled::Untouched, &proposed, None), home());
    let no: Captured = vault.owner(verbs::CAPTURE, &capture(&rejected, Settled::Rejected, &other, None), home());
    let read = |vault: &mut proofs_host::Vault, record| -> RecordSeen { vault.owner(verbs::READ, &ReadArgs { record }, home()) };
    let (a, b) = (read(&mut vault, untouched.record), read(&mut vault, no.record));
    assert_eq!((a.settled, a.measured, a.final_version), (Settled::Untouched, None, None));
    assert_eq!((b.settled, b.measured, b.final_version), (Settled::Rejected, None, None));
    let with_a_final = capture(&fork(&mut vault, "settled three"), Settled::Untouched, &proposed, Some(&other));
    assert_eq!(refused(vault.owner_answer(verbs::CAPTURE, &with_a_final, home())).word.as_str(), "correction.ends_do_not_fit");
}

/// Sentence 3.
#[test]
fn the_stored_record_holds_two_refs_and_counts_and_no_text_of_either_version() {
    let mut vault = vault();
    let (settlement, proposed, last) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED), fork(&mut vault, FINAL));
    let captured: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Changed, &proposed, Some(&last)), home());
    assert!(!vault.tables_holding(b"grey heron").is_empty(), "the final version's words are stored, in its own row");
    let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TABLE_RECORD).collect();
    vault.reopen();
    assert_eq!(rows.len(), 1);
    for word in [&b"heron"[..], b"shallows", b"grey", b"dawn"] {
        assert!(!rows.iter().any(|(key, row)| holds(&row.body, word) || holds(&key.key, word)), "the record holds no word of either version");
    }
    let seen: RecordSeen = vault.owner(verbs::READ, &ReadArgs { record: captured.record }, home());
    assert_eq!((seen.proposed.row.clone(), seen.final_version.map(|v| v.row)), (proposed, Some(last)));
}

/// Sentence 4.
#[test]
fn a_second_capture_for_the_same_settlement_writes_no_second_record_and_a_void_writes_a_later_record_and_the_first_stays() {
    let mut vault = vault();
    let (settlement, proposed) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED));
    let args = capture(&settlement, Settled::Untouched, &proposed, None);
    let first: Captured = vault.owner(verbs::CAPTURE, &args, home());
    let second: Captured = vault.owner(verbs::CAPTURE, &CaptureArgs { settled: Settled::Rejected, ..args }, home());
    assert_eq!((first.written, second.written, first.record), (true, false, second.record));
    assert_eq!(record_rows(&mut vault).len(), 1, "one record for the settlement");
    let voided: Voided = vault.owner(verbs::VOID, &VoidArgs { record: first.record }, home());
    assert!(voided.written);
    assert_eq!(record_rows(&mut vault).len(), 2, "the void is a later record");
    let seen: RecordSeen = vault.owner(verbs::READ, &ReadArgs { record: first.record }, home());
    assert_eq!((seen.settled, seen.voided), (Settled::Untouched, true), "the first stays, voided");
    let tally: Tally = vault.owner(verbs::TALLY, &TallyArgs { task_type: "summary".into(), ..TallyArgs::default() }, home());
    assert_eq!(tally.untouched, 0, "a voided record counts nowhere");
    // The void was of a wrong pair of refs: the settlement takes its right record, and the first still stays.
    let right = fork(&mut vault, "the proposal that was settled");
    let again: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Untouched, &right, None), home());
    assert!(again.written && again.record != first.record);
    assert_eq!(record_rows(&mut vault).len(), 3);
}

/// Owed by every pack; the half of sentence 5 this pack can hold without a heard settlement (G2): a record written
/// before a close is there once after the reopen and a tick, and a capture again writes nothing.
#[test]
fn after_a_close_and_a_reopen_and_a_tick_the_record_of_a_settlement_stands_once() {
    let mut vault = vault();
    let (settlement, proposed) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED));
    let args = capture(&settlement, Settled::Untouched, &proposed, None);
    let first: Captured = vault.owner(verbs::CAPTURE, &args, home());
    vault.close();
    vault.reopen();
    vault.ticks(1);
    let again: Captured = vault.owner(verbs::CAPTURE, &args, home());
    assert_eq!((again.record, again.written), (first.record, false));
    assert_eq!(record_rows(&mut vault).len(), 1);
}

/// Sentence 6, and the second reader every pack owes: a member of the same place, who may read private rows there
/// and not sealed ones (a sealed row is sealed from everyone else). The record of private versions is the control.
#[test]
fn a_reader_who_may_not_read_both_versions_reads_no_record_of_them_and_tally_answers_three_counts_and_a_mean_size_and_no_text() {
    use core_pack_api::rows::scope::level::SEALED;
    let mut vault = vault();
    let (open_settlement, open_proposed) = (fork(&mut vault, "settled in the open"), fork(&mut vault, "an open proposal"));
    let open: Captured = vault.owner(verbs::CAPTURE, &capture(&open_settlement, Settled::Untouched, &open_proposed, None), home());
    let (changed_settlement, proposed, last) = (fork(&mut vault, "settled, changed"), fork(&mut vault, PROPOSED), fork(&mut vault, FINAL));
    let _: Captured = vault.owner(verbs::CAPTURE, &capture(&changed_settlement, Settled::Changed, &proposed, Some(&last)), home());
    // A sealed version: no holder on the way of a nested read reaches it, so this record is of work let stand.
    let (settlement, sealed) = (fork(&mut vault, "settled"), fork_at(&mut vault, "a sealed proposal", SEALED));
    let captured: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Untouched, &sealed, None), home());
    let tally: Tally = vault.owner(verbs::TALLY, &TallyArgs { task_type: "summary".into(), ..TallyArgs::default() }, home());
    assert_eq!((tally.untouched, tally.changed, tally.rejected), (2, 1, 0), "the Owner reads every record");
    assert!(tally.mean_size_per_mille > 0);
    let member = vault.let_in("a member", Some(home()));
    let listed: Vec<RecordSeen> = done_as(vault.call_as(&member.key, verbs::LIST, &pack_correction_record::forms::ListArgs::default(), home()));
    let ids: Vec<_> = listed.iter().map(|seen| seen.record).collect();
    assert!(ids.contains(&open.record), "the control: the member reads a record of versions they may read");
    assert!(!ids.contains(&captured.record), "the member reads no record of a version sealed from them");
    assert_eq!(refused(vault.call_as(&member.key, verbs::READ, &ReadArgs { record: captured.record }, home())).word.as_str(), "correction.no_such_record");
    let theirs: Tally = done_as(vault.call_as(&member.key, verbs::TALLY, &TallyArgs { task_type: "summary".into(), ..TallyArgs::default() }, home()));
    assert_eq!((theirs.untouched, theirs.changed, theirs.rejected), (1, 1, 0), "their tally counts only what they read");
}

fn streak(vault: &mut proofs_host::Vault) -> Streak {
    vault.owner(verbs::STREAK, &StreakArgs { agent: agent(), act_class: "checkin.class.reversible_work".into() }, home())
}

/// Sentence 7.
#[test]
fn an_erase_of_either_version_seals_the_record_and_twelve_untouched_read_as_twelve_and_as_eleven_after_one_is_erased() {
    let mut vault = vault();
    let mut proposals = Vec::new();
    for n in 0..12 {
        let (settlement, proposed) = (fork(&mut vault, &format!("settled {n}")), fork(&mut vault, &format!("proposal number {n}")));
        let _: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Untouched, &proposed, None), home());
        proposals.push(proposed);
    }
    assert_eq!(streak(&mut vault).untouched_in_a_row, 12);
    assert_eq!(record_rows(&mut vault).len(), 12);
    vault.erase(&proposals[5], home());
    assert_eq!(streak(&mut vault).untouched_in_a_row, 11);
    assert_eq!(record_rows(&mut vault).len(), 11, "the erase took the record that named the version");
}

/// Sentence 8, the part this pack owns: `pairs` gives a reader only bodies they may read, and the pack declares no
/// outside request. (Leaving out what the Owner's governed read withholds: NOT PASSED, need CORR-GOVERNED-READ.)
#[test]
fn correction_pairs_gives_a_reader_only_bodies_they_may_read_and_the_pack_makes_no_outside_request() {
    assert!(declaration().requests.shapes.is_empty() && declaration().ports_offered.is_empty());
    let mut vault = vault();
    let (settlement, proposed, last) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED), fork(&mut vault, FINAL));
    let _: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Changed, &proposed, Some(&last)), home());
    let pairs: Pairs = vault.owner(verbs::PAIRS, &PairsArgs::default(), home());
    assert_eq!(pairs.pairs.len(), 1);
    assert_eq!((pairs.pairs[0].proposed.as_str(), pairs.pairs[0].final_text.as_str()), (PROPOSED, FINAL));
    let member = vault.let_in("a member", Some(home()));
    let theirs: Pairs = done_as(vault.call_as(&member.key, verbs::PAIRS, &PairsArgs::default(), home()));
    assert!(theirs.pairs.is_empty(), "a member who may not read the versions gets no body");
    let counted: u32 = theirs.left_out.iter().map(|left| left.count).sum();
    assert_eq!(counted, 1, "the pair is left out and counted under its reason: {:?}", theirs.left_out);
}

/// Sentence 9.
#[test]
fn correction_streak_writes_nothing_and_opens_no_ask() {
    let mut vault = vault();
    let (settlement, proposed) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED));
    let _: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Untouched, &proposed, None), home());
    let asks = vault.open_asks().len();
    let before = vault.stored_rows();
    vault.reopen();
    assert_eq!(streak(&mut vault).untouched_in_a_row, 1);
    assert_eq!(vault.open_asks().len(), asks, "it opens no ask");
    let after = vault.stored_rows();
    let new: Vec<String> = after.iter().filter(|row| !before.contains(row)).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(new.iter().all(|row| !row.starts_with("correction")), "a clean record gives nothing: no row of the pack's is written: {new:?}");
}

/// Owed by every pack: with the body switched off, the core's erase of a version reaches the record.
#[test]
fn with_the_pack_switched_off_an_erase_of_a_version_takes_its_record() {
    let mut vault = vault();
    let (settlement, proposed) = (fork(&mut vault, "settled"), fork(&mut vault, PROPOSED));
    let _: Captured = vault.owner(verbs::CAPTURE, &capture(&settlement, Settled::Untouched, &proposed, None), home());
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_correction_record::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&settlement, home());
    assert!(record_rows(&mut vault).is_empty(), "no record of the pack's is left");
}
