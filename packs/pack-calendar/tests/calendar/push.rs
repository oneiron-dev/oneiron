//! Sentence 5 of the gate and the doors of the push: an event written to the calendar of an account through the
//! port `calendar.wire`, its pending state, the look-up that settles it and the echo that writes nothing.

use crate::set_up::*;
use crate::wire_filler::{FILLER, PUTS};
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use pack_calendar::forms::{AccountArgs, AccountSeen, EventPutOutput, PushArgs, PushOutput, PushRow, PushState, ReviewList, ReviewRef};
use pack_calendar::{declaration, body, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};

const PLANNED_UID: &str = "planning-0001@example.com";

/// A vault with the pack and the tests' filler, one account attached BOTH WAYS, and one event made by hand.
fn opened_with_an_account_both_ways_and_an_event() -> (Vault, Id, Id) {
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { connector: FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: false, own_address: None });
    let made: EventPutOutput = put(&mut vault, &timed(PLANNED_UID, "planning of the quarter", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    (vault, attached.account, made.event)
}

/// The count the far calendar keeps of the puts it took: no row while it took none.
fn puts_seen(vault: &mut Vault) -> Vec<u32> {
    stored(vault).into_iter().filter(|(key, _)| key.table == PUTS).filter_map(|(_, row)| row.read::<u32>()).collect()
}

fn push_rows(vault: &mut Vault) -> Vec<PushRow> {
    stored(vault).into_iter().filter(|(key, _)| key.table == kinds::PUSH_STATE).filter_map(|(_, row)| row.read_in_form().ok()).collect()
}

/// The Owner's push: his own act, done at once or after his own confirm, applied once.
fn pushed(vault: &mut Vault, event: Id, account: Id) {
    let answer = vault.owner_answer(verbs::PUSH, &PushArgs { event, account }, home());
    vault.done_or_confirmed(answer, &verbs::PUSH);
}

/// Sentence 5. `calendar.push`, then a close before the outcome, a reopen and a tick: the push is pending and no
/// passport stands, the look-up settles it and states the passport, and the filler saw exactly one put; the late
/// echo of our own text writes nothing. NOT PASSED in one clause (need CAL-N1): the passport the look-up states is
/// a claim of the pack's own act, which Memory holds for approval at its birth, so it waits until the Owner's
/// settle; the test says so where it reads it.
#[test]
fn calendar_push_then_a_close_before_the_outcome_a_reopen_and_a_tick_the_push_is_pending_the_look_up_settles_it_the_filler_saw_exactly_one_put_and_the_late_echo_of_our_own_text_writes_nothing() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    pushed(&mut vault, event, account);
    assert_eq!(puts_seen(&mut vault), vec![1], "the connector was asked to put once");
    let pending = push_rows(&mut vault);
    assert!(pending.len() == 1 && pending[0].state == PushState::Asked && pending[0].settled_at.is_none(), "the push is pending: {pending:?}");
    assert!(read(&mut vault, event).passports.is_empty(), "no passport is stated before the outcome is known");
    // A second push while the outcome is not known sends nothing.
    let again = vault.owner_answer(verbs::PUSH, &PushArgs { event, account }, home());
    let again = match again {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word).collect::<Vec<_>>(),
        other => vec![refused(other).word],
    };
    assert_eq!(again, vec![words::PUSH_PENDING], "a push whose outcome is not known is not sent again");
    assert_eq!(puts_seen(&mut vault), vec![1]);

    // The close before the outcome, the reopen, and the tick that fires the look-up.
    vault.reopen();
    let fired = vault.tick_after(901_000);
    let settled: Vec<_> = fired.receipts.iter().filter(|receipt| receipt.verb == verbs::PUSH_SETTLE && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).map(|receipt| receipt.word.clone()).collect();
    assert_eq!(settled, vec![Some(words::PUSHED)], "the look-up ran once, as the pack's own act: {fired:?}");
    let rows = push_rows(&mut vault);
    assert!(rows.len() == 1 && rows[0].state == PushState::Settled && rows[0].settled_at.is_some(), "the look-up settled the push: {rows:?}");
    assert_eq!(puts_seen(&mut vault), vec![1], "the filler saw exactly one put");
    let seen = read(&mut vault, event);
    let passport = &seen.passports[0];
    assert!(seen.passports.len() == 1 && passport.system == TEAM && passport.uid == PLANNED_UID && passport.outbound && passport.present && passport.revision == rows[0].sequence && passport.content_hash == rows[0].content_hash, "the passport is stated when the push is settled: {seen:?}");
    // NOT PASSED: CAL-N1. The passport is the pack's own act's claim and waits for the Owner's approval.
    assert!(!passport.admitted, "until the core's CAL-N1 the passport of a push waits for approval");

    // The late echo of our own text: the next pull lists and fetches the resource the push wrote, and writes nothing.
    let before = stored_content(&mut vault);
    let echo = pull(&mut vault, account);
    assert_eq!((echo.listed, echo.fetched, echo.import.unchanged, echo.import.proposed, echo.import.updated, echo.import.landed), (1, 1, 1, 0, 0, 0), "{echo:?}");
    let after: Vec<_> = stored_content(&mut vault).into_iter().filter(|(key, _, _)| key.table != kinds::ACCOUNT).collect();
    assert_eq!(after, before.into_iter().filter(|(key, _, _)| key.table != kinds::ACCOUNT).collect::<Vec<_>>(), "the echo wrote no row of an event");

    // The Owner's approval admits the passport and the text the service holds; the echo still writes nothing.
    let waiting: ReviewList = owner(&mut vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() });
    assert_eq!(waiting.events, vec![event]);
    settle_system(&mut vault, TEAM);
    let admitted = read(&mut vault, event);
    assert!(admitted.passports.len() == 1 && admitted.passports[0].admitted && admitted.passports[0].outbound && !admitted.proposed, "{admitted:?}");
    assert_eq!(pull(&mut vault, account).import.unchanged, 1);
}

/// The echo that arrives BEFORE the look-up: a pull between the push and its settle reads the pack's own text at
/// the service and writes nothing for it (the pending push is the evidence; the old pull request 10364).
#[test]
fn a_pull_between_a_push_and_its_look_up_reads_the_packs_own_text_and_writes_nothing() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    pushed(&mut vault, event, account);
    let early = pull(&mut vault, account);
    assert_eq!((early.listed, early.import.unchanged, early.import.proposed), (1, 1, 0), "{early:?}");
    let seen = read(&mut vault, event);
    assert!(!seen.proposed && seen.passports.is_empty(), "the echo proposed nothing: {seen:?}");
}

/// The condition "unchanged since it was read": a text at the service that the vault has not read is not written
/// over. The far calendar holds another text under the event's UID: the push is refused, the connector is asked
/// for no put, and nothing is pending.
#[test]
fn a_push_over_a_text_the_vault_has_not_read_is_refused_and_the_connector_is_asked_for_no_put() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    far_holds(&mut vault, false, &[PLANNED_UID]);
    let answer = vault.owner_answer(verbs::PUSH, &PushArgs { event, account }, home());
    let ended = match answer {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word).collect::<Vec<_>>(),
        other => vec![refused(other).word],
    };
    assert_eq!(ended, vec![words::REVISION_BEHIND]);
    assert!(puts_seen(&mut vault).is_empty() && push_rows(&mut vault).is_empty(), "no put, nothing pending");
}

/// An account that is attached read only takes no push; and a look-up that finds another text under the UID ends
/// the push as a conflict, with nothing sent again.
#[test]
fn a_read_only_account_takes_no_push_and_a_look_up_that_finds_another_text_ends_the_push_as_a_conflict() {
    let (mut vault, read_only) = opened_with_an_account();
    let made: EventPutOutput = put(&mut vault, &timed(PLANNED_UID, "planning of the quarter", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0)));
    let answer = vault.owner_answer(verbs::PUSH, &PushArgs { event: made.event, account: read_only }, home());
    let ended = match answer {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word).collect::<Vec<_>>(),
        other => vec![refused(other).word],
    };
    assert_eq!(ended, vec![words::ACCOUNT_READ_ONLY]);

    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    pushed(&mut vault, event, account);
    // Another writer's text takes the place of ours at the service before the look-up.
    far_holds(&mut vault, false, &[PLANNED_UID]);
    let looked: PushOutput = owner(&mut vault, verbs::PUSH_SETTLE, &PushArgs { event, account });
    assert_eq!(looked.state, PushState::Differs);
    assert!(read(&mut vault, event).passports.is_empty(), "no passport is stated for a text the service does not hold");
    assert_eq!(puts_seen(&mut vault), vec![1], "nothing is sent again");
}

/// The erase of an event that was pushed: the push's row, the passport the look-up stated and the kept text of
/// what the service holds go in the erase's one commit, and no row or large bytes of the vault keep a word of the
/// event. (The stand-in's own table is the far service: what was written there is outside the vault.)
#[test]
fn the_erase_of_a_pushed_event_takes_the_pushs_row_its_passport_and_the_kept_text_in_the_erases_commit() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    pushed(&mut vault, event, account);
    vault.tick_after(901_000);
    let rows = stored(&mut vault);
    let before: Vec<_> = rows.iter().map(|(key, _)| key.clone()).filter(|key| is_content(key) && key.key.starts_with(&event.to_stored())).collect();
    for table in ["calendar.push_state", "calendar.source_text", "memory.claim", "memory.entity"] {
        assert!(before.iter().any(|key| key.table.as_str() == table), "a row of {table} stands under the event before its erase: {before:?}");
    }
    let large = vault.large_bytes_holding(b"SUMMARY:planning of the quarter\r\n");
    vault.reopen();
    assert!(large.iter().any(|tables| tables.contains("calendar.source_text")), "the text the service holds is kept exact: {large:?}");
    vault.erase_confirmed(&entity_key(event), home());
    let erase = (0..8).find_map(|_| vault.ticks(1).into_iter().find(|receipt| receipt.changed.contains(&entity_key(event)))).expect("the erase is committed within eight ticks");
    let missed: Vec<_> = before.iter().filter(|key| !erase.changed.contains(key)).collect();
    assert!(missed.is_empty(), "the ONE receipt of the erase names every key that stood under the event; it missed {missed:?}");
    let left: Vec<_> = stored(&mut vault).into_iter().map(|(key, _)| key).filter(|key| before.contains(key)).collect();
    assert!(left.is_empty(), "right after the erase's commit none of them is stored: {left:?}");
    vault.ticks(8);
    for words in [&b"planning of the quarter"[..], PLANNED_UID.as_bytes()] {
        let left: Vec<_> = vault.tables_holding(words).into_iter().filter(|table| !table.starts_with("caldavstandin.")).collect();
        vault.reopen();
        assert!(left.is_empty(), "{:?} is still in {left:?}", String::from_utf8_lossy(words));
        let left = vault.large_bytes_holding(words);
        vault.reopen();
        assert!(left.is_empty(), "{:?} is still in the large bytes of {left:?}", String::from_utf8_lossy(words));
    }
}

/// Sentence 5's last clause, with the owner's ruling: the account has the Owner's standing admission (the import
/// Setting at its row), and the passport the look-up states is settled at its birth: admitted, with nothing left
/// for a review; the echo of the pack's own text writes nothing.
#[test]
fn with_the_owners_admission_of_the_account_the_passport_the_look_up_states_is_settled_at_its_birth() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    admit(&mut vault, account);
    pushed(&mut vault, event, account);
    assert!(read(&mut vault, event).passports.is_empty(), "the push is pending");
    vault.reopen();
    vault.tick_after(901_000);
    let seen = read(&mut vault, event);
    assert!(seen.passports.len() == 1 && seen.passports[0].admitted && seen.passports[0].outbound && seen.passports[0].present && !seen.proposed, "the look-up settled the push and its passport is admitted: {seen:?}");
    let waiting: ReviewList = owner(&mut vault, verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() });
    assert!(waiting.events.is_empty(), "nothing waits for a review");
    assert_eq!(puts_seen(&mut vault), vec![1], "the filler saw exactly one put");
    let echo = pull(&mut vault, account);
    assert_eq!((echo.listed, echo.import.unchanged, echo.import.proposed, echo.import.updated), (1, 1, 0, 0), "{echo:?}");
}
