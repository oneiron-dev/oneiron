//! The outcome: the Owner's answer and a machine's record, by their evidence and their moment.

use super::*;

/// NOT PASSED (NAMES[source-import], MEET-N1): no machine writes a believed `held` in this build (a session of
/// `source-import` is not named; the claim the pack's own job states lands proposed). Proved: the Owner's NEWEST
/// answer is his answer: his `unknown` after his `no_show` withdraws it (it stays as history) and the head is unknown.
#[test]
fn the_owners_newest_answer_is_his_answer_and_his_unknown_after_his_no_show_clears_it() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-dispute", MINUTE, &["ada@example.com"]);
    vault.tick_after(2 * HOUR * 1_000);
    let no_show: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::NoShow }, home());
    assert_eq!((no_show.head, no_show.believed), (Outcome::NoShow, true));
    vault.tick_after(HOUR * 1_000);
    let unknown: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Unknown }, home());
    assert_eq!(unknown.head, Outcome::Unknown, "his newest answer is his answer");
    let seen: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(seen.head_claim.map(|c| c.claim), Some(unknown.claim));
    let kept = rows_of_kind(&mut vault, &kinds::OUTCOME).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event).count();
    assert_eq!(kept, 2, "the withdrawn answer stays as history");
    let cancel = refused(vault.owner_answer(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::CancelledPreStart }, home()));
    assert_eq!(cancel.word, words::NOT_ANSWERABLE, "a cancel is the evidence's path, not an answer");
}

/// `meetings.outcome.record` takes as evidence only a row of a kind this pack declares for that outcome, about this
/// event, and works the outcome out from the row: a believed explicit `calendar.status` cancel said before the start.
#[test]
fn a_machines_outcome_is_earned_only_by_a_row_that_is_evidence_of_it_about_this_event() {
    let mut vault = stand_in_vault(); // an imported absence needs a pull through `calendar.wire`: no filler is shared yet
    let event = meeting(&mut vault, "uid-evidence", 2 * HOUR, &["ada@example.com"]);
    let other = meeting(&mut vault, "uid-other", 2 * HOUR, &[]);
    let record = |vault: &mut Vault, evidence, sources| vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence, sources }, home());
    let entity = RowKey::by_id(TABLE_ENTITY, event);
    assert_eq!(refused(record(&mut vault, Evidence::CancelReceived, vec![entity.clone()])).word, words::NOT_EVIDENCE, "the event's own row is no evidence");
    assert_eq!(refused(record(&mut vault, Evidence::Transcript, vec![entity])).word, words::EVIDENCE_NOT_LANDED, "held waits for source-import");
    cancel(&mut vault, calendar_stand_in::CANCEL, other);
    let others = status_claim(&mut vault, other);
    assert_eq!(refused(record(&mut vault, Evidence::CancelReceived, vec![others])).word, words::NOT_EVIDENCE, "a cancel of another event");
    let absent = meeting(&mut vault, "uid-absent", 2 * HOUR, &[]);
    cancel(&mut vault, calendar_stand_in::ABSENT, absent);
    let absence = status_claim(&mut vault, absent);
    let by_absence = vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event: absent, evidence: Evidence::CancelReceived, sources: vec![absence] }, home());
    assert_eq!(refused(by_absence).word, words::NOT_EVIDENCE, "an absence after an import is no cancel");
    // A cancel said once the meeting began earns nothing, by its own moment, not the hearing's.
    let begun = meeting(&mut vault, "uid-begun", MINUTE, &[]);
    vault.tick_after(2 * MINUTE * 1_000);
    cancel(&mut vault, calendar_stand_in::CANCEL, begun);
    let late = status_claim(&mut vault, begun);
    let by_late = vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event: begun, evidence: Evidence::CancelReceived, sources: vec![late] }, home());
    assert_eq!(refused(by_late).word, words::NO_EVIDENCE, "a cancel said after the start");
    vault.ticks(3);
    let stated = rows_of_kind(&mut vault, &kinds::OUTCOME).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == absent || c.subject.0 == begun).count();
    assert_eq!(stated, 0, "the hearing states no outcome for an absence or a cancel after the start");
}

/// HIGH 5 of the second reading (old `calendar/meeting/mod.rs`, `CalendarCheckInDue`): the Owner's answer is
/// refused a second before the end plus the grace and taken at it; a later correction stays open.
#[test]
fn the_owners_answer_is_refused_before_the_end_plus_the_grace_and_taken_from_it() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-answer-bound", MINUTE, &["ada@example.com"]);
    let due_ms = watch_of(&mut vault, event).expect("watched").end_ms + 30 * MINUTE * 1_000;
    vault.tick_after(due_ms - 1_000 - vault.now());
    let early = refused(vault.owner_answer(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Held }, home()));
    assert_eq!(early.word, words::NOT_ANSWERABLE, "a second before the end plus the grace");
    vault.tick_after(due_ms.saturating_sub(vault.now()));
    let held: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Held }, home());
    assert_eq!((held.head, held.believed), (Outcome::Held, true), "taken at the end plus the grace");
    vault.tick_after(24 * HOUR * 1_000);
    let corrected: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::NoShow }, home());
    assert_eq!(corrected.head, Outcome::NoShow, "a correction a day later stays open");
}

/// The verb tells the truth (fourth mend, step 1; the third mend's reading, HIGH at body/jobs.rs 261 and MED at
/// body/mod.rs 191): an Admin given `meetings.outcome.record` records calendar's cancel before the hearing runs. His
/// claim would count at no head and settle no watch, and would only take the id the hearing states: it is refused by
/// the pack's own word before anything is written, and the hearing then states the cancel.
#[test]
fn a_record_by_a_writer_whose_claim_counts_at_no_head_is_refused_before_anything_is_written() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-admin-record", 2 * HOUR, &["ada@example.com"]);
    let admin = vault.let_in("admin", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(admin.person), Some(core_pack_api::decls::grant::roles::ADMIN), &[verbs::OUTCOME_RECORD, calendar_stand_in::READ], core_grant::Reach::At(home()));
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    let status = status_claim(&mut vault, event);
    let answer = vault.call_as(&admin.key, verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status] }, home());
    assert_eq!(refused(answer).word, words::RECORD_NOT_COUNTED, "an Admin's record would count at no head");
    assert!(rows_of_kind(&mut vault, &kinds::OUTCOME).is_empty(), "nothing is written");
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the hearing is not refused: {refusals:?}");
    assert_eq!(rows_of_kind(&mut vault, &kinds::OUTCOME).len(), 1, "the hearing states the cancel");
}
