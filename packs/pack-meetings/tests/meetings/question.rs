//! The question after the meeting: its grace, its re-ask, and its firings when calendar gives no answer.

use super::*;

/// Each firing reads the event again and runs the one shared test: a move or a cancel told in the same tick as the
/// old moment ends the old firing done, with nothing written and no ask counted.
#[test]
fn a_firing_at_its_old_moment_after_a_move_or_a_cancel_writes_nothing_and_counts_no_ask() {
    let mut vault = vault();
    let cancelled = meeting(&mut vault, "uid-c", 2 * HOUR, &["ada@example.com"]);
    let due = watch_of(&mut vault, cancelled).and_then(|w| w.brief_due_ms).expect("armed");
    cancel(&mut vault, pack_calendar::verbs::EVENT_CANCEL, cancelled);
    let mut receipts = vault.tick_after(due - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "no brief for a meeting cancelled at the old tick");
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty());
    let moved = meeting(&mut vault, "uid-m", MINUTE, &["ada@example.com"]);
    let watch = watch_of(&mut vault, moved).expect("watched");
    put_event(&mut vault, "uid-m", 3 * HOUR, &["ada@example.com"]);
    let mut receipts = vault.tick_after(watch.end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "no ask at the old end after a move");
    assert_eq!(watch_of(&mut vault, moved).map(|w| w.asks), Some(0), "no ask counted");
}

/// NOT PASSED (G9): no typed question reaches the owner. What is proved: the job fires after the grace, once more
/// the next morning, then rests with no ask left, exactly twice across a close, a reopen and a tick.
#[test]
fn with_no_evidence_the_question_is_asked_after_the_grace_once_more_the_next_morning_and_then_rests() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-ask", MINUTE, &["ada@example.com"]);
    let mut receipts = vault.ticks(3);
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    receipts.extend(vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "asked after the grace");
    vault.reopen();
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "a close, a reopen and a tick ask nothing more");
    // The vault's clock starts on the first day of the epoch at about 01:30 UTC (an event with no zone): the next
    // morning's 09:00 is the second day's. Not yet at 08:00 of it; asked once more by 09:00.
    let first_ask_at = receipts.iter().find(|r| r.verb == jobs::OUTCOME_ASK && r.word.as_ref() == Some(&receipts::ASKED)).map(|r| r.at.0).expect("asked");
    let morning_ms = (first_ask_at / 86_400_000 + 1) * 86_400_000 + 9 * HOUR * 1_000;
    receipts.extend(vault.tick_after(morning_ms - HOUR * 1_000 - vault.now()).receipts);
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "not before the morning's hour");
    receipts.extend(vault.tick_after(HOUR * 1_000 + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 2, "once more the next morning");
    receipts.extend(vault.tick_after(25 * HOUR * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 2, "exactly twice");
    let watch = watch_of(&mut vault, event).expect("watched");
    assert!(watch.settled && watch.asks == 2, "no ask is left open: {watch:?}");
    let outcome: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!((outcome.head, outcome.head_claim), (Outcome::Unknown, None), "silence is unknown, never held");
}

/// HIGH 7 of the second reading: the grace is raised after the question was armed. The firing at the old moment is
/// early under today's grace: it asks nothing and is not used up, but arms again for the new moment, where it asks.
/// NOT PASSED (MEET-N6) for the arms following a change of the key at once: nothing lets a pack hear a Setting's change
/// and arm its per-row jobs again; the re-arm at the firing is what is proved.
#[test]
fn a_question_armed_before_the_grace_was_raised_fires_at_the_new_moment_not_the_old() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-grace-raised", MINUTE, &["ada@example.com"]);
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    let set = vault.set(None, pack_meetings::keys::OUTCOME_GRACE_SECS, core_pack_api::decls::setting::Value::Int(3 * HOUR as i64));
    assert!(matches!(set, CallAnswer::Done { .. }), "the Owner raises the grace: {set:?}");
    let mut receipts = vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "nothing is asked at the old moment");
    let watch = watch_of(&mut vault, event).expect("watched");
    assert!(!watch.settled && watch.asks == 0, "the early firing used nothing up: {watch:?}");
    receipts.extend(vault.tick_after(end_ms + 3 * HOUR * 1_000 - vault.now() + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "asked at the end plus the grace in force");
}

/// HIGH 6 of the second reading, the firings: the question's firing whose read of calendar gives no answer is not
/// used up; it arms itself again and asks once calendar answers.
#[test]
fn a_question_whose_read_of_calendar_gives_no_answer_is_asked_once_calendar_answers() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-unanswered-ask", MINUTE, &["ada@example.com"]);
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_OFF);
    let mut receipts = vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "no answer of calendar: nothing is asked");
    let watch = watch_of(&mut vault, event).expect("watched");
    assert!(!watch.settled && watch.asks == 0, "and nothing is used up: {watch:?}");
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_ON);
    receipts.extend(vault.tick_after(2 * MINUTE * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "asked once calendar answers");
}

/// The third reading's MED on jobs.rs 178: a question whose read of calendar gets no answer tries again on the core's
/// ladder of refused work (page 12 of the core's news: a minute after the first try, doubling, an hour at most), not
/// every minute; once the catch-up window after its moment has ended it rests unknown, with no ask open and no try
/// left.
#[test]
fn a_question_with_no_answer_of_calendar_backs_off_and_rests_unknown_when_the_catch_up_window_ends() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-back-off", MINUTE, &["ada@example.com"]);
    let due_ms = watch_of(&mut vault, event).expect("watched").end_ms + 30 * MINUTE * 1_000;
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_OFF);
    let tries = |receipts: &[Receipt]| receipts.iter().filter(|r| r.verb == jobs::OUTCOME_ASK && r.actor.kind == HolderKind::Pack).count();
    let mut receipts = vault.tick_after(due_ms - vault.now() + 1_000).receipts;
    for _ in 0..30 {
        receipts.extend(vault.tick_after(MINUTE * 1_000).receipts);
    }
    assert!((4..=6).contains(&tries(&receipts)), "half an hour with no answer: a minute, then doubling, not every minute: {} tries", tries(&receipts));
    vault.tick_after(due_ms + 86_400 * 1_000 - vault.now() + 1_000);
    vault.ticks(2);
    let watch = watch_of(&mut vault, event).expect("watched");
    assert!(watch.settled && watch.asks == 0, "the catch-up window ended: the question rests and nothing was asked: {watch:?}");
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_ON);
    let mut after = vault.tick_after(2 * HOUR * 1_000).receipts;
    after.extend(vault.ticks(2));
    assert_eq!(tries(&after), 0, "no try is left once calendar answers");
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(read.head, Outcome::Unknown, "it rests unknown");
}

/// The second reading of meetings-5, MED at jobs.rs 183 (old `calendar/prep/wake.rs`, the morning re-ask): a meeting
/// that ended before 08:30 local, the first ask late (calendar gave no answer for two hours after its moment), and one
/// refused read at the morning's re-ask, which comes after the catch-up window of the FIRST moment has ended: the
/// re-ask's tries count from its own moment, so the question is tried again and asked a second time.
#[test]
fn a_re_ask_whose_read_is_refused_once_is_tried_again_and_asked_a_second_time() {
    let mut vault = vault();
    let now = vault.now() / 1_000;
    let start = (now / 86_400 + 1) * 86_400 + 6 * HOUR;
    let event = meeting(&mut vault, "uid-re-ask", start - now, &["attendee-a@example.org"]);
    let due_ms = watch_of(&mut vault, event).expect("watched").end_ms + 30 * MINUTE * 1_000;
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_OFF);
    let mut receipts = vault.tick_after(due_ms - vault.now() + 1_000).receipts;
    receipts.extend(vault.tick_after(2 * HOUR * 1_000).receipts);
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_ON);
    receipts.extend(vault.tick_after(HOUR * 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "the first ask, late");
    let re_ask_ms = (start / 86_400 + 1) * 86_400 * 1_000 + 9 * HOUR * 1_000;
    assert!(re_ask_ms > due_ms + 86_400 * 1_000, "the re-ask comes after the first moment's catch-up window");
    vault.tick_after(re_ask_ms - vault.now() - MINUTE * 1_000);
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_OFF);
    let mut again = vault.tick_after(2 * MINUTE * 1_000).receipts;
    assert_eq!(fired(&again, &jobs::OUTCOME_ASK, &receipts::ASKED), 0, "the re-ask's read is refused: nothing asked yet");
    assert!(watch_of(&mut vault, event).is_some_and(|w| !w.settled && w.asks == 1), "and the question does not rest");
    switch_calendar(&mut vault, core_pack::verbs::SWITCH_ON);
    again.extend(vault.tick_after(5 * MINUTE * 1_000).receipts);
    again.extend(vault.ticks(2));
    assert_eq!(fired(&again, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "tried again and asked a second time");
    assert_eq!(watch_of(&mut vault, event).map(|w| w.asks), Some(2));
}
