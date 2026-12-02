//! The brief: delivered once at the start less the lead, followed across a move, citing each attendee's claim.

use super::*;

/// NOT PASSED (G84): "delivered" is, in this build, a record of the brief a person reads (`meetings.brief`); no
/// notice reaches a person. Proved: the record is written once at the start less the lead, none before; blank with
/// nothing to say writes none.
#[test]
fn at_the_start_less_the_lead_the_brief_is_delivered_once_and_blank_with_nothing_to_say() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-brief", 2 * HOUR, &["ada@example.com", "grace@example.com"]);
    vault.ticks(3);
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty(), "no brief row before the job fired");
    let watch = watch_of(&mut vault, event).expect("watched");
    let due_ms = watch.brief_due_ms.expect("the brief is armed");
    assert_eq!(due_ms, watch.start_ms - 45 * MINUTE * 1_000, "the start less the lead of 45 minutes");
    let mut receipts = vault.tick_after(due_ms - vault.now() - 1_000).receipts;
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "not before the moment");
    receipts.extend(vault.tick_after(2_000).receipts);
    receipts.extend(vault.ticks(3));
    receipts.extend(vault.tick_after(30 * MINUTE * 1_000).receipts);
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 1, "delivered once");
    let briefs = rows_of_kind(&mut vault, &kinds::BRIEF);
    assert_eq!(briefs.len(), 1);
    let text = briefs[0].1.read::<core_pack_api::rows::memory::RecordBody>().map(|r| r.text).expect("the brief reads as a record");
    let rendered: BriefSeen = vault.owner(verbs::BRIEF_RENDER, &EventRef { event }, home());
    assert_eq!(text, rendered.text, "the delivered brief is the rendered one");
    assert!(text.contains("ada@example.com") && text.contains("grace@example.com"), "it names each attendee as said: {text:?}");
    // With nothing to say (an opted-in event with no attendee and no promise): blank, no row.
    let quiet = meeting(&mut vault, "uid-quiet", 2 * HOUR, &[]);
    let blank: BriefSeen = vault.owner(verbs::BRIEF_RENDER, &EventRef { event: quiet }, home());
    assert_eq!((blank.text.as_str(), blank.words), ("", 0), "nothing to say is blank");
    let due = watch_of(&mut vault, quiet).and_then(|w| w.brief_due_ms).expect("the opt-in armed the brief");
    vault.tick_after(due - vault.now() + 1_000);
    vault.ticks(2);
    assert_eq!(rows_of_kind(&mut vault, &kinds::BRIEF).len(), 1, "a blank brief writes no row");
}

/// The move is `calendar.event.put` of the same UID, in its own form, with no tick before the old moment: the old
/// moment delivers nothing; the new start less the lead, asserted from the moved start, delivers once.
#[test]
fn move_the_event_after_the_brief_was_armed_and_the_old_time_delivers_nothing_and_the_new_time_delivers_once() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-move", 2 * HOUR, &["ada@example.com"]);
    let old_due = watch_of(&mut vault, event).and_then(|w| w.brief_due_ms).expect("armed");
    let moved = put_event(&mut vault, "uid-move", 4 * HOUR, &["ada@example.com"]);
    assert_eq!(moved, event, "one UID at one place is one event");
    // No tick between the move and the old moment: the hearing and the old firing come due in one tick.
    let mut receipts = vault.tick_after(old_due - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 0, "the old time delivers nothing");
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty());
    let watch = watch_of(&mut vault, event).expect("watched");
    let new_due = watch.brief_due_ms.expect("armed again");
    assert_eq!(new_due, watch.start_ms - 45 * MINUTE * 1_000, "the new start less the lead");
    assert!(watch.start_ms >= old_due + 2 * HOUR * 1_000, "the new start is the moved one");
    receipts.extend(vault.tick_after(new_due - vault.now() + 1_000).receipts);
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::BRIEF_DELIVER, &receipts::BRIEFED), 1, "the new time delivers once");
}

/// Calendar's counted attendee value (the second reading of meetings-5, MED at reads.rs 53; `calendar.attendee`,
/// `<n>:<role><m>:<partstat><address as said>`): the brief cites each attendee's own claim, read in that form.
#[test]
fn the_brief_cites_each_attendees_claim_in_calendars_counted_form() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-counted", 2 * HOUR, &["attendee-a@example.org", "attendee-b@example.org"]);
    let values: Vec<String> = rows_of_kind(&mut vault, &calendar_stand_in::ATTENDEE).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event).map(|c| c.value).collect();
    assert!(values.contains(&"15:req-participant12:needs-actionattendee-a@example.org".to_string()), "the stand-in states the counted form: {values:?}");
    let brief: BriefSeen = vault.owner(verbs::BRIEF_RENDER, &EventRef { event }, home());
    assert_eq!(brief.cites, 3, "the event and each attendee's claim are cited: {brief:?}");
    assert!(brief.text.contains("attendee-a@example.org") && brief.text.contains("attendee-b@example.org"), "and says the address: {brief:?}");
}
