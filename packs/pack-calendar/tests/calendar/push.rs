//! Sentence 5 of the gate and the doors of the push: an event written to the calendar of an account through the
//! port `calendar.wire`, its pending state, the look-up that settles it and the echo that writes nothing.

use crate::set_up::*;
use crate::wire_filler::{FILLER, GARBLED, PUTS, PUTS_SENT};
use core_gate::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach};
use core_gate::{Receipt, ReceiptEnd};
use pack_calendar::forms::{AccountArgs, AccountSeen, EventPut, EventPutOutput, EventRef, StatusSaid, PushArgs, PushOutput, PushRef, PushRow, PushState, ReviewList, ReviewRef};
use pack_calendar::{declaration, body, kinds, verbs, words};
use proofs_host::{Build, Vault, refused};

const PLANNED_UID: &str = "planning-0001@example.com";

/// A vault with the pack and the tests' filler, one account attached BOTH WAYS, and one event made by hand.
fn opened_with_an_account_both_ways_and_an_event() -> (Vault, Id, Id) {
    opened_with_an_account_both_ways_at("/calendars/team-0001/")
}

fn planned() -> EventPut {
    timed(PLANNED_UID, "planning of the quarter", clock(2026, 3, 5, 14, 0), clock(2026, 3, 5, 15, 0))
}

fn opened_with_an_account_both_ways_at(calendar: &str) -> (Vault, Id, Id) {
    let (filler_declaration, filler) = crate::wire_filler::filler();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(filler_declaration.clone(), filler));
    vault.install(&declaration());
    vault.install(&filler_declaration);
    let attached: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &AccountArgs { connector: FILLER, system: TEAM.to_owned(), calendar: calendar.to_owned(), read_only: false, own_address: None });
    let made: EventPutOutput = put(&mut vault, &planned());
    (vault, attached.account, made.event)
}

/// Every request to put the far calendar was SENT, the refused ones too: no row while it was sent none.
fn puts_sent(vault: &mut Vault) -> Vec<u32> {
    stored(vault).into_iter().filter(|(key, _)| key.table == PUTS_SENT).filter_map(|(_, row)| row.read::<u32>()).collect()
}

/// What a caller names when it asks for a push: the event's version as it reads it now, and the revision the
/// destination holds as the event's passports of the account's system say it (none: nothing is there).
fn approval(vault: &mut Vault, event: Id, account: Id) -> PushArgs {
    let seen = read(vault, event);
    PushArgs { event, account, version: seen.version, destination_revision: seen.passports.iter().filter(|passport| passport.present).map(|passport| passport.revision).max() }
}

/// The Owner's push up to the commit of its own act and NO further: done at once, or held for his confirm and
/// then resumed by single ticks until the push's own receipt. The receipts of those ticks, in their order.
fn committed(vault: &mut Vault, named: &PushArgs) -> Vec<Receipt> {
    match vault.owner_answer(verbs::PUSH, named, home()) {
        CallAnswer::Done { receipt, .. } => vec![receipt],
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let mut all = Vec::new();
            for _ in 0..8 {
                let report = vault.tick_reports(1).remove(0);
                assert!(report.refused.is_empty(), "{:?}", report.refused);
                let applied = report.receipts.iter().any(|told| told.call == receipt.call && told.end == ReceiptEnd::Applied);
                all.extend(report.receipts);
                if applied {
                    return all;
                }
            }
            panic!("the held push is applied within eight ticks of the Owner's confirm: {all:?}")
        }
        other => panic!("the Owner's push is done or held for his confirm: {other:?}"),
    }
}

/// The word an Owner's push ends in when it is refused, at once or after his confirm.
fn refused_push(vault: &mut Vault, named: &PushArgs) -> Vec<core_pack_api::base::register::Name> {
    match vault.owner_answer(verbs::PUSH, named, home()) {
        CallAnswer::Held { .. } => vault.confirm_every_open_ask().1.into_iter().map(|refusal| refusal.word).collect(),
        other => vec![refused(other).word],
    }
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
    let named = approval(vault, event, account);
    let answer = vault.owner_answer(verbs::PUSH, &named, home());
    vault.done_or_confirmed(answer, &verbs::PUSH);
    // The ticks that run the try of the pack's own work: the text is handed to the connector.
    vault.ticks(8);
}

/// Sentence 5. `calendar.push`, then a close before the outcome, a reopen and a tick: the push is pending and no
/// passport stands, the look-up settles it and states the passport, and the filler saw exactly one put; the late
/// echo of our own text writes nothing. NOT PASSED in one clause (need CAL-N1): the passport the look-up states is
/// a claim of the pack's own act, which Memory holds for approval at its birth, so it waits until the Owner's
/// settle; the test says so where it reads it.
#[test]
fn calendar_push_then_a_close_before_the_outcome_a_reopen_and_a_tick_the_push_is_pending_the_look_up_settles_it_the_filler_saw_exactly_one_put_and_the_late_echo_of_our_own_text_writes_nothing() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    // THE INTENT STANDS BEFORE THE WRITE: the push's own act commits its row, pending, and the service was sent
    // no request to put. In the receipts the push comes before the try of the work, and the try before the put.
    let named = approval(&mut vault, event, account);
    let receipts = committed(&mut vault, &named);
    let place_of = |verb: &core_pack_api::base::register::Name| receipts.iter().position(|receipt| &receipt.verb == verb && receipt.end == ReceiptEnd::Applied);
    let push_at = place_of(&verbs::PUSH).expect("the push is applied");
    assert!(place_of(&verbs::PUSH_WRITE).is_none_or(|write_at| write_at > push_at), "the intent is committed before the try that writes: {receipts:?}");
    let pending = push_rows(&mut vault);
    assert!(pending.len() == 1 && pending[0].state == PushState::Asked && pending[0].settled_at.is_none() && pending[0].work.is_some() && pending[0].event_version == Some(named.version), "the push is pending, bound to the approved version: {pending:?}");
    if place_of(&verbs::PUSH_WRITE).is_none() {
        assert!(puts_sent(&mut vault).is_empty() && pending[0].handed_at.is_none(), "with the intent committed and no try run yet, the service was sent no put");
    }
    // The ticks that run the try: the service is sent ONE request to put and takes it.
    vault.ticks(8);
    assert_eq!((puts_sent(&mut vault), puts_seen(&mut vault)), (vec![1], vec![1]), "the connector was asked to put once");
    let pending = push_rows(&mut vault);
    assert!(pending.len() == 1 && pending[0].state == PushState::Asked && pending[0].handed_at.is_some() && pending[0].settled_at.is_none(), "the service took the put and its outcome is not known: the push is pending: {pending:?}");
    assert!(read(&mut vault, event).passports.is_empty(), "no passport is stated before the outcome is known");
    // A second push while the outcome is not known sends nothing.
    let again = approval(&mut vault, event, account);
    assert_eq!(refused_push(&mut vault, &again), vec![words::PUSH_PENDING], "a push whose outcome is not known is not sent again");
    assert_eq!(puts_sent(&mut vault), vec![1], "counted at the service: every request it was sent, the refused ones too");

    // The close AFTER the service took the put and BEFORE its outcome is read, the reopen, ticks that give the
    // work every chance of another try, and the tick that fires the look-up.
    vault.reopen();
    vault.ticks(8);
    assert_eq!(puts_sent(&mut vault), vec![1], "after the reopen no second request to put was sent");
    let fired = vault.tick_after(901_000);
    let settled: Vec<_> = fired.receipts.iter().filter(|receipt| receipt.verb == verbs::PUSH_SETTLE && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).map(|receipt| receipt.word.clone()).collect();
    assert_eq!(settled, vec![Some(words::PUSHED)], "the look-up ran once, as the pack's own act: {fired:?}");
    let rows = push_rows(&mut vault);
    assert!(rows.len() == 1 && rows[0].state == PushState::Settled && rows[0].settled_at.is_some(), "the look-up settled the push: {rows:?}");
    assert_eq!((puts_sent(&mut vault), puts_seen(&mut vault)), (vec![1], vec![1]), "the filler saw exactly one put, counting every request it was sent");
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
    let named = approval(&mut vault, event, account);
    assert_eq!(refused_push(&mut vault, &named), vec![words::REVISION_BEHIND]);
    vault.ticks(8);
    assert!(puts_sent(&mut vault).is_empty() && push_rows(&mut vault).is_empty(), "no put, nothing pending");
}

/// An account that is attached read only takes no push; and a look-up that finds another text under the UID ends
/// the push as a conflict, with nothing sent again.
#[test]
fn a_read_only_account_takes_no_push_and_a_look_up_that_finds_another_text_ends_the_push_as_a_conflict() {
    let (mut vault, read_only) = opened_with_an_account();
    let made: EventPutOutput = put(&mut vault, &planned());
    let named = approval(&mut vault, made.event, read_only);
    assert_eq!(refused_push(&mut vault, &named), vec![words::ACCOUNT_READ_ONLY]);

    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    pushed(&mut vault, event, account);
    // Another writer's text takes the place of ours at the service before the look-up.
    far_holds(&mut vault, false, &[PLANNED_UID]);
    let looked: PushOutput = owner(&mut vault, verbs::PUSH_SETTLE, &PushRef { event, account });
    assert_eq!(looked.state, PushState::Differs);
    assert!(read(&mut vault, event).passports.is_empty(), "no passport is stated for a text the service does not hold");
    vault.ticks(8);
    assert_eq!(puts_sent(&mut vault), vec![1], "nothing is sent again");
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

/// A reply that cannot be read: the service took the put and its answer does not read as the port's form. The
/// intent stands, pending; no second request to put is sent, before the close or after the reopen; the look-up
/// settles the push by what the service holds.
#[test]
fn a_put_whose_answer_cannot_be_read_leaves_the_push_pending_no_second_put_is_sent_and_the_look_up_settles_it() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_at(&format!("{GARBLED}team-0001/"));
    pushed(&mut vault, event, account);
    assert_eq!((puts_sent(&mut vault), puts_seen(&mut vault)), (vec![1], vec![1]), "the service took the one put");
    let pending = push_rows(&mut vault);
    assert!(pending.len() == 1 && pending[0].state == PushState::Asked && pending[0].handed_at.is_some(), "the answer did not read: the intent stands: {pending:?}");
    vault.reopen();
    vault.ticks(8);
    vault.tick_after(901_000);
    let rows = push_rows(&mut vault);
    assert!(rows.len() == 1 && rows[0].state == PushState::Settled, "the look-up settled the push by its intent: {rows:?}");
    assert_eq!(puts_sent(&mut vault), vec![1], "no second write started");
}

/// The approval names what it approves. A push held for the Owner's yes and approved AFTER the event changed
/// sends nothing and ends in the pack's word; so does a push that names an older version, and one that names
/// another revision at the destination than the one that stands there.
#[test]
fn a_push_approved_after_the_event_changed_sends_nothing_and_ends_in_calendar_event_changed_and_one_over_another_destination_revision_ends_in_calendar_destination_changed() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    let named = approval(&mut vault, event, account);
    // The event changes between the request and the approval (a held push), or before the request (a stale one).
    let ended = match vault.owner_answer(verbs::PUSH, &named, home()) {
        CallAnswer::Held { held, .. } => {
            let _: EventPutOutput = put(&mut vault, &EventPut { summary: "planning of the quarter, moved to the large room".to_owned(), ..planned() });
            vault.answer_the_ask_of(held);
            vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word).collect::<Vec<_>>()
        }
        CallAnswer::Done { .. } => {
            // The Owner's own push went with no ask: the event changes before the try, and the try hands nothing over.
            let _: EventPutOutput = put(&mut vault, &EventPut { summary: "planning of the quarter, moved to the large room".to_owned(), ..planned() });
            let withdrawn: Vec<_> = vault.ticks(8).into_iter().filter(|receipt| receipt.verb == verbs::PUSH_WRITE).map(|receipt| receipt.word).collect();
            assert_eq!(withdrawn, vec![Some(words::PUSH_WITHDRAWN)], "the try of a push whose event changed hands nothing over");
            assert_eq!(push_rows(&mut vault).iter().map(|row| row.state).collect::<Vec<_>>(), vec![PushState::Withdrawn]);
            refused_push(&mut vault, &named)
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(ended, vec![words::EVENT_CHANGED], "the push of a version that is no longer the event's sends nothing");
    vault.ticks(8);
    assert!(puts_sent(&mut vault).is_empty(), "the service was sent no request to put");
    assert!(!vault.tables_holding(b"moved to the large room").iter().any(|table| table.starts_with("caldavstandin.")), "the newer text did not leave");
    vault.reopen();

    // The destination: the caller names a revision there that the vault does not hold.
    let other = PushArgs { destination_revision: Some(7), ..approval(&mut vault, event, account) };
    assert_eq!(refused_push(&mut vault, &other), vec![words::DESTINATION_CHANGED]);
    vault.ticks(8);
    assert!(puts_sent(&mut vault).is_empty(), "the service was sent no request to put");
}

/// The same for a push that is HELD: a member holds `calendar.push` by a Grant that names it, her push is a send
/// and waits for the Owner's yes. The event changes while it waits; the yes then sends nothing, and the act ends in
/// `calendar.event_changed`. With the event as she read it, her approved push is handed over once.
#[test]
fn a_members_push_held_for_the_owners_yes_and_approved_after_the_event_changed_sends_nothing_and_ends_in_calendar_event_changed() {
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    let member = vault.let_in("a member who pushes", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::PUSH], Reach::At(home()));
    let named = approval(&mut vault, event, account);
    let answer = vault.call_as(&member.key, verbs::PUSH, &named, home());
    let CallAnswer::Held { held, .. } = answer else { panic!("a member's push is a send and asks: {answer:?}") };
    let _: EventPutOutput = put(&mut vault, &EventPut { summary: "planning of the quarter, moved to the large room".to_owned(), ..planned() });
    vault.answer_the_ask_of(held);
    let ended: Vec<_> = vault.ticks_and_refusals(8).1.into_iter().map(|refusal| refusal.word).collect();
    assert_eq!(ended, vec![words::EVENT_CHANGED], "the yes to a push of an event that changed since sends nothing");
    assert!(puts_sent(&mut vault).is_empty() && push_rows(&mut vault).is_empty(), "no request to put, no intent");

    // She reads the event again and asks again: the Owner's yes to THAT version hands its text over, once.
    let named = approval(&mut vault, event, account);
    let answer = vault.call_as(&member.key, verbs::PUSH, &named, home());
    let CallAnswer::Held { held, .. } = answer else { panic!("a member's push is a send and asks: {answer:?}") };
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    assert_eq!(puts_sent(&mut vault), vec![1], "one yes, one request to put");
    let far = vault.tables_holding(b"moved to the large room");
    vault.reopen();
    assert!(far.iter().any(|table| table.starts_with("caldavstandin.")), "the approved version is what the service holds: {far:?}");
}

/// The echo's evidence outlives a conflict (the old pull request 10364; old `crates/oneiron/src/calendar/
/// connectors/outbound.rs`, the replay's proof). The pack pushes the event as cancelled; another writer's text
/// stands under the UID when the look-up reads, so the push ends as a conflict; the person takes the event up
/// again here. Then a LATE COPY of that exact cancelled write shows at the service. It is the pack's own text and
/// no word of an organiser: the pull writes nothing for it, and the event is not cancelled.
#[test]
fn after_a_sequence_conflict_the_late_copy_of_the_packs_own_cancelled_write_is_known_as_its_own_and_cancels_nothing() {
    use crate::wire_filler::{FAR, Far, SET};
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    admit(&mut vault, account);
    let _: EventPutOutput = owner(&mut vault, verbs::EVENT_CANCEL, &EventRef { event });
    pushed(&mut vault, event, account);
    let ours: Far = stored(&mut vault).into_iter().find(|(key, _)| key.table == FAR).and_then(|(_, row)| row.read()).expect("the far calendar holds the write");
    assert!(ours.resources.len() == 1 && String::from_utf8_lossy(&ours.resources[0].2).contains("STATUS:CANCELLED\r\n"), "the pack's own write says the event is cancelled");
    // The sequence conflict: another writer's text stands under the UID when the look-up reads.
    far_holds(&mut vault, false, &[PLANNED_UID]);
    let looked: PushOutput = owner(&mut vault, verbs::PUSH_SETTLE, &PushRef { event, account });
    assert_eq!(looked.state, PushState::Differs);
    // The person takes the event up again here: it is confirmed.
    let _: EventPutOutput = put(&mut vault, &planned());
    assert_eq!(read(&mut vault, event).status, StatusSaid::Confirmed);
    // The late copy of that exact cancelled write.
    let _: Far = owner(&mut vault, SET, &ours);
    let before: Vec<_> = stored_content(&mut vault).into_iter().filter(|(key, _, _)| key.table != kinds::ACCOUNT).collect();
    let late = pull(&mut vault, account);
    assert_eq!((late.listed, late.import.unchanged, late.import.proposed, late.import.updated, late.import.landed), (1, 1, 0, 0, 0), "the late copy is the pack's own text: {late:?}");
    let after: Vec<_> = stored_content(&mut vault).into_iter().filter(|(key, _, _)| key.table != kinds::ACCOUNT).collect();
    assert_eq!(after, before, "the late copy wrote no row of the event: no claim, no passport, no kept text");
    let seen = read(&mut vault, event);
    assert!(seen.status == StatusSaid::Confirmed && !seen.proposed, "the event is not cancelled by the pack's own late text: {seen:?}");
}

/// The chief's rule of landing 61 for the push itself: its caller names the EVENT'S row in the frame's `binds` (the
/// push's work binds its hand-over to that row). The push is held; the event changes before the yes; the yes runs
/// nothing (`gate.envelope_changed`): no intent, no request to put. With the event unchanged, the push named so is
/// handed over once under its one yes.
#[test]
fn a_held_push_that_names_the_events_row_runs_nothing_at_the_yes_when_that_row_changed_and_is_handed_over_once_when_it_stood() {
    use core_pack_api::ActInput;
    let (mut vault, account, event) = opened_with_an_account_both_ways_and_an_event();
    let member = vault.let_in("a member who pushes", Some(home()));
    vault.give(Holder::person(member.person), None, &[verbs::PUSH], Reach::At(home()));
    let naming = |named: &PushArgs| ActInput { args: postcard::to_allocvec(named).expect("plain data"), binds: vec![entity_key(named.event)], ..ActInput::default() };
    let named = approval(&mut vault, event, account);
    let answer = vault.call(Some(member.key.clone()), verbs::PUSH, naming(&named), home());
    let CallAnswer::Held { held, .. } = answer else { panic!("a member's push is a send and asks: {answer:?}") };
    let _: EventPutOutput = put(&mut vault, &EventPut { summary: "planning of the quarter, moved to the large room".to_owned(), ..planned() });
    vault.answer_the_ask_of(held);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    // The held push is dropped by the Gate with its own word; the body did not run (its own check would have
    // refused with `calendar.event_changed`).
    let of_the_push: Vec<_> = receipts.iter().filter(|receipt| receipt.verb == verbs::PUSH).map(|receipt| (receipt.end, receipt.word.as_ref().map(|word| word.to_string()))).collect();
    assert_eq!(of_the_push, vec![(ReceiptEnd::Dropped, Some("gate.envelope_changed".to_owned()))], "the named row changed between the ask and the yes: the yes runs nothing");
    assert!(refusals.is_empty(), "{refusals:?}");
    assert!(puts_sent(&mut vault).is_empty() && push_rows(&mut vault).is_empty(), "no request to put, no intent");

    let named = approval(&mut vault, event, account);
    let answer = vault.call(Some(member.key.clone()), verbs::PUSH, naming(&named), home());
    let CallAnswer::Held { held, .. } = answer else { panic!("a member's push is a send and asks: {answer:?}") };
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    assert_eq!(puts_sent(&mut vault), vec![1], "one yes, one request to put");
    assert!(vault.open_asks().is_empty(), "and no second ask");
}
