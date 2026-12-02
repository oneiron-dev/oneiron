//! The hearing of calendar's changes: a heard cancel, a heard move, an account nobody admitted.

use super::*;

/// The hearing (the brief, section 2): a cancel said before the start states `cancelled_pre_start` on the machine's
/// basis, its source the status claim, and no question is asked and no brief delivered for that meeting. NEED
/// MEET-N1: the claim the pack's own job states lands proposed (an outside writer may label only a tool's output or
/// an import, both held for approval), so the head reads it only after a person accepts it; not asserted here.
#[test]
fn a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-cancel", 2 * HOUR, &["ada@example.com"]);
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    let mut receipts = vault.ticks(3);
    let stated: Vec<String> = scan(&mut vault)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::OUTCOME)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|c| c.subject.0 == event)
        .map(|c| c.value.split(';').take(2).collect::<Vec<_>>().join(";"))
        .collect();
    assert_eq!(stated, vec!["cancelled_pre_start;machine".to_string()], "one outcome, on the machine's basis");
    // Its lineage (the second reading's #4): Memory's lineage row of the stated cancel names the status claim calendar
    // stated, and nothing else, as the row it was written from.
    let rows = scan(&mut vault);
    let (cancel_key, _) = rows.iter().find(|(_, row)| row.kind == kinds::OUTCOME && row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event)).expect("the stated cancel");
    let lineage = rows.iter().find(|(key, _)| *key == core_memory::lineage::lineage_key(cancel_key)).and_then(|(_, row)| row.read::<core_memory::lineage::Lineage>()).expect("its lineage row");
    let status = status_claim(&mut vault, event);
    assert_eq!(lineage.written_from.into_iter().collect::<Vec<_>>(), vec![status.clone()], "written from the status claim alone");
    // MEET-N1: the hearing's claim lands proposed; it is not in the head.
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(read.head_claim, None, "a proposed claim is not the head");
    // The same evidence cited again, by another call: still one outcome claim for the event and that row.
    let again = vault.owner_answer(verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status] }, home());
    assert_eq!(refused(again).word.as_str(), "memory.row_exists", "Memory keeps the one claim of that origin");
    let count = rows_of_kind(&mut vault, &kinds::OUTCOME).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event).count();
    assert_eq!(count, 1, "one outcome claim for one event and one evidence row");
    receipts.extend(vault.tick_after(4 * HOUR * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "no question for a cancelled meeting");
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "no brief for a cancelled meeting");
    assert!(watch_of(&mut vault, event).is_none(), "the watch went with the cancel");
}

/// A claim that lands PROPOSED settles nothing (MEET-N1: the pack's own job is an outside writer), and the cited status
/// is written once (HIGH 8 of the second reading, old `calendar/outcome/conditional.rs` 219 to 245): the Owner answers
/// `unknown`, the event is moved later and cancelled before its new start; the hearing states `cancelled_pre_start`
/// over his OLDER unknown (before the mend his answer vetoed it), the claim lands proposed and the head stays his; an
/// agent's record of the same status, held for his yes and run, is refused by Memory as the same claim.
#[test]
fn an_outcome_that_lands_proposed_settles_nothing_and_the_cited_status_is_written_once() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-proposed", MINUTE, &["ada@example.com"]);
    vault.tick_after(2 * HOUR * 1_000);
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Unknown }, home());
    assert_eq!(put_event(&mut vault, "uid-proposed", 2 * HOUR, &["ada@example.com"]), event, "one UID is one event");
    vault.ticks(2);
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, event);
    vault.ticks(3);
    let cancels: Vec<ClaimBody> = rows_of_kind(&mut vault, &kinds::OUTCOME)
        .into_iter()
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|c| c.subject.0 == event && c.value.starts_with("cancelled_pre_start;"))
        .collect();
    assert_eq!(cancels.len(), 1, "the hearing states the cancel over the Owner's older unknown");
    assert!(!cancels[0].believed_at(core_pack_api::rows::scope::Moment(vault.now())), "it lands proposed");
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(read.head, Outcome::Unknown, "the head is still the Owner's");
    // An agent's Grant (`delegate`) no longer carries the record (fourth mend, step 1): its call writes nothing.
    let agent = vault.let_in_agent("agent", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), Some(core_pack_api::decls::grant::roles::DELEGATE), &[calendar_stand_in::READ], core_grant::Reach::At(home()));
    let status = status_claim(&mut vault, event);
    let answer = vault.call_as(&agent.key, verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status] }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "an agent's record is refused: {answer:?}");
    let again = rows_of_kind(&mut vault, &kinds::OUTCOME).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event && c.value.starts_with("cancelled_pre_start;")).count();
    assert_eq!(again, 1, "one claim for one cited status");
}

/// HIGH 6 of the second reading: a read of `calendar` that gave no answer is no "no meeting". The event is moved
/// while calendar is switched off when the hearing runs: the hearing is refused, `meetings.calendar_no_answer`, so
/// nothing of the stretch is acknowledged or written; calendar switched on, the core tells the stretch again and the
/// timer follows the move.
#[test]
fn a_move_heard_while_calendar_gives_no_answer_is_told_again_and_followed_once_calendar_answers() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-unanswered", 3 * HOUR, &["ada@example.com"]);
    let old_start = watch_of(&mut vault, event).expect("watched").start_ms;
    let new_start = (vault.now() / 1_000 + 5 * HOUR) * 1_000;
    assert_eq!(put_event(&mut vault, "uid-unanswered", 5 * HOUR, &["ada@example.com"]), event, "one UID is one event");
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_OFF);
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().any(|r| r.word == words::CALENDAR_NO_ANSWER), "the hearing is refused: {refusals:?}");
    assert!(refusals.iter().all(|r| r.word == words::CALENDAR_NO_ANSWER || r.word.as_str() == "store.feed_gap"), "nothing else is refused: {refusals:?}");
    assert_eq!(watch_of(&mut vault, event).expect("watched").start_ms, old_start, "no answer: nothing is acknowledged or written");
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_ON);
    vault.machine.later(2 * MINUTE * 1_000);
    let (_, later) = vault.ticks_and_refusals(3);
    assert!(later.iter().all(|r| r.word.as_str() == "store.feed_gap"), "calendar answers: nothing is refused: {later:?}");
    let watch = watch_of(&mut vault, event).expect("watched");
    assert_eq!((watch.start_ms, watch.brief_due_ms.is_some()), (new_start, true), "the timer follows the move: {watch:?}");
}

/// The HALF line of the third reading on jobs.rs 208 (old `calendar/ingest/admission/host_cancel.rs` 366 to 394, the
/// imported cancel as machine evidence, and `calendar/outcome/conditional.rs` 189 to 215): a cancel said before the
/// start and heard after the Owner's "held" is kept beside his answer, as `meetings.outcome.record` keeps it; the
/// Owner's answer stays the head when it is read.
#[test]
fn a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head() {
    let mut vault = stand_in_vault(); // an imported cancel from an admitted account needs a pull through `calendar.wire`: no filler is shared yet
    let event = meeting(&mut vault, "uid-cancel-beside", MINUTE, &["ada@example.com"]);
    let watch = watch_of(&mut vault, event).expect("watched");
    vault.tick_after(watch.end_ms + 30 * MINUTE * 1_000 - vault.now());
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Held }, home());
    let said_at = watch.start_ms / 1_000 - 30;
    let account = account(&mut vault, "calendar-account-a", true);
    let _: EventPutOutput = vault.owner(calendar_stand_in::IMPORTED_CANCEL, &calendar_stand_in::CancelSaid { event, said_at, account }, home());
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "nothing is refused: {refusals:?}");
    let kept: Vec<ClaimBody> = rows_of_kind(&mut vault, &kinds::OUTCOME)
        .into_iter()
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|c| c.subject.0 == event && c.value.starts_with("cancelled_pre_start;machine;"))
        .collect();
    assert_eq!(kept.len(), 1, "the heard cancel is kept beside the Owner's answer: {kept:?}");
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(read.head, Outcome::Held, "the Owner's answer stays the head");
    // MEET-N1: the pack's own claim from the hearing lands proposed (its outside writer), so it disputes nothing yet.
    assert!(!kept[0].believed_at(core_pack_api::rows::scope::Moment(vault.now())), "the heard cancel lands proposed (MEET-N1)");
    assert!(read.disputing.is_empty(), "a proposed cancel disputes nothing");
}

/// An account nobody admitted (CAL-N1 with MEET-N1, page 22): the cancel calendar imports from it lands PROPOSED, so
/// the meeting's fact stays proposed: the hearing states no outcome from it, the watch stays and the Owner is asked.
#[test]
fn a_cancel_imported_from_an_account_nobody_admitted_stays_proposed_and_the_owner_is_asked() {
    use core_pack_api::rows::memory::ApprovalState;
    let mut vault = stand_in_vault(); // an imported cancel from an account nobody admitted: as the line above
    let event = meeting(&mut vault, "uid-not-admitted", 2 * HOUR, &["ada@example.com"]);
    let watch = watch_of(&mut vault, event).expect("watched");
    let account = account(&mut vault, "calendar-account-b", false);
    let _: EventPutOutput = vault.owner(calendar_stand_in::IMPORTED_CANCEL, &calendar_stand_in::CancelSaid { event, said_at: watch.start_ms / 1_000 - 60, account }, home());
    let status: Vec<ClaimBody> = rows_of_kind(&mut vault, &calendar_stand_in::STATUS).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event).collect();
    assert_eq!(status.iter().map(|c| c.approval).collect::<Vec<_>>(), vec![ApprovalState::Proposed], "the import waits for a person's look");
    vault.ticks(3);
    assert!(rows_of_kind(&mut vault, &kinds::OUTCOME).is_empty(), "no outcome is stated from a proposed cancel");
    let mut later = vault.tick_after(watch.end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    later.extend(vault.ticks(2));
    assert_eq!(fired(&later, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "the Owner is asked");
}
