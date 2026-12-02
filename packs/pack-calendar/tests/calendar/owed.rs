//! The four doors every pack owes (the guide, part 6).

use crate::set_up::*;
use core_gate::CallAnswer;
use pack_calendar::forms::{EventRef, OccurrencesQuery};
use pack_calendar::{PACK, verbs, words};
use proofs_host::refused;

#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    assert_eq!(read(&mut vault, event).uid, STANDUP_UID);
    assert_eq!(occurrences(&mut vault, BERLIN).items.len(), 5, "five Mondays in March 2026");
}

#[test]
fn close_reopen_and_tick_give_the_same_result_once() {
    let mut vault = opened();
    let (master, _, _) = standup_with_one_exception_and_one_cancelled_occurrence(&mut vault);
    let (seen, found, spans) = (read(&mut vault, master), occurrences(&mut vault, BERLIN), busy(&mut vault, BERLIN));
    let (events, claims) = (stored_events(&mut vault), stored_claims(&mut vault));
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!((read(&mut vault, master), occurrences(&mut vault, BERLIN), busy(&mut vault, BERLIN)), (seen, found, spans));
    assert_eq!((stored_events(&mut vault), stored_claims(&mut vault)), (events, claims), "a reopen and a tick wrote no event and no claim again");
}

#[test]
fn a_second_reader_without_the_power_or_in_another_place_does_not_see_the_event() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    // Without the power, in the same place.
    let stranger = vault.let_in("cal", None);
    let answer = vault.call_as(&stranger.key, verbs::READ, &EventRef { event }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "no power, no read: {answer:?}");
    // With the power, in another place: the event reads as none, and no window holds it.
    let member = vault.let_in("dee", Some(elsewhere()));
    let answer = vault.call_as(&member.key, verbs::READ, &EventRef { event }, elsewhere());
    assert_eq!(refused(answer).word, words::NO_SUCH_EVENT);
    let window = OccurrencesQuery { event: None, from_utc: MARCH.0, to_utc: MARCH.1, zone: BERLIN.into(), cursor: None };
    let found: pack_calendar::forms::Occurrences = done_as(vault.call_as(&member.key, verbs::OCCURRENCES, &window, elsewhere()));
    assert!(found.items.is_empty(), "a member of another place sees no occurrence: {found:?}");
    let answer = vault.call_as(&member.key, verbs::READ, &EventRef { event }, home());
    assert!(matches!(answer, CallAnswer::Refused { .. }), "a member of another place has no power at the calendar's place: {answer:?}");
    // The door is open for the owner.
    assert_eq!(read(&mut vault, event).uid, STANDUP_UID);
}

#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = opened();
    let event = put(&mut vault, &standup()).event;
    for words in [&b"weekly stand-up"[..], b"what each of us does this week", STANDUP_UID.as_bytes(), WEEKLY_ON_MONDAY.as_bytes(), BERLIN.as_bytes()] {
        assert!(!vault.tables_holding(words).is_empty(), "first, {:?} is stored", String::from_utf8_lossy(words));
        vault.reopen();
    }
    proofs_host::done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&entity_key(event), home());
    for words in [&b"weekly stand-up"[..], b"what each of us does this week", STANDUP_UID.as_bytes(), WEEKLY_ON_MONDAY.as_bytes(), BERLIN.as_bytes()] {
        let left = vault.tables_holding(words);
        assert!(left.is_empty(), "nothing of the event is left, but {:?} is in {left:?}", String::from_utf8_lossy(words));
        vault.reopen();
    }
    let rows: Vec<_> = vault.tables_holding(&event.to_stored()).into_iter().filter(|table| table.starts_with("calendar.") || table.starts_with("memory.claim") || table.starts_with("memory.entity") || table.starts_with("memory.lineage")).collect();
    assert!(rows.is_empty(), "no row of the event, no claim about it and no lineage row is left: {rows:?}");
}
