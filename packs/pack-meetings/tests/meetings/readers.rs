//! What a reader is shown, and what an erase takes.

use super::*;

/// NOT PASSED (NAMES[recall-ranking]) for "a reader who may not see a note gets a brief without it". Proved: a member
/// with no power at the event's place reads no outcome and no brief.
#[test]
fn a_member_with_no_power_at_the_events_place_reads_no_outcome_brief_or_draft() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-member", MINUTE, &["ada@example.com"]);
    vault.tick_after(2 * HOUR * 1_000);
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::Held }, home());
    let member = vault.let_in("member", Some(home()));
    let words: Vec<String> = [verbs::OUTCOME_READ, verbs::BRIEF_RENDER, verbs::IS_MEETING].into_iter().map(|verb| refused(vault.call_as(&member.key, verb, &EventRef { event }, home())).word.as_str().to_string()).collect();
    assert_eq!(words, vec![NO_POWER_WORD; 3], "a member with no power is refused grant.missing_power");
    let owners: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(owners.head, Outcome::Held, "the Owner reads what the member does not");
}

#[test]
fn erase_the_event_and_its_outcome_opt_in_and_watch_are_gone_after_the_erases_ticks() {
    let mut vault = vault();
    let event = put_event(&mut vault, "uid-erase", MINUTE, &["ada@example.com"]);
    vault.ticks(2);
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: true }, home());
    vault.tick_after(2 * HOUR * 1_000);
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &OutcomeAnswer { event, outcome: Outcome::NoShow }, home());
    let ours = |vault: &mut Vault| -> usize {
        scan(vault)
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::OUTCOME || row.kind == kinds::OPT_IN || row.kind == kinds::WATCH)
            .filter(|(key, row)| row.kind == kinds::WATCH || row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event) || key.key.starts_with(&event.to_stored()))
            .count()
    };
    assert_eq!(ours(&mut vault), 3, "the outcome, the opt-in and the watch stand before the erase");
    let before: Vec<String> = vault.tables_holding(&event.to_stored()).into_iter().filter(|t| t.contains("(meetings.")).collect();
    vault.reopen();
    assert!(before.len() >= 3, "the scan finds the pack's rows before the erase: {before:?}");
    // The seeded source content (the second reading's #8): the attendee's address, the words of calendar's claim.
    let words = vault.tables_holding(b"ada@example.com");
    vault.reopen();
    assert!(!words.is_empty(), "the scan of every table finds the attendee's words before the erase");
    // The erase reaches everything with the pack's body switched off (the core's verbs, at the vault's log).
    let switch = |vault: &mut Vault, verb: core_pack_api::base::register::Name| done(vault.owner_answer(verb.clone(), &pack_meetings::PACK, core_vault::log::log_place()), &verb);
    switch(&mut vault, core_pack::verbs::SWITCH_OFF);
    vault.erase_confirmed(&RowKey::by_id(TABLE_ENTITY, event), home());
    let (_, refusals) = vault.ticks_and_refusals(8);
    // Only the core's own word for a hearing told nothing across a close and an open (its need C-3) is allowed.
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal: {refusals:?}");
    assert_eq!(ours(&mut vault), 0, "the erase took the outcome, the opt-in and the watch");
    let left: Vec<String> = vault.tables_holding(&event.to_stored()).into_iter().filter(|t| t.contains("(meetings.")).collect();
    vault.reopen();
    assert!(left.is_empty(), "no row of this pack names the erased event in a key or a body: {left:?}");
    let words = vault.tables_holding(b"ada@example.com");
    vault.reopen();
    assert!(words.is_empty(), "no row of ANY table keeps the attendee's words after the erase: {words:?}");
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // Switched on again, past the brief's lapse and the question's moment: no firing about the erased row is refused.
    vault.tick_after(3 * HOUR * 1_000);
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal after the switch on: {refusals:?}");
}

/// HIGH 2 of the second reading: the stored brief names, beside the event, the attendee claim whose words each of its
/// lines copies, so the erase of that claim itself takes the brief, and no row keeps the copied address.
#[test]
fn the_erase_of_an_attendee_claim_takes_the_brief_that_copied_its_words() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-brief-erase", 2 * HOUR, &["ada@example.com"]);
    let due_ms = watch_of(&mut vault, event).and_then(|w| w.brief_due_ms).expect("the brief is armed");
    vault.tick_after(due_ms - vault.now() + 1_000);
    vault.ticks(2);
    let briefs = rows_of_kind(&mut vault, &kinds::BRIEF);
    assert_eq!(briefs.len(), 1, "the brief is delivered");
    let attendee = scan(&mut vault)
        .into_iter()
        .find(|(_, row)| row.kind.as_str() == "calendar.attendee" && row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event))
        .map(|(key, _)| key)
        .expect("the attendee's claim");
    vault.erase_confirmed(&attendee, home());
    let (_, refusals) = vault.ticks_and_refusals(8);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal: {refusals:?}");
    assert!(rows_of_kind(&mut vault, &kinds::BRIEF).is_empty(), "the erase of the attendee's claim took the brief");
    let left: Vec<String> = vault.tables_holding(b"ada@example.com").into_iter().filter(|t| t.contains("(meetings.")).collect();
    vault.reopen();
    assert!(left.is_empty(), "no row of this pack keeps the copied address: {left:?}");
}

/// The HALF line of the third reading on writes.rs 71 (HIGH 3 of the reading before): the Owner's answer and his
/// opt-in name the event as their source and sit at the EVENT's place, never at the place the Owner acted at. The event
/// sits at the home place; the Owner acting at a started project inside it writes neither (the real `calendar.read`
/// shows no event there, so the body refuses `meetings.no_such_event` before it writes; behind it the core refuses a
/// write outside the judged place, `gate.outside_the_place`); acting at the event's place writes both there. A
/// reader whose Grant reaches only the project is not shown the event, and the core's generic reads (by kind, by key)
/// give that reader neither claim.
#[test]
fn the_owners_answer_and_opt_in_sit_at_the_events_place_and_a_reader_not_shown_the_event_reads_neither() {
    use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SeenRow};
    use core_pack_api::decls::grant::{Holder, powers};
    let mut vault = vault();
    let inner = vault.start_project("inner", home().world);
    let event = put_event(&mut vault, "uid-place", MINUTE, &["ada@example.com"]);
    vault.ticks(2);
    let opt_in = OptIn { event, wanted: true };
    assert_eq!(refused(vault.owner_answer(verbs::OPT_IN_SET, &opt_in, inner)).word.as_str(), "meetings.no_such_event", "not written where he acted");
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &opt_in, home());
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now());
    let held = OutcomeAnswer { event, outcome: Outcome::Held };
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_ANSWER, &held, inner)).word.as_str(), "meetings.no_such_event", "not written where he acted");
    let _: OutcomeStated = vault.owner(verbs::OUTCOME_ANSWER, &held, home());
    let claims: Vec<(RowKey, Row)> = scan(&mut vault).into_iter().filter(|(_, row)| row.kind == kinds::OUTCOME || row.kind == kinds::OPT_IN).collect();
    assert_eq!(claims.len(), 2, "the opt-in and the answer, once each");
    assert!(claims.iter().all(|(_, row)| row.place == home()), "both sit at the event's place");
    let reader = vault.let_in("reader", None);
    vault.give(Holder::person(reader.person), None, &[powers::READ], core_grant::Reach::At(inner));
    let shown: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, &RowKey::by_id(TABLE_ENTITY, event), inner);
    assert!(shown.is_none(), "the reader is not shown the event");
    for kind in [kinds::OUTCOME, kinds::OPT_IN] {
        let rows: Vec<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_BY_KIND, &KindSelection { kind: kind.clone(), limit: 0 }, inner);
        assert!(rows.is_empty(), "{kind}: no claim by its kind");
    }
    for (key, _) in &claims {
        let row: Option<SeenRow> = vault.done_by(Some(reader.key.clone()), memory_verbs::READ_ROW, key, inner);
        assert!(row.is_none(), "no claim by its key");
    }
}
