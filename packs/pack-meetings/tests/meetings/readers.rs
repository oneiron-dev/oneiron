//! What a reader is shown, and what an erase takes.

use super::*;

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
