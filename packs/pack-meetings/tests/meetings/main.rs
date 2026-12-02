//! The meetings pack in a real, rooted vault through the base host and the Gate: install, call and tick only. Each
//! sentence of the pack's gate (its brief, section 6) that this build can prove is one test, named as the sentence.
//! Every test runs against a test pack IN THE PLACE OF `calendar` (`calendar_stand_in`), which has not landed.

mod calendar_stand_in;
mod record_place;

use calendar_stand_in::{AttendeeSaid, EventPut, EventPutOutput};
use pack_meetings::calendar_forms::{OriginSaid, TimeKindSaid};
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{ClaimBody, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use pack_meetings::forms::{BriefSeen, Evidence, EventRef, MeetingReason, MeetingSeen, OptIn, OptInStated, Outcome, OutcomeAnswer, OutcomeEvidence, OutcomeSeen, OutcomeStated, WatchRow};
use pack_meetings::{declaration, jobs, kinds, receipts, verbs, words};
use proofs_host::{Build, Vault, done, refused};

const TEST: Purpose = Purpose::new("meetings.real_vault_test");
const MINUTE: u64 = 60;
const HOUR: u64 = 3_600;

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home"]))
}

/// A rooted vault with the stand-in of `calendar` and the pack, each installed by the core's verb and one tick.
fn vault() -> Vault {
    let build = Build::default().with_pack(calendar_stand_in::declaration(), calendar_stand_in::body()).with_pack(declaration(), pack_meetings::body());
    let mut vault = Vault::open(build);
    vault.install(&calendar_stand_in::declaration());
    vault.install(&declaration());
    vault
}

/// An event starting `in_secs` from now, one hour long, with these attendees: `calendar.event.put`'s own form.
fn put_event(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let start = vault.now() / 1_000 + in_secs;
    let put = EventPut {
        uid: Some(uid.into()),
        origin: Some(OriginSaid::Native),
        summary: "Quarterly review of the orchard lease".into(),
        description: "Bring the pruning figures".into(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: calendar_stand_in::wall(start),
        end: Some(calendar_stand_in::wall(start + HOUR)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: attendees.iter().map(|who| AttendeeSaid { who: who.to_string(), role: "req-participant".into(), partstat: "needs-action".into() }).collect(),
        meeting_link: None,
        evidence: Vec::new(),
    };
    let put: EventPutOutput = vault.owner(calendar_stand_in::PUT, &put, home());
    put.event
}

/// The test pack's cancel or absence of the event.
/// The core's word for a claim of a pack's kind taken by the core's generic verbs (need CLAIM-KIND-DOOR, landed).
const PACKS_KIND: &str = "gate.row_of_a_packs_kind";
/// The word for a caller whose Grants hold no power for the verb at the place.
const NO_POWER_WORD: &str = "grant.missing_power";

/// A connected calendar account; when `admitted`, the Owner HIMSELF admits it (page 22: `setting.set_at_row` at the
/// account's row of `calendar.import.settles`), so what calendar imports from it lands settled at birth.
fn account(vault: &mut Vault, label: &str, admitted: bool) -> Id {
    use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
    let account: Id = vault.owner(calendar_stand_in::ACCOUNT_PUT, &label.to_string(), home());
    if admitted {
        let at = RowSlot { key: calendar_stand_in::IMPORT_SETTLES, kind: calendar_stand_in::ACCOUNT, row: RowKey::by_id(TABLE_ENTITY, account), person: None };
        done(vault.owner_answer(SET_AT_ROW, &RowSlotValue { at, value: core_pack_api::decls::setting::Value::Bool(true) }, home()), &SET_AT_ROW);
    }
    account
}

/// The Owner's hex id: an attendee calendar counts as the vault's own.
fn owner_hex(vault: &mut Vault) -> String {
    vault.owner_person().0.to_hex()
}

fn cancel(vault: &mut Vault, verb: core_pack_api::base::register::Name, event: Id) {
    let _: EventPutOutput = vault.owner(verb, &EventRef { event }, home());
}

/// Every stored row, by the scan after a close; the vault is opened again after it.
fn scan(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows
}

fn rows_of_kind(vault: &mut Vault, kind: &core_pack_api::base::register::Name) -> Vec<(RowKey, Row)> {
    scan(vault).into_iter().filter(|(_, row)| &row.kind == kind).collect()
}

/// The pack's own applied firings of a job, by the word they ended in.
fn fired(receipts: &[Receipt], job: &core_pack_api::base::register::Name, word: &core_pack_api::base::register::Name) -> usize {
    receipts.iter().filter(|r| &r.verb == job && r.end == ReceiptEnd::Applied && r.actor.kind == HolderKind::Pack && r.word.as_ref() == Some(word)).count()
}

/// The Owner opts the event in: the watch is armed in the opt-in's own commit (no tick, no call of the watch).
fn opt_in(vault: &mut Vault, event: Id) {
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: true }, home());
}

/// An event the Owner opted in: a meeting by the test (MEET-N4: no attendee is shown outside the vault yet).
fn meeting(vault: &mut Vault, uid: &str, in_secs: u64, attendees: &[&str]) -> Id {
    let event = put_event(vault, uid, in_secs, attendees);
    vault.ticks(2);
    opt_in(vault, event);
    event
}

/// The key of the believed `calendar.status` claim about the event, as the stand-in wrote it.
fn status_claim(vault: &mut Vault, event: Id) -> RowKey {
    scan(vault).into_iter().find(|(_, row)| row.kind.as_str() == "calendar.status" && row.read::<ClaimBody>().is_some_and(|c| c.subject.0 == event)).map(|(key, _)| key).expect("a status claim")
}

fn watch_of(vault: &mut Vault, event: Id) -> Option<WatchRow> {
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    scan(vault).into_iter().find(|(k, _)| k == &key).and_then(|(_, row)| row.read_in_form().ok())
}

/// Sentence 1, against the stand-in of calendar answering `attendee_outside` by calendar's published rule (an Owner's
/// hex id is the vault's own; everyone else is outside): an event whose only attendee is the Owner is no meeting and
/// arms nothing, nothing of this pack is about it, until the Owner opts it in (the watch in the opt-in's own commit);
/// an event with an attendee outside the vault is a meeting by that attendee and is watched with its brief armed.
#[test]
fn an_event_with_an_attendee_outside_the_vault_is_a_meeting_and_the_owner_alone_is_none_until_he_opts_it_in() {
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let alone = put_event(&mut vault, "uid-alone", 3 * HOUR, &[owner.as_str()]);
    let outside = put_event(&mut vault, "uid-outside", 3 * HOUR, &[owner.as_str(), "attendee-a@example.org"]);
    let mut receipts = vault.ticks(3);
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: alone }, home());
    assert_eq!((seen.meeting, seen.reasons), (false, vec![]), "the Owner alone is no meeting");
    assert!(watch_of(&mut vault, alone).is_none(), "no watch is written");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: outside }, home());
    assert_eq!((seen.meeting, seen.reasons), (true, vec![MeetingReason::Attendee]), "an attendee outside the vault makes a meeting");
    assert!(watch_of(&mut vault, outside).is_some_and(|w| w.brief_due_ms.is_some()), "it is watched, its brief armed");
    receipts.extend(vault.tick_after(26 * HOUR * 1_000).receipts);
    assert!(receipts.iter().filter(|r| r.verb == jobs::BRIEF_DELIVER || r.verb == jobs::OUTCOME_ASK).count() > 0, "the meeting's jobs fired");
    let marker = alone.to_stored();
    let about: Vec<_> = scan(&mut vault).into_iter().filter(|(key, row)| row.kind.as_str().starts_with("meetings.") && (key.key.starts_with(&marker) || row.body.windows(marker.len()).any(|w| w == marker))).collect();
    assert!(about.is_empty(), "no row of this pack is about the Owner's own event: {about:?}");
    opt_in(&mut vault, alone);
    assert!(watch_of(&mut vault, alone).is_some_and(|w| w.brief_due_ms.is_none()), "the opt-in's own commit wrote the watch");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: alone }, home());
    assert_eq!(seen.reasons, vec![MeetingReason::OptedIn]);
}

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

/// Each firing reads the event again and runs the one shared test: a move or a cancel told in the same tick as the
/// old moment ends the old firing done, with nothing written and no ask counted.
#[test]
fn a_firing_at_its_old_moment_after_a_move_or_a_cancel_writes_nothing_and_counts_no_ask() {
    let mut vault = vault();
    let cancelled = meeting(&mut vault, "uid-c", 2 * HOUR, &["ada@example.com"]);
    let due = watch_of(&mut vault, cancelled).and_then(|w| w.brief_due_ms).expect("armed");
    cancel(&mut vault, calendar_stand_in::CANCEL, cancelled);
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
    let mut vault = vault();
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
    switch(&mut vault, core_pack::verbs::SWITCH_ON);
    // Switched on again, past the brief's lapse and the question's moment: no firing about the erased row is refused.
    vault.tick_after(3 * HOUR * 1_000);
    let (_, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "no other refusal after the switch on: {refusals:?}");
}

/// The hearing (the brief, section 2): a cancel said before the start states `cancelled_pre_start` on the machine's
/// basis, its source the status claim, and no question is asked and no brief delivered for that meeting. NEED
/// MEET-N1: the claim the pack's own job states lands proposed (an outside writer may label only a tool's output or
/// an import, both held for approval), so the head reads it only after a person accepts it; not asserted here.
#[test]
fn a_cancel_heard_before_the_start_states_cancelled_pre_start_from_the_status_claim_and_no_question_is_asked() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-cancel", 2 * HOUR, &["ada@example.com"]);
    cancel(&mut vault, calendar_stand_in::CANCEL, event);
    let mut receipts = vault.ticks(3);
    let stated: Vec<String> = scan(&mut vault)
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::OUTCOME)
        .filter_map(|(_, row)| row.read::<ClaimBody>())
        .filter(|c| c.subject.0 == event)
        .map(|c| c.value.split(';').take(2).collect::<Vec<_>>().join(";"))
        .collect();
    assert_eq!(stated, vec!["cancelled_pre_start;machine".to_string()], "one outcome, on the machine's basis");
    // MEET-N1: the hearing's claim lands proposed; it is not in the head.
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(read.head_claim, None, "a proposed claim is not the head");
    // The same evidence cited again, by another call: still one outcome claim for the event and that row.
    let status = status_claim(&mut vault, event);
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
    cancel(&mut vault, calendar_stand_in::CANCEL, event);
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

/// A job's verb called by anyone but the pack's own firing is refused FIRST, by one word, before any lookup: the
/// Owner's call by hand of either job is refused alike for a watched meeting's key and for a key of no watch.
#[test]
fn a_call_by_hand_of_the_jobs_is_refused_alike_for_a_watched_key_and_for_none() {
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-hand", 2 * HOUR, &["ada@example.com"]);
    vault.tick_after(10 * MINUTE * 1_000);
    let key = RowKey::new(kinds::WATCH, [event.to_stored().as_slice(), b"/watch"].concat());
    let none = RowKey::new(kinds::WATCH, [Id::of(TEST, &[b"no event"]).to_stored().as_slice(), b"/watch"].concat());
    for job in [jobs::OUTCOME_ASK, jobs::BRIEF_DELIVER] {
        for at in [&key, &none] {
            assert_eq!(refused(vault.owner_answer(job.clone(), at, home())).word, words::JOB_ONLY, "{job} by hand");
        }
    }
    let watch = watch_of(&mut vault, event).expect("watched");
    assert_eq!((watch.asks, watch.brief), (0, None), "nothing was counted or delivered");
}

/// HIGH 1 of the second reading, a door since CLAIM-KIND-DOOR landed: a member who holds `memory.write` at the
/// event's place tries, through Memory's generic `memory.state_claim`, a `meetings.opt_in` and `meetings.outcome`
/// claims whose values say they are the Owner's or the machine's: the core refuses each `gate.row_of_a_packs_kind`,
/// the event is no meeting, nothing is armed, no head is made and the ask goes as before.
#[test]
fn a_claim_a_member_states_through_memorys_generic_door_changes_no_head_arm_or_ask() {
    use core_gate::core_body::part_a::memory::{STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use core_pack_api::rows::scope::{Window, level};
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let lone = put_event(&mut vault, "uid-forged-opt-in", 2 * HOUR, &[owner.as_str()]);
    let event = meeting(&mut vault, "uid-forged-answer", MINUTE, &["ada@example.com"]);
    let member = vault.let_in("member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[core_pack_api::decls::grant::powers::WORK], core_grant::Reach::At(home()));
    let forged = |subject: Id, kind: core_pack_api::base::register::Name, value: String, origin: &str, written_from: Vec<RowKey>| StateClaimInput {
        kind: kind.clone(),
        subject: EntityId(subject),
        predicate: kind,
        value,
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from,
        origin: origin.as_bytes().to_vec(),
    };
    let framed = |input: &StateClaimInput| core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(input).expect("plain data"), ..core_pack_api::ActInput::default() };
    let opt_in = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(lone, kinds::OPT_IN, "on".into(), "forged-opt-in", Vec::new())), home());
    assert_eq!(refused(opt_in).word.as_str(), PACKS_KIND, "the core's door refuses the member's opt-in");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event: lone }, home());
    assert!(!seen.meeting, "a member's opt-in makes no meeting: {seen:?}");
    let _: pack_meetings::forms::Watched = vault.owner(verbs::WATCH, &EventRef { event: lone }, home());
    assert!(watch_of(&mut vault, lone).is_none(), "and arms no watch");
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    let held = pack_meetings::forms::OutcomeValue { outcome: Outcome::Held, basis: pack_meetings::forms::Basis::OwnerAttested, recorded_at: vault.now() / 1_000 };
    let answer = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(event, kinds::OUTCOME, held.encode(), "forged-answer", Vec::new())), home());
    assert_eq!(refused(answer).word.as_str(), PACKS_KIND, "the core's door refuses the member's answer");
    // The machine's basis forged (HIGH 2 of the third reading): held, and a cancel before the start, each citing the
    // event's believed CONFIRMED status in the Owner's hand.
    let _: EventPutOutput = vault.owner(calendar_stand_in::CONFIRMED, &EventRef { event }, home());
    let confirmed = status_claim(&mut vault, event);
    for (outcome, origin) in [(Outcome::Held, "forged-machine-held"), (Outcome::CancelledPreStart, "forged-machine-cancel")] {
        let value = pack_meetings::forms::OutcomeValue { outcome, basis: pack_meetings::forms::Basis::Machine, recorded_at: vault.now() / 1_000 };
        let machine = vault.call(Some(member.key.clone()), STATE_CLAIM, framed(&forged(event, kinds::OUTCOME, value.encode(), origin, vec![confirmed.clone()])), home());
        assert_eq!(refused(machine).word.as_str(), PACKS_KIND, "the core's door refuses the member's machine claim");
    }
    let mut receipts = vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now() + 1_000).receipts;
    receipts.extend(vault.ticks(2));
    assert_eq!(fired(&receipts, &jobs::OUTCOME_ASK, &receipts::ASKED), 1, "no forged answer or machine claim stops the ask");
    let read: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!((read.head, read.head_claim), (Outcome::Unknown, None), "and is no head");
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

/// The Owner switches `calendar` (the test pack in its place) off or on, with the core's verb at the vault's log.
fn switch_calendar(vault: &mut Vault, verb: core_pack_api::base::register::Name) {
    done(vault.owner_answer(verb.clone(), &calendar_stand_in::PACK, core_vault::log::log_place()), &verb);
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

/// The second reading's MED line on the opt-in: an opt-out right after an opt-in (the same moment of the vault's
/// clock) leaves one opt-in claim believed, the newest, and the event is no meeting with no watch.
#[test]
fn an_opt_out_right_after_an_opt_in_withdraws_it_and_leaves_no_watch() {
    let mut vault = vault();
    let owner = owner_hex(&mut vault);
    let event = meeting(&mut vault, "uid-opt-out", 2 * HOUR, &[owner.as_str()]);
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &OptIn { event, wanted: false }, home());
    let now = core_pack_api::rows::scope::Moment(vault.now());
    let believed: Vec<String> = rows_of_kind(&mut vault, &kinds::OPT_IN).into_iter().filter_map(|(_, row)| row.read::<ClaimBody>()).filter(|c| c.subject.0 == event && c.believed_at(now)).map(|c| c.value).collect();
    assert_eq!(believed, vec!["off".to_string()], "the opt-out alone is believed");
    let seen: MeetingSeen = vault.owner(verbs::IS_MEETING, &EventRef { event }, home());
    assert!(!seen.meeting && watch_of(&mut vault, event).is_none(), "no meeting, no watch");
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

/// The first HIGH of the third reading: `calendar.read`'s answer in calendar's published form (three fields an
/// attendee; the test pack's own copy, as calendar's branch writes it) reads in the pack's form field for field, with
/// two attendees and the fields after the list. A fourth field of the pack's own would misread every such answer.
#[test]
fn calendars_published_answer_with_attendees_reads_field_for_field_in_the_packs_form() {
    use pack_meetings::calendar_forms::{EventSeen, StatusBasis, StatusSaid};
    let attendee = |who: &str, partstat: &str| AttendeeSaid { who: who.into(), role: "req-participant".into(), partstat: partstat.into() };
    let said = calendar_stand_in::EventSeen {
        event: Id::of(TEST, &[b"event"]),
        version: Id::of(TEST, &[b"version"]),
        uid: "uid-published".into(),
        revision: 3,
        origin: OriginSaid::Imported,
        summary: "Quarterly review of the orchard lease".into(),
        description: String::new(),
        time_kind: TimeKindSaid::Absolute,
        free: false,
        start: calendar_stand_in::wall(1_800_000_000),
        end: Some(calendar_stand_in::wall(1_800_003_600)),
        span_utc: Some((1_800_000_000, 1_800_003_599)),
        zone: None,
        rrule: None,
        exception_of: None,
        attendees: vec![attendee("mailto:ada@example.com", "accepted"), attendee("grace@example.com", "needs-action")],
        meeting_link: Some("https://meet.example.com/orchard".into()),
        status: StatusSaid::Cancelled,
        status_basis: Some(StatusBasis::ImportedCancel),
        proposed: true,
        passports: Vec::new(),
        attendee_outside: vec![true, false],
        status_said_at: Some(1_799_999_000),
    };
    let read: EventSeen = postcard::from_bytes(&postcard::to_allocvec(&said).expect("plain data")).expect("calendar's answer reads in the pack's form");
    let triples: Vec<(String, String, String)> = read.attendees.iter().map(|a| (a.who.clone(), a.role.clone(), a.partstat.clone())).collect();
    let said_triples: Vec<(String, String, String)> = said.attendees.iter().map(|a| (a.who.clone(), a.role.clone(), a.partstat.clone())).collect();
    assert_eq!(triples, said_triples, "every attendee, field for field");
    assert_eq!((read.meeting_link, read.status, read.status_basis, read.proposed), (said.meeting_link, said.status, said.status_basis, said.proposed), "the fields after the list");
    assert_eq!((read.attendee_outside, read.status_said_at), (said.attendee_outside, said.status_said_at), "the two fields calendar added at the end");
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

/// The HALF line of the third reading on jobs.rs 208 (old `calendar/ingest/admission/host_cancel.rs` 366 to 394, the
/// imported cancel as machine evidence, and `calendar/outcome/conditional.rs` 189 to 215): a cancel said before the
/// start and heard after the Owner's "held" is kept beside his answer, as `meetings.outcome.record` keeps it; the
/// Owner's answer stays the head when it is read.
#[test]
fn a_cancel_heard_after_the_owners_held_is_kept_beside_it_and_the_owner_stays_the_head() {
    let mut vault = vault();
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
    let mut vault = vault();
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

/// The HALF line of the third reading on writes.rs 71 (HIGH 3 of the reading before): the Owner's answer and his
/// opt-in name the event as their source and sit at the EVENT's place, never at the place the Owner acted at. The event
/// sits at the home place; the Owner acting at a started project inside it writes neither (the core refuses a write
/// outside the place it judged the act at, `gate.outside_the_place`); acting at the event's place writes both there. A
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
    assert_eq!(refused(vault.owner_answer(verbs::OPT_IN_SET, &opt_in, inner)).word.as_str(), "gate.outside_the_place", "not written where he acted");
    let _: OptInStated = vault.owner(verbs::OPT_IN_SET, &opt_in, home());
    let end_ms = watch_of(&mut vault, event).expect("watched").end_ms;
    vault.tick_after(end_ms + 30 * MINUTE * 1_000 - vault.now());
    let held = OutcomeAnswer { event, outcome: Outcome::Held };
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_ANSWER, &held, inner)).word.as_str(), "gate.outside_the_place", "not written where he acted");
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
    cancel(&mut vault, calendar_stand_in::CANCEL, event);
    let status = status_claim(&mut vault, event);
    let answer = vault.call_as(&admin.key, verbs::OUTCOME_RECORD, &OutcomeEvidence { event, evidence: Evidence::CancelReceived, sources: vec![status] }, home());
    assert_eq!(refused(answer).word, words::RECORD_NOT_COUNTED, "an Admin's record would count at no head");
    assert!(rows_of_kind(&mut vault, &kinds::OUTCOME).is_empty(), "nothing is written");
    let (_, refusals) = vault.ticks_and_refusals(3);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the hearing is not refused: {refusals:?}");
    assert_eq!(rows_of_kind(&mut vault, &kinds::OUTCOME).len(), 1, "the hearing states the cancel");
}

/// The hearing's id cannot be taken by the core's verbs (the second reading of meetings-5, HIGH at body/jobs.rs 268;
/// a door since CLAIM-KIND-DOOR landed): a member with `memory.write` tries, through Memory's generic
/// `memory.state_claim`, a claim at the id the hearing will state for calendar's cancel (the same subject, kind and
/// origin): the core refuses it `gate.row_of_a_packs_kind`. The hearing then states the cancel, its claim is the head,
/// and the Owner's own `memory.archive` of that claim is refused with the same word: no row at the hearing's id can
/// be made unseen by a person through the core's verbs, and the head stays.
#[test]
fn the_core_refuses_a_claim_at_the_hearings_id_and_an_archive_of_the_hearings_claim() {
    use core_gate::core_body::part_a::memory::{ARCHIVE, STATE_CLAIM, StateClaimInput};
    use core_pack_api::rows::memory::{EntityId, Source, Stake};
    use core_pack_api::rows::scope::{Window, level};
    let mut vault = vault();
    let event = meeting(&mut vault, "uid-squatted", 2 * HOUR, &["ada@example.com"]);
    let member = vault.let_in("member", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[core_pack_api::decls::grant::powers::WORK], core_grant::Reach::At(home()));
    cancel(&mut vault, calendar_stand_in::CANCEL, event);
    let status = status_claim(&mut vault, event);
    let value = pack_meetings::forms::OutcomeValue { outcome: Outcome::Held, basis: pack_meetings::forms::Basis::Machine, recorded_at: vault.now() / 1_000 };
    let squat = StateClaimInput {
        kind: kinds::OUTCOME,
        subject: EntityId(event),
        predicate: kinds::OUTCOME,
        value: value.encode(),
        holds: Window::ALWAYS,
        source: Source::UserStated,
        stake: Stake::Ordinary,
        level: level::PRIVATE,
        written_from: vec![status.clone()],
        origin: [b"evidence/".as_slice(), event.to_stored().as_slice(), status.key.as_slice()].concat(),
    };
    let framed = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&squat).expect("plain data"), ..core_pack_api::ActInput::default() };
    assert_eq!(refused(vault.call(Some(member.key.clone()), STATE_CLAIM, framed, home())).word.as_str(), PACKS_KIND, "the core's door refuses the member's claim");
    let (receipts, refusals) = vault.ticks_and_refusals(4);
    assert!(refusals.iter().all(|r| r.word.as_str() == "store.feed_gap"), "the hearing is not refused: {refusals:?}");
    assert!(receipts.iter().any(|r| r.verb == jobs::HEARD && r.end == ReceiptEnd::Applied), "the hearing ends done");
    let outcomes = rows_of_kind(&mut vault, &kinds::OUTCOME);
    assert_eq!(outcomes.len(), 1, "the hearing states the cancel: {outcomes:?}");
    let (claim, row) = outcomes.into_iter().next().expect("one");
    assert_eq!(row.read::<ClaimBody>().and_then(|c| pack_meetings::forms::OutcomeValue::decode(&c.value)).map(|v| v.outcome), Some(Outcome::CancelledPreStart), "the hearing's own value, not the member's");
    let archive = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&claim).expect("plain data"), ..core_pack_api::ActInput::default() };
    // MEET-N1 for a calendar account nobody admitted: the hearing's claim lands proposed and is not yet the head.
    let before: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(refused(vault.call(None, ARCHIVE, archive, home())).word.as_str(), PACKS_KIND, "the core's door refuses the Owner's archive");
    let after: OutcomeSeen = vault.owner(verbs::OUTCOME_READ, &EventRef { event }, home());
    assert_eq!(after, before, "the head stays");
    assert_eq!(rows_of_kind(&mut vault, &kinds::OUTCOME), vec![(claim, row)], "the hearing's claim stands as it was stated, not archived");
}

